//! `eye decisions --read` on the binary, with a stand-in `claude`: what it prints as it goes, how
//! many calls it makes at once, and that Ctrl-C ends every call that is running. The shape of the
//! transcripts is the one `tests/decisions.rs` writes (a prompt, and a reply that asks a
//! question).

#[allow(dead_code)]
#[path = "support/world.rs"]
mod world;

use std::os::unix::fs::PermissionsExt;
use std::os::unix::process::ExitStatusExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Stdio};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// An eye home with `sessions` old Claude sessions, a config that reads them for decisions with
/// `sonnet`, and `<tmp>/bin/claude` that runs `stub`.
struct Setup {
    tmp: tempfile::TempDir,
    home: PathBuf,
}

fn setup(sessions: usize, stub: &str) -> Setup {
    let tmp = tempfile::tempdir().unwrap();
    let home = tmp.path().join("home");
    let claude = tmp.path().join("claude");
    let dir = claude.join("projects/-work-demo");
    std::fs::create_dir_all(&dir).unwrap();
    // three hours ago, so every session is quiet and inside the twelve weeks the pass looks back
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_millis() as i64;
    let at = |minute: i64| {
        jiff::Timestamp::from_millisecond(now - 3 * 3_600_000 + minute * 60_000)
            .unwrap()
            .to_string()
    };
    for i in 0..sessions {
        let sid = format!("{i:08x}-0000-4000-8000-000000000000");
        let line = |role: &str, minute: i64, content: &str| {
            format!(
                r#"{{"type":"{role}","sessionId":"{sid}","cwd":"/work/demo","timestamp":"{}","message":{{"role":"{role}","content":{content}}}}}"#,
                at(minute + i as i64 * 2)
            )
        };
        let text = [
            line("user", 0, r#""use the keychain for tokens""#),
            line(
                "assistant",
                1,
                r#"[{"type":"text","text":"Done. Who rotates the key?"}]"#,
            ),
        ]
        .join("\n");
        std::fs::write(dir.join(format!("{sid}.jsonl")), text + "\n").unwrap();
    }
    let eye = home.join(".agent-eye");
    std::fs::create_dir_all(&eye).unwrap();
    std::fs::write(
        eye.join("config.toml"),
        format!(
            "[agents]\nenabled = [\"claude\"]\n[agents.claude]\ndir = \"{}\"\n[summary]\nmodel = \"sonnet\"\n",
            claude.display()
        ),
    )
    .unwrap();
    let bin = tmp.path().join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    std::fs::write(
        bin.join("claude"),
        format!("#!/bin/sh\nd=\"$(dirname \"$0\")\"\n{stub}\n"),
    )
    .unwrap();
    std::fs::set_permissions(bin.join("claude"), std::fs::Permissions::from_mode(0o755)).unwrap();
    Setup { tmp, home }
}

impl Setup {
    fn bin(&self) -> PathBuf {
        self.tmp.path().join("bin")
    }

    fn eye(&self, args: &[&str]) -> std::process::Command {
        let mut cmd = world::eye_at(&self.home);
        cmd.env("EYE_CLAUDE_BIN", self.bin().join("claude"))
            .args(args);
        cmd
    }
}

/// A stand-in that notes how many runs are alive when it starts, takes a while, and answers with
/// one decision and one question.
const ANSWERS: &str = r#"mkdir -p "$d/live"
touch "$d/live/$$"
ls "$d/live" | wc -l | tr -d ' ' >> "$d/alive.log"
sleep 0.5
rm -f "$d/live/$$"
echo '{"structured_output":{"decisions":[{"text":"Keep tokens in the OS keychain","status":"accepted","quote":"keychain"}],"open_questions":[{"text":"Who rotates the key?","quote":"who rotates"}]}}'"#;

/// The most runs that were alive together, as the stand-ins saw it.
fn most_at_once(bin: &Path) -> usize {
    std::fs::read_to_string(bin.join("alive.log"))
        .unwrap_or_default()
        .lines()
        .filter_map(|l| l.parse().ok())
        .max()
        .unwrap_or(0)
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

#[test]
fn read_says_what_it_takes_and_each_session_it_finishes_and_runs_four_at_a_time() {
    let s = setup(9, ANSWERS);
    let out = s.eye(&["decisions", "--read", "3"]).output().unwrap();
    let (stdout, stderr) = (text(&out.stdout), text(&out.stderr));
    assert!(out.status.success(), "{stderr}");
    let lines: Vec<&str> = stderr.lines().collect();
    assert_eq!(
        lines[0],
        "9 sessions wait; reading up to 3, newest first, 3 at a time"
    );
    // one line a session, numbered as they finish, with the project and the title
    assert_eq!(lines.len(), 4, "{stderr}");
    for (i, line) in lines[1..].iter().enumerate() {
        let head = format!("[{}/3] demo · use the keychain for tokens · 2 items", i + 1);
        assert_eq!(*line, head, "{stderr}");
    }
    assert_eq!(
        stdout.trim(),
        "3 sessions read, 6 items stored; 6 sessions still to read: run it again, or the night reads them"
    );
    assert!(most_at_once(&s.bin()) <= 3);

    // `all` reads the rest, four at a time
    let out = s.eye(&["decisions", "--read", "all"]).output().unwrap();
    let (stdout, stderr) = (text(&out.stdout), text(&out.stderr));
    assert!(out.status.success(), "{stderr}");
    assert!(
        stderr.starts_with("6 sessions wait; reading up to 6, newest first, 4 at a time\n"),
        "{stderr}"
    );
    assert_eq!(stderr.lines().count(), 7, "{stderr}");
    assert!(stderr.contains("[6/6] demo · "), "{stderr}");
    assert_eq!(stdout.trim(), "6 sessions read, 12 items stored");
    assert_eq!(most_at_once(&s.bin()), 4);

    // and now nothing waits
    let out = s.eye(&["decisions", "--read"]).output().unwrap();
    assert!(text(&out.stdout).starts_with("Nothing new to read"));
    assert_eq!(text(&out.stderr), "");
}

#[test]
fn read_refuses_a_count_under_one_and_says_why() {
    let s = setup(1, ANSWERS);
    for count in ["0", "-2"] {
        let out = s.eye(&["decisions", "--read", count]).output().unwrap();
        assert!(!out.status.success());
        let stderr = text(&out.stderr);
        assert!(
            stderr.contains("reads nothing: use a number from 1, or all"),
            "{count}: {stderr}"
        );
    }
    assert!(
        !s.bin().join("alive.log").exists(),
        "nobody was asked for a count that reads nothing"
    );
}

/// A stand-in that writes down its pid and its helper's, and waits for the helper.
const HANGS: &str = r#"echo $$ >> "$d/pids"
sleep 600 &
echo $! >> "$d/pids"
wait"#;

/// A running eye. When the test ends, however it ends, eye and every process the stand-in wrote
/// down are killed, so a failing run leaves no sleep behind.
struct Eye {
    child: Child,
    pids: PathBuf,
}

impl Eye {
    fn agent_pids(&self) -> Vec<libc::pid_t> {
        std::fs::read_to_string(&self.pids)
            .unwrap_or_default()
            .lines()
            .filter_map(|l| l.trim().parse().ok())
            .collect()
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

/// Is `pid` still a process? An orphan that was killed is reaped within moments, so the check is
/// repeated for a while before it says yes.
fn still_there(pid: libc::pid_t) -> bool {
    // SAFETY: signal 0 only asks whether the process exists.
    let alive = || unsafe { libc::kill(pid, 0) == 0 };
    let since = Instant::now();
    while alive() {
        if since.elapsed() > Duration::from_secs(10) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    false
}

#[test]
fn ctrl_c_with_four_calls_running_ends_every_one_and_what_each_started() {
    let s = setup(6, HANGS);
    let mut cmd = s.eye(&["decisions", "--read"]);
    cmd.stdout(Stdio::null()).stderr(Stdio::null());
    let mut eye = Eye {
        child: cmd.spawn().unwrap(),
        pids: s.bin().join("pids"),
    };
    // four stand-ins, each with its helper: eight pids, and no fifth call while they run
    let since = Instant::now();
    while eye.agent_pids().len() < 8 {
        assert!(
            eye.child.try_wait().unwrap().is_none(),
            "eye ended before it had four calls running"
        );
        assert!(
            since.elapsed() < Duration::from_secs(60),
            "no four calls running"
        );
        std::thread::sleep(Duration::from_millis(50));
    }
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(eye.agent_pids().len(), 8, "a fifth call started");
    // SAFETY: a signal to the child this test started.
    unsafe { libc::kill(eye.child.id() as libc::pid_t, libc::SIGINT) };
    let since = Instant::now();
    let status = loop {
        if let Some(status) = eye.child.try_wait().unwrap() {
            break status;
        }
        assert!(
            since.elapsed() < Duration::from_secs(60),
            "eye did not end on Ctrl-C"
        );
        std::thread::sleep(Duration::from_millis(50));
    };
    assert_eq!(status.signal(), Some(libc::SIGINT));
    for pid in eye.agent_pids() {
        assert!(
            !still_there(pid),
            "process {pid} of a call's group is still there"
        );
    }
}
