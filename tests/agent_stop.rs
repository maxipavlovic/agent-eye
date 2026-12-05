//! Stopping eye ends the agent runs it started. A run's agent leads a process group of its own
//! (so a timeout can end what it forked), which Ctrl-C and SIGTERM aimed at eye do not reach: the
//! agent would finish alone, on the user's plan. The stand-in agent here forks a long `sleep`
//! and waits for it; after the signal, nothing of its group may be left.

#[allow(dead_code)]
#[path = "support/fixtures.rs"]
mod fixtures;
#[allow(dead_code)]
#[path = "support/world.rs"]
mod world;

use std::os::unix::fs::PermissionsExt;
use std::os::unix::process::ExitStatusExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Stdio};
use std::time::{Duration, Instant};

/// A session of the Codex fixture that has no summary yet.
const SESSION: &str = "019a6b2e-7c10-7a41-9d3e-5f0c2b7a1e44";

const HELP: &str = "Usage: codex exec [OPTIONS] [PROMPT] --ephemeral --ignore-user-config --ignore-rules --skip-git-repo-check --output-schema <FILE> -o, --output-last-message <FILE>";

/// A home with the Codex fixture, a `codex` that forks a sleep and waits for it, and a config
/// that summarizes with it.
struct Setup {
    _tmp: tempfile::TempDir,
    home: PathBuf,
    stub: PathBuf,
    /// The pids the stand-in agent writes down: its own and its helper's.
    pids: PathBuf,
}

fn setup() -> Setup {
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path().join("home");
    let codex = tmp.path().join("codex-home");
    fixtures::copy_dir(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/codex-home"),
        &codex,
    );
    let eye = home.join(".agent-eye");
    std::fs::create_dir_all(&eye).unwrap();
    std::fs::write(
        eye.join("config.toml"),
        format!(
            "[agents]\nenabled = [\"codex\"]\n[agents.codex]\ndir = \"{}\"\n[summary]\nenabled = true\nagent = \"codex\"\nauto_days = 100000\n",
            codex.display()
        ),
    )
    .unwrap();
    let bin = tmp.path().join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    let pids = bin.join("pids");
    let stub = bin.join("codex");
    std::fs::write(
        &stub,
        format!(
            "#!/bin/sh\nd=\"$(dirname \"$0\")\"\n\
             if [ \"$1\" = exec ] && [ \"$2\" = --help ]; then echo '{HELP}'; exit 0; fi\n\
             echo $$ >> \"$d/pids\"\nsleep 600 &\necho $! >> \"$d/pids\"\nwait\n"
        ),
    )
    .unwrap();
    std::fs::set_permissions(&stub, std::fs::Permissions::from_mode(0o755)).unwrap();
    Setup {
        _tmp: tmp,
        home,
        stub,
        pids,
    }
}

impl Setup {
    /// Index the fixture's sessions, so a command can name one.
    fn scan(&self) {
        let out = world::eye_at(&self.home)
            .env("EYE_CODEX_BIN", &self.stub)
            .arg("scan")
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
    }

    /// `eye <args>` on this home, with the stand-in agent as `codex`.
    fn eye(&self, args: &[&str]) -> Eye {
        let child = world::eye_at(&self.home)
            .env("EYE_CODEX_BIN", &self.stub)
            .args(args)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        Eye {
            child,
            pids: self.pids.clone(),
        }
    }
}

/// A running eye. When the test ends, however it ends, eye and every process the stand-in agent
/// wrote down are killed, so a failing run leaves no sleep behind.
struct Eye {
    child: Child,
    pids: PathBuf,
}

impl Eye {
    /// The pids the stand-in agent has written down so far.
    fn agent_pids(&self) -> Vec<libc::pid_t> {
        std::fs::read_to_string(&self.pids)
            .unwrap_or_default()
            .lines()
            .filter_map(|l| l.trim().parse().ok())
            .collect()
    }

    /// Wait until the stand-in agent has forked its sleep (two pids written).
    fn wait_for_the_agent(&mut self) {
        let since = Instant::now();
        while self.agent_pids().len() < 2 {
            assert!(
                self.child.try_wait().unwrap().is_none(),
                "eye ended before it started the agent"
            );
            assert!(
                since.elapsed() < Duration::from_secs(60),
                "no agent started"
            );
            std::thread::sleep(Duration::from_millis(50));
        }
    }

    /// Send eye `signal` and wait for it to end.
    fn signal_and_wait(&mut self, signal: libc::c_int) -> std::process::ExitStatus {
        // SAFETY: a signal to the child this test started.
        unsafe { libc::kill(self.child.id() as libc::pid_t, signal) };
        let since = Instant::now();
        loop {
            if let Some(status) = self.child.try_wait().unwrap() {
                return status;
            }
            assert!(
                since.elapsed() < Duration::from_secs(60),
                "eye did not end on signal {signal}"
            );
            std::thread::sleep(Duration::from_millis(50));
        }
    }
}

impl Drop for Eye {
    fn drop(&mut self) {
        // SAFETY: signals to processes this test started.
        unsafe { libc::kill(self.child.id() as libc::pid_t, libc::SIGKILL) };
        for pid in self.agent_pids() {
            unsafe { libc::kill(pid, libc::SIGKILL) };
        }
        let _ = self.child.wait();
    }
}

/// Is `pid` still a process? An orphan that was killed is reaped within moments, so the check
/// is repeated for a while before it says yes.
fn still_there(pid: libc::pid_t) -> bool {
    let alive = || {
        // SAFETY: signal 0 only asks whether the process exists.
        unsafe { libc::kill(pid, 0) == 0 }
    };
    let since = Instant::now();
    while alive() {
        if since.elapsed() > Duration::from_secs(10) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    false
}

fn assert_nothing_left(eye: &Eye) {
    let pids = eye.agent_pids();
    assert!(pids.len() >= 2, "the agent and its helper: {pids:?}");
    for pid in pids {
        assert!(
            !still_there(pid),
            "process {pid} of the agent's group is still there"
        );
    }
}

#[test]
fn a_signal_to_a_command_that_runs_an_agent_ends_the_agent_and_what_it_forked() {
    for signal in [libc::SIGINT, libc::SIGTERM, libc::SIGHUP] {
        let s = setup();
        s.scan();
        let mut eye = s.eye(&["summarize", SESSION]);
        eye.wait_for_the_agent();
        let status = eye.signal_and_wait(signal);
        assert_eq!(
            status.signal(),
            Some(signal),
            "eye still ends of the signal it got, as it did without a handler"
        );
        assert_nothing_left(&eye);
    }
}

#[test]
fn stopping_the_daemon_ends_the_agents_it_runs_and_what_they_forked() {
    let s = setup();
    let mut eye = s.eye(&["daemon", "--no-board"]);
    eye.wait_for_the_agent();
    let status = eye.signal_and_wait(libc::SIGTERM);
    assert!(
        status.success(),
        "the daemon still stops in order: {status:?}"
    );
    assert_nothing_left(&eye);
}
