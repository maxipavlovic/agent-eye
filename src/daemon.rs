//! `eye daemon`: one process that drains hook events, keeps the index and live status fresh,
//! summarizes and archives quiet sessions, and serves the board when it is turned on.

use crate::agents;
use crate::backup;
use crate::clock;
use crate::config::Config;
use crate::db::Db;
use crate::paths::Paths;
use crate::server;
use crate::util::now_ms;
use anyhow::Result;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

const TICK: Duration = Duration::from_secs(2);
/// A busy board port is said in the log at the first try and then this often.
const BUSY_SAID_EVERY: Duration = Duration::from_secs(300);
const WORKER_EVERY: Duration = Duration::from_secs(30);
/// How often the daemon looks whether a daily snapshot is due.
const BACKUP_EVERY: Duration = Duration::from_secs(600);
/// How often the night shift looks at its runs.
const NIGHT_EVERY: Duration = Duration::from_secs(60);
/// The longest an upgrade restart waits for the background jobs (snapshot, summaries, the night
/// shift, usage, loose ends) to finish.
const RESTART_WAIT: Duration = Duration::from_secs(60);
/// The meta key a `Stop` or `SessionEnd` event sets, and the loose-ends scan clears.
const LOOSE_FLAG: &str = "loose_due";

mod events;
mod files;
mod rounds;
mod upgrade;

use events::refresh_waits;
use rounds::{loose_due, loose_round, night_round, tick, usage_round};

pub use events::{apply_unplaced, drain_queue};
pub use files::{log, running_pid, Lock};
pub use rounds::{quiet_round, quiet_sessions};

