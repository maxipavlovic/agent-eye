//! An upgrade replaces the binary under a running daemon (`brew upgrade`, `cargo install`, a new
//! copy). The daemon must notice and run the new binary in its place, in the same process, unless
//! a stop signal comes first: `agent-eye install` swaps the binary and then restarts the service,
//! and that stop must not be answered with the new binary.

#[allow(dead_code)]
#[path = "support/fixtures.rs"]
mod fixtures;

use std::io::{Read, Write};
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

/// Stops the daemon when the test ends, however it ends.
struct Daemon(Child);

impl Drop for Daemon {
    fn drop(&mut self) {
        if self.0.try_wait().ok().flatten().is_some() {
            return;
        }
        // SAFETY: a signal to the child this test started.
        unsafe { libc::kill(self.0.id() as i32, libc::SIGTERM) };
        let _ = self.0.wait();
    }
}

/// Wait until the daemon's log has `n` lines containing `what`; the log as it is then.
fn wait_for(log: &Path, what: &str, n: usize) -> String {
    let since = Instant::now();
    loop {
        let text = std::fs::read_to_string(log).unwrap_or_default();
        if text.matches(what).count() >= n {
            return text;
        }
        assert!(
            since.elapsed() < Duration::from_secs(30),
            "no {n} × '{what}' in the log:\n{text}"
        );
        std::thread::sleep(Duration::from_millis(100));
    }
}

/// A daemon started from a copy of the binary in `home/bin`, with `home` as HOME.
fn start(home: &Path, args: &[&str]) -> Daemon {
    start_with(home, args, &[])
}

/// The same, with more environment variables.
fn start_with(home: &Path, args: &[&str], env: &[(&str, &Path)]) -> Daemon {
    let bin = home.join("bin/agent-eye");
    std::fs::create_dir_all(bin.parent().unwrap()).unwrap();
    std::fs::copy(env!("CARGO_BIN_EXE_agent-eye"), &bin).unwrap();
    // Linux refuses to start a program another thread still has open for writing ("text file
    // busy"): the test beside this one may have forked while the copy above was open. It passes.
    let mut tries = 0;
    let child = loop {
        let spawned = Command::new(&bin)
            .arg("daemon")
            .args(args)
            .env("HOME", home)
            .env_remove("EYE_HOME")
            .env_remove("EYE_CLAUDE_DIR")
            .env_remove("EYE_CLAUDE_BIN")
            .env_remove("EYE_CODEX_BIN")
            .env_remove("CODEX_HOME")
            .envs(env.iter().copied())
            .env("PATH", "/usr/bin:/bin")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn();
        match spawned {
            Err(e) if e.kind() == std::io::ErrorKind::ExecutableFileBusy && tries < 20 => {
                tries += 1;
                std::thread::sleep(Duration::from_millis(25));
            }
            r => break r.unwrap(),
        }
    };
    Daemon(child)
}

/// The upgrade: a new file renamed over the binary, as installers do.
fn swap_the_binary(home: &Path) {
    let new = home.join("bin/agent-eye.new");
    std::fs::copy(env!("CARGO_BIN_EXE_agent-eye"), &new).unwrap();
    std::fs::rename(&new, home.join("bin/agent-eye")).unwrap();
}

/// The upgrade, then the same process must start again, from the new file.
fn upgrade_and_expect_a_restart(home: &Path, daemon: &mut Daemon) {
    let started = format!("daemon start pid {}", daemon.0.id());
    let log = home.join(".agent-eye/logs/daemon.log");
    wait_for(&log, &started, 1);
    swap_the_binary(home);
    let text = wait_for(&log, &started, 2);
    assert!(text.contains("the binary was upgraded"), "{text}");
    assert!(
        daemon.0.try_wait().unwrap().is_none(),
        "the same process runs on: {text}"
    );
}

#[test]
fn a_replaced_binary_takes_over_the_running_daemon() {
    let t = tempfile::tempdir().unwrap();
    let mut daemon = start(t.path(), &["--no-board"]);
    upgrade_and_expect_a_restart(t.path(), &mut daemon);
}

