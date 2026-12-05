//! What the adapters' headless runs have in common: running a child with a time limit, and the
//! JSON in a reply.

pub mod children;

use anyhow::{Context, Result};
use serde_json::Value;
use std::io::{BufReader, Read, Write};
use std::os::unix::process::CommandExt;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

/// How often a running child is asked whether it has ended.
const POLL: Duration = Duration::from_millis(30);

/// Read a pipe to its end on a thread of its own, so a child that fills it never stalls.
fn drain<R: Read + Send + 'static>(r: R) -> JoinHandle<Vec<u8>> {
    std::thread::spawn(move || {
        let mut v = Vec::new();
        let _ = BufReader::new(r).read_to_end(&mut v);
        v
    })
}

/// What a child that ended on its own left behind.
pub(super) struct Run {
    pub status: ExitStatus,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
}

impl Run {
    pub fn stdout_text(&self) -> String {
        String::from_utf8_lossy(&self.stdout).into_owned()
    }

    pub fn stderr_text(&self) -> String {
        String::from_utf8_lossy(&self.stderr).into_owned()
    }
}

/// What an adapter counts as a run that went well. Each call site names its own rule.
#[derive(Clone, Copy)]
pub(super) enum Exit {
    /// Only a zero exit status.
    Success,
    /// A zero exit status, or any output on stdout: the answer is read from it either way.
    SuccessOrOutput,
}

impl Exit {
    pub fn accepts(self, run: &Run) -> bool {
        match self {
            Exit::Success => run.status.success(),
            Exit::SuccessOrOutput => run.status.success() || !run.stdout.is_empty(),
        }
    }
}

/// SIGKILL to the process group `child` leads (see [`run`]). The child must not have been
/// reaped: its pid, and so its group id, is free for another process to take once it is.
fn end_group(child: &Child) {
    if let Ok(group) = libc::pid_t::try_from(child.id()) {
        // SAFETY: killpg with a group id and a signal number touches no memory. A group that is
        // already gone is an error nobody needs.
        unsafe { libc::killpg(group, libc::SIGKILL) };
    }
}

/// Has `child` ended? Unlike `try_wait`, asking does not reap it: until it is waited for, it
/// keeps its pid, and its group keeps its id.
fn has_ended(child: &Child) -> std::io::Result<bool> {
    // SAFETY: waitid writes the siginfo it is given and nothing else; it is all zeroes first, so
    // a child that has not ended leaves `si_pid` at 0.
    unsafe {
        let mut info: libc::siginfo_t = std::mem::zeroed();
        let options = libc::WEXITED | libc::WNOWAIT | libc::WNOHANG;
        if libc::waitid(libc::P_PID, child.id(), &mut info, options) != 0 {
            return Err(std::io::Error::last_os_error());
        }
        Ok(info.si_pid() != 0)
    }
}

/// End a child that took too long, or that cannot go on, and everything it started. The child
/// has not been waited for, so its pid and its group are still its own. Then reap it.
fn kill_group(child: &mut Child) {
    end_group(child);
    let _ = child.kill();
    let _ = child.wait();
}