/// Run until SIGINT/SIGTERM. With `board` and `board.enabled`, the board is served from this process.
/// When its binary is upgraded on disk, it stops the same way and starts the new one in its place.
pub fn run(paths: Paths, cfg: Config, port: u16, board: bool) -> Result<()> {
    paths.ensure_home()?;
    crate::night::bin::note_running();
    let lock = Lock::acquire(&paths)?;
    log(&paths, &format!("daemon start pid {}", std::process::id()));
    if board && cfg.board.enabled {
        // The token lives next to a flag in the database. Asking now, before the worker thread
        // opens the database too, keeps a new or migrating database from being opened twice at
        // once; a failure shows again, and is logged, when the board starts.
        let _ = server::ensure_token(&paths);
    }
    let stop = Arc::new(AtomicBool::new(false));
    let worker_busy = Arc::new(AtomicBool::new(false));
    let mut watch = upgrade::Watch::of_this_process();
    let bin = watch.as_ref().map(|w| w.path().to_path_buf());
    let upgraded = Arc::new(AtomicBool::new(false));
    let handle = {
        let (paths, cfg, stop, busy) = (paths.clone(), cfg.clone(), stop.clone(), worker_busy);
        let upgraded = upgraded.clone();
        std::thread::spawn(move || {
            let mut db = match Db::open(&paths.db_path()) {
                Ok(d) => d,
                Err(e) => {
                    log(&paths, &format!("cannot open db: {e:#}"));
                    return;
                }
            };
            if let Err(e) = refresh_waits(&db, &agents::enabled(&cfg)) {
                log(&paths, &format!("waiting state: {e:#}"));
            }
            let mut last_worker: Option<Instant> = None;
            let mut last_backup: Option<Instant> = None;
            let mut last_loose: Option<Instant> = None;
            let loose_busy = Arc::new(AtomicBool::new(false));
            let mut last_night: Option<Instant> = None;
            let night_busy = Arc::new(AtomicBool::new(false));
            let usage_busy = Arc::new(AtomicBool::new(false));
            let mut clock = clock::nightly::Clock::new();
            while !stop.load(Ordering::Relaxed) {
                if let Err(e) = tick(&mut db, &paths, &cfg) {
                    log(&paths, &format!("tick failed: {e:#}"));
                }
                // A snapshot of a big database or to a slow mirror takes a while: it runs in its own
                // thread, one slow job at a time, so hooks and scans keep going meanwhile.
                let backup_due = last_backup.is_none_or(|t| t.elapsed() >= BACKUP_EVERY);
                if backup_due && !busy.swap(true, Ordering::SeqCst) {
                    last_backup = Some(Instant::now());
                    let (paths, cfg, busy) = (paths.clone(), cfg.clone(), busy.clone());
                    std::thread::spawn(move || {
                        let r = Db::open(&paths.db_path())
                            .and_then(|d| backup::daily_if_due(&d.conn, &paths, &cfg, now_ms()));
                        match r {
                            Ok(Some(s)) => log(&paths, &format!("snapshot {}", s.path.display())),
                            Ok(None) => {}
                            Err(e) => log(&paths, &format!("snapshot failed: {e:#}")),
                        }
                        busy.store(false, Ordering::SeqCst);
                    });
                }
                if cfg.loose.enabled && !loose_busy.load(Ordering::SeqCst) {
                    let flagged = db.meta_get(LOOSE_FLAG).ok().flatten().is_some();
                    if loose_due(last_loose.map(|t| t.elapsed()), flagged) {
                        last_loose = Some(Instant::now());
                        let _ = db
                            .conn
                            .execute("DELETE FROM meta WHERE key=?1", [LOOSE_FLAG]);
                        loose_busy.store(true, Ordering::SeqCst);
                        let (paths, cfg, busy) = (paths.clone(), cfg.clone(), loose_busy.clone());
                        std::thread::spawn(move || {
                            loose_round(&paths, &cfg);
                            busy.store(false, Ordering::SeqCst);
                        });
                    }
                }
                clock.tick(&db, &paths, &cfg);
                if !usage_busy.swap(true, Ordering::SeqCst) {
                    let (paths, cfg, busy) = (paths.clone(), cfg.clone(), usage_busy.clone());
                    std::thread::spawn(move || {
                        usage_round(&paths, &cfg);
                        busy.store(false, Ordering::SeqCst);
                    });
                }
                if last_night.is_none_or(|t| t.elapsed() >= NIGHT_EVERY)
                    && !night_busy.swap(true, Ordering::SeqCst)
                {
                    last_night = Some(Instant::now());
                    let (paths, cfg, busy) = (paths.clone(), cfg.clone(), night_busy.clone());
                    std::thread::spawn(move || {
                        night_round(&paths, &cfg);
                        busy.store(false, Ordering::SeqCst);
                    });
                }
                let due = last_worker.is_none_or(|t| t.elapsed() >= WORKER_EVERY);
                if due && !busy.swap(true, Ordering::SeqCst) {
                    last_worker = Some(Instant::now());
                    let (paths, cfg, busy) = (paths.clone(), cfg.clone(), busy.clone());
                    std::thread::spawn(move || {
                        let r = Db::open(&paths.db_path())
                            .and_then(|mut d| quiet_round(&mut d, &paths, &cfg));
                        if let Err(e) = r {
                            log(&paths, &format!("quiet round failed: {e:#}"));
                        }
                        busy.store(false, Ordering::SeqCst);
                    });
                }
                if watch.as_mut().is_some_and(|w| w.upgraded()) {
                    log(&paths, "the binary was upgraded; restarting into it");
                    wait_until_idle(
                        &[&busy, &loose_busy, &night_busy, &usage_busy],
                        RESTART_WAIT,
                    );
                    upgraded.store(true, Ordering::SeqCst);
                    server::ask_shutdown();
                    break;
                }
                std::thread::sleep(TICK);
            }
        })
    };
    let wait_for_signal = || -> Result<()> {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()?
            .block_on(server::shutdown_signal());
        Ok(())
    };
    let result = if board && cfg.board.enabled {
        let (busy_log, ready_log) = (paths.clone(), paths.clone());
        // A port another program holds is looked at again on every tick, so the board comes up on
        // its own once it is free. Said at the first try and now and then, not on every tick.
        let mut said: Option<Instant> = None;
        let mut busy = |e: &anyhow::Error| {
            if said.is_none_or(|t| t.elapsed() >= BUSY_SAID_EVERY) {
                said = Some(Instant::now());
                log(
                    &busy_log,
                    &format!(
                        "board not served: {e:#}; looking again every {} s",
                        TICK.as_secs()
                    ),
                );
            }
        };
        let served =
            server::serve_when_free(paths.clone(), cfg, port, TICK, &mut busy, move |port| {
                log(&ready_log, &format!("board at http://127.0.0.1:{port}"));
                Ok(())
            });
        match served {
            Ok(()) => Ok(()),
            Err(e) => {
                // A busy port must not stop the scanner and the hooks: keep indexing without the board.
                log(&paths, &format!("board not served: {e:#}"));
                wait_for_signal()
            }
        }
    } else {
        wait_for_signal()
    };
    stop.store(true, Ordering::Relaxed);
    let _ = handle.join();
    log(&paths, "daemon stop");
    if let Some(bin) = bin.filter(|_| upgraded.load(Ordering::SeqCst)) {
        drop(lock);
        return Err(upgrade::restart(&bin));
    }
    result
}

/// Wait until none of the background jobs runs, or `limit` has passed. True when all are done.
fn wait_until_idle(jobs: &[&AtomicBool], limit: Duration) -> bool {
    let since = Instant::now();
    while jobs.iter().any(|j| j.load(Ordering::SeqCst)) {
        if since.elapsed() >= limit {
            return false;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    true
}

#[cfg(test)]
mod tests;