/// A daemon that serves the board, and a browser's event stream that stays connected to it.
fn daemon_with_an_open_board(t: &Path) -> (Daemon, std::net::TcpStream) {
    let port = std::net::TcpListener::bind("127.0.0.1:0")
        .unwrap()
        .local_addr()
        .unwrap()
        .port();
    let home = t.join(".agent-eye");
    std::fs::create_dir_all(&home).unwrap();
    std::fs::write(
        home.join("config.toml"),
        format!("[board]\nenabled = true\nport = {port}\n"),
    )
    .unwrap();
    std::fs::write(home.join("board.token"), "e".repeat(64)).unwrap();
    let daemon = start(t, &[]);
    wait_for(&home.join("logs/daemon.log"), "board at", 1);
    // the first start after an upgrade replaces a token made by an older eye
    let token = std::fs::read_to_string(home.join("board.token")).unwrap();
    assert_eq!(token.len(), 64);
    assert_ne!(token, "e".repeat(64));
    let mut events = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
    write!(
        events,
        "GET /api/events HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nx-eye-token: {token}\r\n\r\n"
    )
    .unwrap();
    let mut head = [0u8; 12];
    events.read_exact(&mut head).unwrap();
    assert_eq!(&head, b"HTTP/1.1 200");
    (daemon, events)
}

#[test]
fn an_open_board_does_not_hold_the_restart_up() {
    // a browser with the board open keeps its event stream connected for good
    let t = tempfile::tempdir().unwrap();
    let (mut daemon, _events) = daemon_with_an_open_board(t.path());
    upgrade_and_expect_a_restart(t.path(), &mut daemon);
}

/// Swap the binary and wait until the daemon says it noticed; the log's path.
fn upgrade_until_noticed(home: &Path, daemon: &Daemon) -> std::path::PathBuf {
    let log = home.join(".agent-eye/logs/daemon.log");
    wait_for(&log, &format!("daemon start pid {}", daemon.0.id()), 1);
    swap_the_binary(home);
    wait_for(&log, "the binary was upgraded", 1);
    log
}

/// SIGTERM the daemon. It must end, with a plain stop's status, in far less than a restart's wait
/// (a minute), and never start a second time: the log holds one start.
fn assert_a_sigterm_ends_it(daemon: &mut Daemon, log: &Path) {
    // SAFETY: a signal to the child this test started.
    unsafe { libc::kill(daemon.0.id() as i32, libc::SIGTERM) };
    let since = Instant::now();
    let status = loop {
        if let Some(status) = daemon.0.try_wait().unwrap() {
            break status;
        }
        assert!(
            since.elapsed() < Duration::from_secs(15),
            "the daemon runs on after SIGTERM:\n{}",
            std::fs::read_to_string(log).unwrap_or_default()
        );
        std::thread::sleep(Duration::from_millis(50));
    };
    let text = std::fs::read_to_string(log).unwrap();
    assert!(status.success(), "{status:?}\n{text}");
    assert_eq!(text.matches("daemon start pid").count(), 1, "{text}");
    assert!(text.contains("daemon stop"), "{text}");
}

#[test]
fn a_sigterm_right_after_the_upgrade_was_noticed_ends_the_daemon() {
    // `agent-eye install` swaps the binary and then kickstarts the service
    let t = tempfile::tempdir().unwrap();
    let (mut daemon, _events) = daemon_with_an_open_board(t.path());
    let log = upgrade_until_noticed(t.path(), &daemon);
    assert_a_sigterm_ends_it(&mut daemon, &log);
}

#[test]
fn a_sigterm_while_the_board_shuts_down_for_the_upgrade_ends_the_daemon() {
    // the open stream holds the shutdown for two seconds: the signal comes in the middle of them,
    // after the daemon's own request to stop has been taken
    let t = tempfile::tempdir().unwrap();
    let (mut daemon, _events) = daemon_with_an_open_board(t.path());
    let log = upgrade_until_noticed(t.path(), &daemon);
    // the request is taken within half a second; the two seconds end long after this
    std::thread::sleep(Duration::from_millis(700));
    assert_a_sigterm_ends_it(&mut daemon, &log);
}

