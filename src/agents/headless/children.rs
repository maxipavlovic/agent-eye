//! The process groups of the agent runs that are alive, so that every way eye stops can end them.
//!
//! A run's child leads a group of its own (`headless::run`), so that a timeout ends what the
//! child started. A Ctrl-C at the terminal or a SIGTERM aimed at eye does not reach that group:
//! without this table the agent would finish alone, on the user's plan.
//!
//! The table is plain atomics, because the signal handler reads it. A run notes its group right
//! after the spawn and takes it out when the child is reaped. A SIGKILL on eye cannot be caught,
//! and a signal in the moment between a spawn and the note is not seen; nothing here covers those.

use anyhow::{bail, Result};
use std::sync::atomic::{AtomicBool, AtomicI32, Ordering::SeqCst};

/// More agent runs than this at once are refused. eye runs a handful.
const SLOTS: usize = 256;

/// The live groups: a group id, or 0 for a free slot.
static GROUPS: [AtomicI32; SLOTS] = [const { AtomicI32::new(0) }; SLOTS];

/// Set once a daemon or a board has been told to stop: no new run starts after it.
static STOPPING: AtomicBool = AtomicBool::new(false);

/// A group noted as live, until this goes out of scope.
pub(super) struct Noted(usize);

impl Noted {
    /// Note the group of a child that has just been spawned. Refused when eye is stopping or the
    /// table is full: the caller ends the child itself.
    pub fn new(group: u32) -> Result<Noted> {
        let group = libc::pid_t::try_from(group)?;
        let Some(slot) = take(&GROUPS, group) else {
            bail!("too many agent runs at once");
        };
        let noted = Noted(slot);
        // a stop that began after the check before the spawn has either ended this group or
        // set the flag by now: one of the two is seen
        ensure_running()?;
        Ok(noted)
    }
}

impl Drop for Noted {
    fn drop(&mut self) {
        GROUPS[self.0].store(0, SeqCst);
    }
}

/// Put `group` in a free slot of `table`; which slot, or `None` when there is none.
fn take(table: &[AtomicI32], group: libc::pid_t) -> Option<usize> {
    table
        .iter()
        .position(|g| g.compare_exchange(0, group, SeqCst, SeqCst).is_ok())
}

/// An error while eye is stopping, so a run that is about to start does not.
pub(super) fn ensure_running() -> Result<()> {
    if STOPPING.load(SeqCst) {
        bail!("eye is stopping");
    }
    Ok(())
}

/// End every group in `table` with SIGKILL. A free slot holds 0, which `killpg` would read as
/// this process's own group: only a positive id is signalled.
fn end(table: &[AtomicI32]) {
    for g in table {
        let group = g.load(SeqCst);
        if group > 0 {
            // SAFETY: killpg with a group id and a signal number touches no memory.
            unsafe { libc::killpg(group, libc::SIGKILL) };
        }
    }
}

/// End every live group. Only atomics and `killpg`: safe in a signal handler.
pub fn end_all() {
    end(&GROUPS);
}

/// eye is going down on a signal its own code handles (the daemon, the board): end the live
/// groups, and let no new run start.
pub fn stop() {
    STOPPING.store(true, SeqCst);
    end_all();
}

extern "C" fn on_signal(signal: libc::c_int) {
    end_all();
    // Default action, then the same signal again: it is held until this handler returns, and
    // eye ends the way it would have without a handler (the shell sees the signal).
    // SAFETY: `signal` and `raise` are async-signal-safe.
    unsafe {
        libc::signal(signal, libc::SIG_DFL);
        libc::raise(signal);
    }
}

/// For a command that has no signal handling of its own: on SIGINT, SIGTERM or SIGHUP end the
/// live groups, then die of that signal as before. The daemon and the board handle
/// signals themselves and call [`stop`], so they never install this.
pub fn end_runs_with_eye() {
    for signal in [libc::SIGINT, libc::SIGTERM, libc::SIGHUP] {
        end_runs_on(signal);
    }
}

/// The daemon once the runtime that took its signals is gone: from here SIGINT, SIGTERM and SIGHUP
/// end the live groups and the daemon, as they end a command, instead of being written to a pipe
/// nobody reads while the daemon goes on to exec its new binary. A signal that is ignored (a hangup
/// under `nohup`) stays ignored.
pub fn end_runs_with_eye_after_serving() {
    for signal in [libc::SIGINT, libc::SIGTERM, libc::SIGHUP] {
        if !ignored(signal) {
            end_runs_on(signal);
        }
    }
}

/// On `signal`, end the live groups, then die of it.
fn end_runs_on(signal: libc::c_int) {
    // SAFETY: an action built from zeroes plus a handler and an empty mask, handed to sigaction.
    unsafe {
        let mut action: libc::sigaction = std::mem::zeroed();
        action.sa_sigaction = on_signal as extern "C" fn(libc::c_int) as libc::sighandler_t;
        action.sa_flags = libc::SA_RESTART;
        libc::sigemptyset(&mut action.sa_mask);
        libc::sigaction(signal, &action, std::ptr::null_mut());
    }
}

/// Is `signal` ignored?
fn ignored(signal: libc::c_int) -> bool {
    // SAFETY: asking for the current action (a null new one) changes nothing.
    unsafe {
        let mut current: libc::sigaction = std::mem::zeroed();
        libc::sigaction(signal, std::ptr::null(), &mut current) == 0
            && current.sa_sigaction == libc::SIG_IGN
    }
}

#[cfg(test)]
mod tests;