/// Run `cmd` with `stdin` as its input (none when `None`) and wait for it, at most `timeout`.
/// `None` means it took longer: it and everything it started were killed, and it was reaped. The
/// caller judges the exit with an [`Exit`].
///
/// The child leads a process group of its own, so that what it forked (an agent's helper, a
/// shell's `sleep`) can be ended with it: on a timeout, and when the child has ended, since
/// whatever of its group is still there then is a leftover that would hold the output pipes open.
/// An exit is seen without reaping the child, the group is ended, and only then is the child
/// reaped: a pid that was reaped is free for another process, which must never be hit by it.
/// The group is noted in [`children`] while it lives, so that a signal to eye ends it too.
///
/// The input goes in on a thread of its own, so a prompt larger than the pipe never blocks the
/// wait; both output pipes are read as the child writes, so a chatty child never stalls on them.
pub(super) fn run(
    mut cmd: Command,
    stdin: Option<String>,
    timeout: Duration,
) -> Result<Option<Run>> {
    children::ensure_running()?;
    cmd.stdin(if stdin.is_some() {
        Stdio::piped()
    } else {
        Stdio::null()
    })
    .stdout(Stdio::piped())
    .stderr(Stdio::piped())
    .process_group(0);
    let mut child = crate::platform::retry_busy(|| cmd.spawn()).with_context(|| {
        format!(
            "starting `{}` (is it on PATH?)",
            cmd.get_program().to_string_lossy()
        )
    })?;
    let noted = match children::Noted::new(child.id()) {
        Ok(noted) => noted,
        Err(e) => {
            kill_group(&mut child);
            return Err(e);
        }
    };
    let writer = child.stdin.take().zip(stdin).map(|(mut pipe, text)| {
        std::thread::spawn(move || {
            let _ = pipe.write_all(text.as_bytes());
        })
    });
    let out = child.stdout.take().map(drain);
    let err = child.stderr.take().map(drain);
    let start = Instant::now();
    let status = loop {
        match has_ended(&child) {
            Ok(true) => {
                // end what is left of the group while the child still holds its pid, then reap
                // it, then let the group go from the table of live runs
                end_group(&child);
                let status = child.wait();
                drop(noted);
                break status?;
            }
            Ok(false) if start.elapsed() > timeout => {
                kill_group(&mut child);
                return Ok(None);
            }
            Ok(false) => std::thread::sleep(POLL),
            Err(e) => {
                kill_group(&mut child);
                return Err(e.into());
            }
        }
    };
    let _ = writer.map(JoinHandle::join);
    let bytes = |h: Option<JoinHandle<Vec<u8>>>| h.map(|h| h.join().unwrap_or_default());
    Ok(Some(Run {
        status,
        stdout: bytes(out).unwrap_or_default(),
        stderr: bytes(err).unwrap_or_default(),
    }))
}

/// A reply without the code fence it may be wrapped in.
pub(super) fn unfenced(text: &str) -> &str {
    let t = text.trim();
    t.strip_prefix("```json")
        .or_else(|| t.strip_prefix("```"))
        .map_or(t, |r| r.trim_end_matches("```").trim())
}

