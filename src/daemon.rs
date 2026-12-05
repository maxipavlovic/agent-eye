//! `eye daemon`: one process that drains hook events, keeps the index and live status fresh,
//! summarizes and archives quiet sessions, and serves the board when it is turned on.

use crate::config::Config;
use crate::paths::Paths;
use crate::server;
use anyhow::Result;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

const TICK: Duration = Duration::from_secs(2);
/// A busy board port is said in the log at the first try and then this often.
const BUSY_SAID_EVERY: Duration = Duration::from_secs(300);
/// The meta key a `Stop` or `SessionEnd` event sets, and the loose-ends scan clears.
const LOOSE_FLAG: &str = "loose_due";

mod events;
mod files;
mod rounds;
mod upgrade;
mod worker;

pub use events::{apply_unplaced, drain_queue};
pub use files::{log, running_pid, Lock};
pub use rounds::{quiet_round, quiet_sessions};

/// Run until SIGINT/SIGTERM. With `board` and `board.enabled`, the board is served from this process.
/// When its binary is upgraded on disk, it stops the same way and starts the new one in its place,
/// unless a signal asked it to stop first.
pub fn run(paths: Paths, cfg: Config, port: u16, board: bool) -> Result<()> {
    paths.ensure_home()?;
    crate::night::bin::note_running();
    let lock = Lock::acquire(&paths)?;
    log(&paths, &format!("daemon start pid {}", std::process::id()));
    let board = board && cfg.board.enabled;
    if board {
        // The token lives next to a flag in the database. Asking now, before the worker thread
        // opens the database too, keeps a new or migrating database from being opened twice at
        // once; a failure shows again, and is logged, when the board starts.
        let _ = server::ensure_token(&paths);
    }
    let stop = Arc::new(AtomicBool::new(false));
    let watch = upgrade::Watch::of_this_process();
    let bin = watch.as_ref().map(|w| w.path().to_path_buf());
    let upgraded = Arc::new(AtomicBool::new(false));
    let worker = worker::spawn(&paths, &cfg, watch, stop.clone(), upgraded.clone());
    let result = if board {
        serve_board(&paths, cfg, port)
    } else {
        wait_for_signal()
    };
    // the runtime that listened for signals is gone: from here one ends the daemon at once
    crate::agents::children::end_runs_with_eye_after_serving();
    stop.store(true, Ordering::Relaxed);
    let _ = worker.join();
    log(&paths, "daemon stop");
    match bin.filter(|_| upgraded.load(Ordering::SeqCst)) {
        // A stop from outside wins. The new binary would start in this process with no signal
        // left to answer, and run on until the service manager gave up on it; the manager
        // starts the new binary itself after a stop.
        Some(_) if server::signalled() => log(
            &paths,
            "stopped by a signal after the binary was upgraded; not restarting in place",
        ),
        Some(bin) => {
            // the jobs were waited for, but not for ever: a run still going would outlive the exec
            crate::agents::children::stop();
            drop(lock);
            return Err(upgrade::restart(&bin));
        }
        None => {}
    }
    result
}

/// Serve the board until a signal, or until the worker asks it to shut down.
fn serve_board(paths: &Paths, cfg: Config, port: u16) -> Result<()> {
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
    let served = server::serve_when_free(paths.clone(), cfg, port, TICK, &mut busy, move |port| {
        log(&ready_log, &format!("board at http://127.0.0.1:{port}"));
        Ok(())
    });
    match served {
        Ok(()) => Ok(()),
        Err(e) => {
            // A busy port must not stop the scanner and the hooks: keep indexing without the board.
            log(paths, &format!("board not served: {e:#}"));
            wait_for_signal()
        }
    }
}

/// Block until SIGINT, SIGTERM or SIGHUP.
fn wait_for_signal() -> Result<()> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?
        .block_on(server::shutdown_signal());
    Ok(())
}

#[cfg(test)]
mod tests;