/// What `codex exec --help` says of the flags eye needs (as in `tests/agent_stop.rs`).
const HELP: &str = "Usage: codex exec [OPTIONS] [PROMPT] --ephemeral --ignore-user-config --ignore-rules --skip-git-repo-check --output-schema <FILE> -o, --output-last-message <FILE>";

/// A stand-in `codex` that forks a long `sleep` and waits for it: a summary that never ends. Each
/// run writes its pid and the sleep's to a `<pid>.pids` file next to it, whole, once both are known.
struct SlowAgent {
    stub: std::path::PathBuf,
}

impl SlowAgent {
    /// The Codex fixture home, a config that summarizes with the stand-in, and the stand-in.
    fn set_up(t: &Path) -> SlowAgent {
        let codex = t.join("codex-home");
        fixtures::copy_dir(
            &Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/codex-home"),
            &codex,
        );
        let eye = t.join(".agent-eye");
        std::fs::create_dir_all(&eye).unwrap();
        std::fs::write(
            eye.join("config.toml"),
            format!(
                "[agents]\nenabled = [\"codex\"]\n[agents.codex]\ndir = \"{}\"\n[summary]\nenabled = true\nagent = \"codex\"\nauto_days = 100000\n",
                codex.display()
            ),
        )
        .unwrap();
        let bin = t.join("agent-bin");
        std::fs::create_dir_all(&bin).unwrap();
        let stub = bin.join("codex");
        std::fs::write(
            &stub,
            format!(
                "#!/bin/sh\nd=\"$(dirname \"$0\")\"\n\
                 if [ \"$1\" = exec ] && [ \"$2\" = --help ]; then echo '{HELP}'; exit 0; fi\n\
                 sleep 600 &\nprintf '%s %s\\n' $$ $! > \"$d/$$.part\"\nmv \"$d/$$.part\" \"$d/$$.pids\"\nwait\n"
            ),
        )
        .unwrap();
        std::fs::set_permissions(&stub, std::fs::Permissions::from_mode(0o755)).unwrap();
        SlowAgent { stub }
    }

    /// The pids the runs have written down so far: each run's own and its helper's.
    fn pids(&self) -> Vec<i32> {
        let mut pids = vec![];
        for file in std::fs::read_dir(self.stub.parent().unwrap())
            .unwrap()
            .flatten()
        {
            if file.path().extension().is_some_and(|e| e == "pids") {
                let text = std::fs::read_to_string(file.path()).unwrap_or_default();
                pids.extend(
                    text.split_whitespace()
                        .filter_map(|p| p.parse::<i32>().ok()),
                );
            }
        }
        pids
    }

    fn wait_until_one_runs(&self) {
        let since = Instant::now();
        while self.pids().is_empty() {
            assert!(
                since.elapsed() < Duration::from_secs(60),
                "no agent started"
            );
            std::thread::sleep(Duration::from_millis(50));
        }
    }
}

impl Drop for SlowAgent {
    fn drop(&mut self) {
        for pid in self.pids() {
            // SAFETY: a signal to a process this test started.
            unsafe { libc::kill(pid, libc::SIGKILL) };
        }
    }
}

fn still_there(pid: i32) -> bool {
    let since = Instant::now();
    // SAFETY: signal 0 only asks whether the process exists.
    while unsafe { libc::kill(pid, 0) } == 0 {
        if since.elapsed() > Duration::from_secs(10) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    false
}

#[test]
fn a_sigterm_while_the_restart_waits_for_a_busy_job_ends_the_daemon() {
    // a summary under way holds the restart for up to a minute; a daemon without a board has
    // nothing else that takes the signal in
    let t = tempfile::tempdir().unwrap();
    let agent = SlowAgent::set_up(t.path());
    let mut daemon = start_with(t.path(), &["--no-board"], &[("EYE_CODEX_BIN", &agent.stub)]);
    agent.wait_until_one_runs();
    let log = upgrade_until_noticed(t.path(), &daemon);
    assert_a_sigterm_ends_it(&mut daemon, &log);
    let pids = agent.pids();
    assert!(pids.len() >= 2, "the agent and its helper: {pids:?}");
    for pid in pids {
        assert!(!still_there(pid), "process {pid} of the agent run is left");
    }
}