/// The JSON in a reply that may be wrapped in a code fence.
pub(super) fn json_in(text: &str) -> serde_json::Result<Value> {
    serde_json::from_str(unfenced(text))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_comes_out_of_a_fence_or_none() {
        assert_eq!(json_in("{\"a\":1}").unwrap()["a"], 1);
        assert_eq!(json_in("```json\n{\"a\":2}\n```").unwrap()["a"], 2);
        assert_eq!(json_in("```\n{\"a\":3}\n```\n").unwrap()["a"], 3);
        assert_eq!(json_in("  \n{\"a\":4}  ").unwrap()["a"], 4);
    }

    #[test]
    fn a_sentence_around_the_json_is_not_json() {
        assert!(json_in("Sure! {\"a\":1}").is_err());
        assert!(json_in("").is_err());
        assert_eq!(unfenced("Sure! {\"a\":1}"), "Sure! {\"a\":1}");
    }

    fn sh(script: &str) -> Command {
        let mut cmd = Command::new("sh");
        cmd.args(["-c", script]);
        cmd
    }

    fn finished(cmd: Command, stdin: Option<&str>) -> Run {
        run(cmd, stdin.map(String::from), Duration::from_secs(30))
            .unwrap()
            .expect("the child ended in time")
    }

    #[test]
    fn a_child_that_outlives_its_time_is_killed_and_reaped() {
        let dir = tempfile::tempdir().unwrap();
        let pid_file = dir.path().join("pid");
        let mut cmd = sh(r#"echo $$ > "$0"; exec sleep 60"#);
        cmd.arg(&pid_file);
        let started = Instant::now();
        let ended = run(cmd, None, Duration::from_secs(1)).unwrap();
        assert!(ended.is_none(), "an answer that never came is no answer");
        assert!(
            started.elapsed() < Duration::from_secs(30),
            "the wait ended with the kill, not with the sleep"
        );
        // a zombie would still answer signal 0: only a child that was waited for is gone
        let pid = std::fs::read_to_string(&pid_file).unwrap();
        let gone = !sh(r#"kill -0 "$0" 2>/dev/null"#)
            .arg(pid.trim())
            .status()
            .unwrap()
            .success();
        assert!(gone, "process {} is still there", pid.trim());
    }

    /// Is `pid` still a process? A zombie answers signal 0 too, and `init` reaps an orphan within
    /// moments, so the check is repeated before it says yes.
    fn still_there(pid: &str) -> bool {
        let alive = || {
            sh(r#"kill -0 "$0" 2>/dev/null"#)
                .arg(pid)
                .status()
                .unwrap()
                .success()
        };
        (0..100).any(|_| {
            let up = alive();
            if up {
                std::thread::sleep(Duration::from_millis(50));
            }
            up
        }) && alive()
    }

    #[test]
    fn a_timeout_ends_what_the_child_started_too() {
        let dir = tempfile::tempdir().unwrap();
        let pid_file = dir.path().join("pid");
        // the shell forks a long sleep of its own and waits for it, as an agent waits for a helper
        let mut cmd = sh(r#"sleep 60 & echo $! > "$0"; wait"#);
        cmd.arg(&pid_file);
        let started = Instant::now();
        let ended = run(cmd, None, Duration::from_secs(1)).unwrap();
        assert!(ended.is_none(), "an answer that never came is no answer");
        assert!(
            started.elapsed() < Duration::from_secs(30),
            "the wait ended with the kill, not with the sleep"
        );
        let pid = std::fs::read_to_string(&pid_file).unwrap();
        assert!(
            !still_there(pid.trim()),
            "the sleep the child forked ({}) outlived the timeout",
            pid.trim()
        );
    }

    #[test]
    fn a_helper_that_outlives_the_child_cannot_hold_the_output_open() {
        let dir = tempfile::tempdir().unwrap();
        let pid_file = dir.path().join("pid");
        // the sleep keeps stdout open after the shell has answered and gone
        let mut cmd = sh(r#"sleep 60 & echo $! > "$0"; echo answer"#);
        cmd.arg(&pid_file);
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(run(cmd, None, Duration::from_secs(30)));
        });
        let run = rx
            .recv_timeout(Duration::from_secs(15))
            .expect("the run waited for the helper's end, not the child's")
            .unwrap()
            .expect("the child ended in time");
        assert!(run.status.success());
        assert_eq!(run.stdout_text(), "answer\n", "what the child said");
        let pid = std::fs::read_to_string(&pid_file).unwrap();
        assert!(
            !still_there(pid.trim()),
            "the helper ({}) outlived the child that started it",
            pid.trim()
        );
    }

    #[test]
    fn an_exit_is_seen_without_reaping_the_child() {
        let mut child = sh("exit 3").spawn().unwrap();
        let since = Instant::now();
        while !has_ended(&child).unwrap() {
            assert!(since.elapsed() < Duration::from_secs(30), "no exit seen");
            std::thread::sleep(Duration::from_millis(10));
        }
        // a zombie still answers signal 0: the pid, and the group id with it, is not free yet
        // SAFETY: signal 0 only asks whether the process exists.
        assert_eq!(unsafe { libc::kill(child.id() as libc::pid_t, 0) }, 0);
        assert!(has_ended(&child).unwrap(), "asking again changes nothing");
        assert_eq!(
            child.wait().unwrap().code(),
            Some(3),
            "the status is still to be had"
        );
    }

    #[test]
    fn a_child_that_still_runs_has_not_ended() {
        let mut child = Command::new("sleep").arg("60").spawn().unwrap();
        assert!(!has_ended(&child).unwrap());
        child.kill().unwrap();
        child.wait().unwrap();
    }

    #[test]
    fn a_child_killed_by_a_signal_gives_that_signal() {
        use std::os::unix::process::ExitStatusExt;
        let run = finished(sh("kill -KILL $$"), None);
        assert_eq!(run.status.signal(), Some(libc::SIGKILL));
    }

    #[test]
    fn a_child_leads_a_process_group_of_its_own() {
        let run = finished(sh("echo $$; ps -o pgid= -p $$"), None);
        let out = run.stdout_text();
        let mut words = out.split_whitespace();
        let (pid, pgid) = (words.next().unwrap(), words.next().unwrap());
        assert_eq!(pid, pgid, "the child's group is its own");
        // SAFETY: getpgrp reads this process's group and touches no memory.
        let ours = unsafe { libc::getpgrp() };
        assert_ne!(
            pgid,
            ours.to_string(),
            "not eye's group, which a timeout must not touch"
        );
    }

    #[test]
    fn a_prompt_larger_than_the_pipe_goes_in_while_the_answer_comes_out() {
        // `cat` stops reading while its own output is not read: a runner that wrote the prompt
        // first and read afterwards would stall on both ends
        let prompt: String = "0123456789abcdef".repeat(1 << 16);
        let run = finished(Command::new("cat"), Some(&prompt));
        assert!(run.status.success());
        assert_eq!(run.stdout.len(), 1 << 20);
        assert_eq!(run.stdout_text(), prompt);
    }

    #[test]
    fn a_child_with_no_input_gets_a_closed_stdin() {
        let run = finished(Command::new("cat"), None);
        assert!(run.status.success());
        assert!(run.stdout.is_empty());
    }

    #[test]
    fn a_child_that_closes_stdout_early_is_waited_for_to_the_end() {
        let run = finished(sh("exec 1>&-; sleep 0.3; echo late >&2; exit 3"), None);
        assert_eq!(run.status.code(), Some(3));
        assert!(run.stdout.is_empty());
        assert_eq!(run.stderr_text(), "late\n", "what came after stdout closed");
    }

    #[test]
    fn a_child_that_writes_a_lot_to_stderr_does_not_stall() {
        let run = finished(sh("head -c 4194304 /dev/zero >&2; echo done"), None);
        assert!(run.status.success());
        assert_eq!(run.stderr.len(), 4 << 20);
        assert_eq!(run.stdout_text(), "done\n");
    }

    #[test]
    fn a_failed_exit_with_output_is_taken_only_by_the_rule_that_says_so() {
        let answered_then_failed = finished(sh("echo answer; exit 1"), None);
        assert!(!Exit::Success.accepts(&answered_then_failed));
        assert!(Exit::SuccessOrOutput.accepts(&answered_then_failed));
        let failed = finished(sh("echo oops >&2; exit 1"), None);
        assert!(!Exit::Success.accepts(&failed));
        assert!(!Exit::SuccessOrOutput.accepts(&failed));
        let silent = finished(sh("exit 0"), None);
        assert!(Exit::Success.accepts(&silent));
        assert!(Exit::SuccessOrOutput.accepts(&silent));
    }

    #[test]
    fn a_program_that_is_not_there_is_named_in_the_error() {
        let e = run(
            Command::new("/nonexistent/eye-test-program"),
            None,
            Duration::from_secs(1),
        )
        .err()
        .expect("nothing to run")
        .to_string();
        assert_eq!(
            e,
            "starting `/nonexistent/eye-test-program` (is it on PATH?)"
        );
    }

    #[test]
    fn a_drained_pipe_gives_all_of_what_was_written() {
        let big = vec![b'x'; 1 << 20];
        assert_eq!(
            drain(std::io::Cursor::new(big.clone())).join().unwrap(),
            big
        );
        assert!(drain(std::io::empty()).join().unwrap().is_empty());
    }
}
