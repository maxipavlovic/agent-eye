//! Running the server: the change watcher behind the event stream, the listener, shutdown.

use super::guard::ensure_token;
use super::serving::Noted;
use super::{landing, new_state, router, Shared};
use crate::config::Config;
use crate::db::Db;
use crate::paths::Paths;
use anyhow::Result;
use axum::extract::State;
use axum::response::sse::{Event, KeepAlive, Sse};
use std::convert::Infallible;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use tokio::net::TcpListener;
use tokio::sync::watch;
use tokio_stream::wrappers::BroadcastStream;
use tokio_stream::StreamExt;

pub(super) async fn api_events(
    State(st): State<Shared>,
) -> Sse<impl tokio_stream::Stream<Item = Result<Event, Infallible>>> {
    let rx = st.changes.subscribe();
    let stream =
        BroadcastStream::new(rx).map(|_| Ok(Event::default().event("board-changed").data("1")));
    Sse::new(stream).keep_alive(KeepAlive::default())
}

// ---------- run ----------

/// Poll `PRAGMA data_version` and tell SSE clients when another connection changed the db.
pub(super) fn spawn_watcher(st: Shared) {
    tokio::spawn(async move {
        let mut last: Option<i64> = None;
        let mut db: Option<Db> = None;
        loop {
            tokio::time::sleep(std::time::Duration::from_secs(2)).await;
            if db.is_none() {
                db = Db::open(&st.paths.db_path()).ok();
            }
            let Some(d) = db.as_ref() else { continue };
            match d.data_version() {
                Ok(v) => {
                    if last.is_some() && last != Some(v) {
                        let _ = st.changes.send(());
                    }
                    last = Some(v);
                }
                Err(_) => db = None,
            }
        }
    });
}

static SHUTDOWN_ASKED: AtomicBool = AtomicBool::new(false);
static SIGNALLED: AtomicBool = AtomicBool::new(false);
/// How long requests still open at shutdown get to finish.
const SHUTDOWN_GRACE: Duration = Duration::from_secs(2);

/// Make `shutdown_signal` resolve as a signal would: the daemon does this to restart itself.
pub fn ask_shutdown() {
    SHUTDOWN_ASKED.store(true, Ordering::SeqCst);
}

/// Has Ctrl-C, SIGTERM or SIGHUP reached this process? Not `ask_shutdown`: that one is eye's own.
/// A stop from outside wins over the daemon's own restart, which would start the new binary in a
/// process that has no signal left to answer.
pub fn signalled() -> bool {
    SIGNALLED.load(Ordering::SeqCst)
}

async fn shutdown_asked() {
    while !SHUTDOWN_ASKED.load(Ordering::SeqCst) {
        tokio::time::sleep(Duration::from_millis(500)).await;
    }
}

/// The signals that stop eye, listened for from the moment they are made.
struct StopSignals {
    interrupt: Option<tokio::signal::unix::Signal>,
    term: Option<tokio::signal::unix::Signal>,
    hangup: Option<tokio::signal::unix::Signal>,
}

impl StopSignals {
    /// A hangup that was ignored when eye started (`nohup eye daemon &`) stays ignored: that is
    /// the user asking for eye to outlive its terminal.
    fn listen() -> Self {
        use tokio::signal::unix::{signal, SignalKind};
        StopSignals {
            interrupt: signal(SignalKind::interrupt()).ok(),
            term: signal(SignalKind::terminate()).ok(),
            hangup: if hangup_ignored() {
                None
            } else {
                signal(SignalKind::hangup()).ok()
            },
        }
    }

    /// Resolves when one arrives, after it has been noted and the agent runs that are alive have
    /// been ended: their groups would not be reached by it, and eye is about to go.
    async fn arrive(&mut self) {
        tokio::select! {
            _ = arrives(&mut self.interrupt) => {}
            _ = arrives(&mut self.term) => {}
            _ = arrives(&mut self.hangup) => {}
        }
        SIGNALLED.store(true, Ordering::SeqCst);
        crate::agents::children::stop();
    }
}

/// Resolves on Ctrl-C, SIGTERM, SIGHUP or `ask_shutdown`. SIGHUP is how a terminal that closes
/// reaches a daemon or a board started from it.
///
/// After `ask_shutdown` the signals are still listened for, until the runtime ends: a stop that
/// comes while the server winds down is noted by `signalled` all the same.
pub async fn shutdown_signal() {
    let mut signals = StopSignals::listen();
    // a signal that comes together with the request is the one that counts
    let asked = tokio::select! {
        biased;
        _ = signals.arrive() => false,
        _ = shutdown_asked() => true,
    };
    if asked {
        tokio::spawn(async move { signals.arrive().await });
    }
}

