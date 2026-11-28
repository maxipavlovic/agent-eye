//! The commands people type, end to end through the real binary on temporary homes: `eye usage`,
//! `eye loose` (stop and remove on things this test made), `eye night`, `eye find`/`ls`/`show`/
//! `pick`, `eye idea` and the export/import round trip through `-`. Every home is a temporary
//! folder (`HOME` included), PATH holds a fake `claude` that only fails, and no real agent runs.

use agent_eye::db::Db;
use agent_eye::loose::{Probe, System};
use agent_eye::paths::Paths;
use agent_eye::usage::{day_of, limits, LimitWindow, PlanLimits};
use agent_eye::util::now_ms;
use rusqlite::params;
use serde_json::Value;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

const DAY: i64 = 86_400_000;
const MIN: i64 = 60_000;

fn have(cmd: &str) -> bool {
    Command::new(cmd)
        .arg("--version")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

fn git(dir: &Path, args: &[&str]) -> String {
    let o = Command::new("git")
        .args(["-c", "user.email=t@example.com", "-c", "user.name=t"])
        .args(args)
        .current_dir(dir)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .output()
        .unwrap();
    assert!(
        o.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&o.stderr)
    );
    String::from_utf8_lossy(&o.stdout).into_owned()
}

fn sid(n: u8) -> String {
    format!("c1e{n:05}-0000-4000-8000-000000000000")
}

struct World {
    /// The canonical path: git lists worktrees by it.
    root: PathBuf,
    _tmp: tempfile::TempDir,
}

impl World {
    fn new() -> World {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().canonicalize().unwrap();
        for d in ["home", "claude/projects", "bin", "work"] {
            std::fs::create_dir_all(root.join(d)).unwrap();
        }
        let fake = root.join("bin/claude");
        std::fs::write(&fake, "#!/bin/sh\necho not run >&2\nexit 1\n").unwrap();
        std::fs::set_permissions(&fake, std::os::unix::fs::PermissionsExt::from_mode(0o755))
            .unwrap();
        let w = World { root, _tmp: tmp };
        w.paths().ensure_home().unwrap();
        // no summaries (they would call the agent), and the night shift stays off
        std::fs::write(
            w.paths().config_path(),
            "[summary]\nenabled = false\n\n[night]\nenabled = false\n",
        )
        .unwrap();
        w
    }

    fn paths(&self) -> Paths {
        Paths {
            home: self.root.join("eye"),
        }
    }

    fn db(&self) -> Db {
        Db::open(&self.paths().db_path()).unwrap()
    }

    fn cmd(&self) -> Command {
        let mut c = Command::new(env!("CARGO_BIN_EXE_agent-eye"));
        c.env_clear()
            .env("HOME", self.root.join("home"))
            .env("EYE_HOME", self.paths().home)
            .env("EYE_CLAUDE_DIR", self.root.join("claude"))
            .env(
                "PATH",
                format!("{}:/usr/bin:/bin", self.root.join("bin").display()),
            )
            .env("TZ", "UTC")
            .env("NO_COLOR", "1");
        // keeps the binary's own coverage when the suite runs under `cargo llvm-cov`
        if let Some(v) = std::env::var_os("LLVM_PROFILE_FILE") {
            c.env("LLVM_PROFILE_FILE", v);
        }
        c
    }

    /// Run with `stdin` piped (nothing is not a terminal either).
    fn run(&self, args: &[&str], stdin: &[u8]) -> Output {
        let mut child = self
            .cmd()
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        child.stdin.take().unwrap().write_all(stdin).unwrap();
        child.wait_with_output().unwrap()
    }

    fn ok(&self, args: &[&str]) -> String {
        let o = self.run(args, b"");
        assert!(
            o.status.success(),
            "{args:?} failed: {}",
            String::from_utf8_lossy(&o.stderr)
        );
        String::from_utf8_lossy(&o.stdout).into_owned()
    }

    /// A failing command: what it said on stderr.
    fn err(&self, args: &[&str]) -> String {
        let o = self.run(args, b"");
        assert!(
            !o.status.success(),
            "{args:?} should fail, said {}",
            String::from_utf8_lossy(&o.stdout)
        );
        String::from_utf8_lossy(&o.stderr).into_owned()
    }

    fn json(&self, args: &[&str]) -> Value {
        serde_json::from_str(&self.ok(args)).unwrap_or_else(|e| panic!("{args:?}: {e}"))
    }

    /// A folder under `work/`.
    fn dir(&self, name: &str) -> PathBuf {
        let d = self.root.join("work").join(name);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// A session `ago_min` minutes old in `cwd`, searchable by its title and prompt.
    fn session(&self, n: u8, title: &str, cwd: &Path, ai: Option<&str>, ago_min: i64) -> String {
        let db = self.db();
        let id = sid(n);
        let last = now_ms() - ago_min * MIN;
        db.conn
            .execute(
                "INSERT INTO session(id, agent, cwd, repo_root, title, title_source, first_prompt, started_at, last_activity_at,
                   kind, transcript_state, prompt_count, reply_count, last_assistant_text, ai_status, state_line, next_step, summary_at)
                 VALUES(?1,'claude',?2,?2,?3,'ai',?4,?5,?6,'interactive','gone',5,5,'ok',?7,'state of it','You: look at it',?6)",
                params![id, cwd.display().to_string(), title, format!("please {title}"), last - 30 * MIN, last, ai],
            )
            .unwrap();
        agent_eye::db::fts_write(
            &db.conn,
            &id,
            &format!("please {title}"),
            "ok",
            true,
            8_000,
            8_000,
        )
        .unwrap();
        id
    }

    /// One day of use of a session.
    fn usage(&self, sid: &str, days_ago: i64, model: &str, t: [i64; 4]) {
        // the eye under test runs with TZ=UTC, so its days are UTC days
        let day = day_of(now_ms() - days_ago * DAY, &|_| 0);
        let db = self.db();
        db.conn
            .execute(
                "INSERT INTO usage_day(session_id, day, model, tok_in, tok_out, tok_cw, tok_cr) VALUES(?1,?2,?3,?4,?5,?6,?7)",
                params![sid, day, model, t[0], t[1], t[2], t[3]],
            )
            .unwrap();
        db.conn
            .execute(
                "INSERT OR IGNORE INTO usage_state(session_id, unreadable) VALUES(?1,0)",
                [sid],
            )
            .unwrap();
    }

    fn loose_row(&self, session: &str, key: &str, kind: &str, line: &str, detail: &str) {
        self.db()
            .conn
            .execute(
                "INSERT OR REPLACE INTO loose(session_id, key, kind, line, detail, since_ms, found_at) VALUES(?1,?2,?3,?4,?5,?6,?6)",
                params![session, key, kind, line, detail, now_ms()],
            )
            .unwrap();
    }
}

mod board;
mod export;
mod find;
mod idea;
mod loose;
mod night;
mod usage;
