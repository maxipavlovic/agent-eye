//! The worker thread of the daemon: a tick every couple of seconds, and the slow jobs (snapshot,
//! loose ends, usage, night shift, quiet sessions) each started on a thread of its own when due.

use super::events::refresh_waits;
use super::files::log;
use super::rounds::{
    loose_due, loose_round, memory_round, night_round, quiet_round, tick, usage_round,
};
use super::upgrade::Watch;
use super::{LOOSE_FLAG, TICK};
use crate::agents;
use crate::backup;
use crate::clock;
use crate::config::Config;
use crate::db::Db;
use crate::paths::Paths;
use crate::server;
use crate::util::now_ms;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

const WORKER_EVERY: Duration = Duration::from_secs(30);
/// How often the daemon looks whether a daily snapshot is due.
const BACKUP_EVERY: Duration = Duration::from_secs(600);
/// How often the night shift looks at its runs.
const NIGHT_EVERY: Duration = Duration::from_secs(60);
/// How often the daemon measures the agents' memory and reads the transcripts that changed.
const MEMORY_EVERY: Duration = Duration::from_secs(600);
/// The longest an upgrade restart waits for the background jobs (snapshot, summaries, the night
/// shift, usage, loose ends) to finish.
const RESTART_WAIT: Duration = Duration::from_secs(60);

/// Start the worker. It runs until `stop` is set, or until the binary on disk is upgraded: then
/// it waits for the jobs, sets `upgraded` and asks the board to shut down. A `stop` that comes
/// during the wait ends it, and nothing is restarted.
pub(super) fn spawn(
    paths: &Paths,
    cfg: &Config,
    mut watch: Option<Watch>,
    stop: Arc<AtomicBool>,
    upgraded: Arc<AtomicBool>,
) -> JoinHandle<()> {
    let (paths, cfg) = (paths.clone(), cfg.clone());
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
        let mut jobs = Jobs::default();
        let mut clock = clock::nightly::Clock::new();
        while !stop.load(Ordering::Relaxed) {
            if let Err(e) = tick(&mut db, &paths, &cfg) {
                log(&paths, &format!("tick failed: {e:#}"));
            }
            jobs.snapshot(&paths, &cfg);
            jobs.loose(&db, &paths, &cfg);
            clock.tick(&db, &paths, &cfg);
            jobs.usage(&paths, &cfg);
            jobs.memory(&paths, &cfg);
            jobs.night(&paths, &cfg);
            jobs.quiet(&paths, &cfg);
            if watch.as_mut().is_some_and(|w| w.upgraded()) {
                log(&paths, "the binary was upgraded; restarting into it");
                jobs.wait_until_idle(&stop, RESTART_WAIT);
                if stop.load(Ordering::Relaxed) {
                    // the daemon is stopping already, on a signal or a failure: no restart
                    break;
                }
                upgraded.store(true, Ordering::SeqCst);
                server::ask_shutdown();
                break;
            }
            std::thread::sleep(TICK);
        }
    })
}

/// The slow jobs: when each last started, and a flag that says it is still running.
#[derive(Default)]
struct Jobs {
    /// Shared by the snapshot and the quiet round: one slow job at a time.
    busy: Arc<AtomicBool>,
    loose_busy: Arc<AtomicBool>,
    night_busy: Arc<AtomicBool>,
    usage_busy: Arc<AtomicBool>,
    memory_busy: Arc<AtomicBool>,
    last_worker: Option<Instant>,
    last_backup: Option<Instant>,
    last_loose: Option<Instant>,
    last_night: Option<Instant>,
    last_memory: Option<Instant>,
}

/// Run `work` on a thread of its own, and clear `busy` when it ends.
fn start(busy: &Arc<AtomicBool>, work: impl FnOnce() + Send + 'static) {
    let busy = busy.clone();
    std::thread::spawn(move || {
        work();
        busy.store(false, Ordering::SeqCst);
    });
}