/// Resolves when `signal` arrives; never when there is none to wait for.
async fn arrives(signal: &mut Option<tokio::signal::unix::Signal>) {
    match signal {
        Some(signal) => {
            signal.recv().await;
        }
        None => std::future::pending().await,
    }
}

/// Is SIGHUP ignored? Listening for it would undo that, so it is looked at first.
fn hangup_ignored() -> bool {
    // SAFETY: asking for the current action (a null new one) changes nothing.
    unsafe {
        let mut current: libc::sigaction = std::mem::zeroed();
        libc::sigaction(libc::SIGHUP, std::ptr::null(), &mut current) == 0
            && current.sa_sigaction == libc::SIG_IGN
    }
}

/// The link that opens the board: a code that works once, never the token.
pub fn board_url(port: u16, code: &str) -> String {
    format!("http://127.0.0.1:{port}/?code={code}")
}

/// A link to the board on `port` with a new code in it. It does not check that an eye serves the
/// port (see `is_served`): that is the caller's job, because what to say when none does depends on who asked.
pub fn landing_link(paths: &Paths, port: u16) -> Result<String> {
    Ok(board_url(port, &landing::mint(paths)?))
}

/// Serve the board until Ctrl-C. `on_ready` gets the port once it is bound and noted as served.
pub fn serve(
    paths: Paths,
    cfg: Config,
    port: u16,
    on_ready: impl FnOnce(u16) -> Result<()>,
) -> Result<()> {
    serve_with(paths, cfg, port, None, on_ready)
}

/// What a busy port does while the daemon waits for it: called after each failed try with the reason.
pub type OnBusy<'a> = &'a mut dyn FnMut(&anyhow::Error);

/// The daemon's way to serve: a port that is busy does not end it. The bind is tried again every
/// `every` until the port is free or a stop comes.
pub fn serve_when_free(
    paths: Paths,
    cfg: Config,
    port: u16,
    every: Duration,
    on_busy: OnBusy<'_>,
    on_ready: impl FnOnce(u16) -> Result<()>,
) -> Result<()> {
    serve_with(paths, cfg, port, Some((every, on_busy)), on_ready)
}

fn serve_with(
    paths: Paths,
    cfg: Config,
    port: u16,
    wait: Option<(Duration, OnBusy<'_>)>,
    on_ready: impl FnOnce(u16) -> Result<()>,
) -> Result<()> {
    let token = ensure_token(&paths)?;
    let rt = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()?;
    rt.block_on(async move {
        // One watch on the signals for the whole run, so a stop that comes while the port is still
        // being waited for is not missed.
        let (stop_tx, stopped) = watch::channel(false);
        tokio::spawn(async move {
            shutdown_signal().await;
            let _ = stop_tx.send(true);
        });
        let Some(listener) = bind(port, wait, &stopped).await? else {
            return Ok(());
        };
        let port = listener.local_addr()?.port();
        let state = new_state(paths.clone(), cfg, token, port);
        spawn_watcher(state.clone());
        // `eye board` prints a link only for a port that a running eye has noted as its own
        let _noted = Noted::new(&paths, port);
        on_ready(port)?;
        let server =
            axum::serve(listener, router(state)).with_graceful_shutdown(stop(stopped.clone()));
        // An open event stream never ends by itself: after the signal, requests get a moment to
        // finish, and then the server stops without them.
        tokio::select! {
            r = server => r?,
            _ = async {
                stop(stopped.clone()).await;
                tokio::time::sleep(SHUTDOWN_GRACE).await;
            } => {}
        }
        Ok(())
    })
}

async fn stop(mut stopped: watch::Receiver<bool>) {
    let _ = stopped.wait_for(|s| *s).await;
}

/// The listener on 127.0.0.1, or `None` when a stop came while a busy port was being waited for.
async fn bind(
    port: u16,
    mut wait: Option<(Duration, OnBusy<'_>)>,
    stopped: &watch::Receiver<bool>,
) -> Result<Option<TcpListener>> {
    loop {
        let busy = match TcpListener::bind(("127.0.0.1", port)).await {
            Ok(l) => return Ok(Some(l)),
            Err(e) => anyhow::Error::new(e).context(format!("port {port} is busy; try --port")),
        };
        let Some((every, on_busy)) = wait.as_mut() else {
            return Err(busy);
        };
        on_busy(&busy);
        tokio::select! {
            _ = stop(stopped.clone()) => return Ok(None),
            _ = tokio::time::sleep(*every) => {}
        }
    }
}