impl Jobs {
    /// A snapshot of a big database or to a slow mirror takes a while: it runs in its own
    /// thread, one slow job at a time, so hooks and scans keep going meanwhile.
    fn snapshot(&mut self, paths: &Paths, cfg: &Config) {
        let due = self.last_backup.is_none_or(|t| t.elapsed() >= BACKUP_EVERY);
        if due && !self.busy.swap(true, Ordering::SeqCst) {
            self.last_backup = Some(Instant::now());
            let (paths, cfg) = (paths.clone(), cfg.clone());
            start(&self.busy, move || {
                let r = Db::open(&paths.db_path())
                    .and_then(|d| backup::daily_if_due(&d.conn, &paths, &cfg, now_ms()));
                match r {
                    Ok(Some(s)) => log(&paths, &format!("snapshot {}", s.path.display())),
                    Ok(None) => {}
                    Err(e) => log(&paths, &format!("snapshot failed: {e:#}")),
                }
            });
        }
    }

    fn loose(&mut self, db: &Db, paths: &Paths, cfg: &Config) {
        if cfg.loose.enabled && !self.loose_busy.load(Ordering::SeqCst) {
            let flagged = db.meta_get(LOOSE_FLAG).ok().flatten().is_some();
            if loose_due(self.last_loose.map(|t| t.elapsed()), flagged) {
                self.last_loose = Some(Instant::now());
                let _ = db
                    .conn
                    .execute("DELETE FROM meta WHERE key=?1", [LOOSE_FLAG]);
                self.loose_busy.store(true, Ordering::SeqCst);
                let (paths, cfg) = (paths.clone(), cfg.clone());
                start(&self.loose_busy, move || loose_round(&paths, &cfg));
            }
        }
    }

    fn usage(&self, paths: &Paths, cfg: &Config) {
        if !self.usage_busy.swap(true, Ordering::SeqCst) {
            let (paths, cfg) = (paths.clone(), cfg.clone());
            start(&self.usage_busy, move || usage_round(&paths, &cfg));
        }
    }

    fn memory(&mut self, paths: &Paths, cfg: &Config) {
        if self.last_memory.is_none_or(|t| t.elapsed() >= MEMORY_EVERY)
            && !self.memory_busy.swap(true, Ordering::SeqCst)
        {
            self.last_memory = Some(Instant::now());
            let (paths, cfg) = (paths.clone(), cfg.clone());
            start(&self.memory_busy, move || memory_round(&paths, &cfg));
        }
    }

    fn night(&mut self, paths: &Paths, cfg: &Config) {
        if self.last_night.is_none_or(|t| t.elapsed() >= NIGHT_EVERY)
            && !self.night_busy.swap(true, Ordering::SeqCst)
        {
            self.last_night = Some(Instant::now());
            let (paths, cfg) = (paths.clone(), cfg.clone());
            start(&self.night_busy, move || night_round(&paths, &cfg));
        }
    }

    fn quiet(&mut self, paths: &Paths, cfg: &Config) {
        let due = self.last_worker.is_none_or(|t| t.elapsed() >= WORKER_EVERY);
        if due && !self.busy.swap(true, Ordering::SeqCst) {
            self.last_worker = Some(Instant::now());
            let (paths, cfg) = (paths.clone(), cfg.clone());
            start(&self.busy, move || {
                let r =
                    Db::open(&paths.db_path()).and_then(|mut d| quiet_round(&mut d, &paths, &cfg));
                if let Err(e) = r {
                    log(&paths, &format!("quiet round failed: {e:#}"));
                }
            });
        }
    }

    /// Wait for every job to end, for up to `limit`, or until `stop` is set.
    fn wait_until_idle(&self, stop: &AtomicBool, limit: Duration) {
        wait_until_idle(
            &[
                &self.busy,
                &self.loose_busy,
                &self.night_busy,
                &self.usage_busy,
                &self.memory_busy,
            ],
            stop,
            limit,
        );
    }
}

/// Wait until none of the background jobs runs, `limit` has passed or `stop` is set: a daemon that
/// is stopping has no use for jobs that end. True when all are done.
pub(super) fn wait_until_idle(jobs: &[&AtomicBool], stop: &AtomicBool, limit: Duration) -> bool {
    let since = Instant::now();
    while jobs.iter().any(|j| j.load(Ordering::SeqCst)) {
        if stop.load(Ordering::Relaxed) || since.elapsed() >= limit {
            return false;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    true
}
