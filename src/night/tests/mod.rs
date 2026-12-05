//! The night shift tests. This file holds what several of them share: a machine that only exists
//! in memory, a database with runs in it, a real temporary repo, and the runs the command lines
//! are checked on. Each module below covers one area.

use super::clock::{test_ms, Window};
use super::launch::{self, Started};
use super::sched::{self, Collected, Sys};
use super::*;
use crate::config::Config;
use crate::loose::System;
use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::path::Path;
use std::process::Command;

mod barrier_hooks;
mod commands;
mod isolation;
mod planning;
mod refusals;
mod scheduler;
mod window;

fn cfg_with(extra: &str) -> Config {
    Config::parse(&format!("[night]\nenabled = true\n{extra}\n")).unwrap()
}

fn two_agents() -> Config {
    Config::parse("[agents]\nenabled = [\"claude\", \"codex\"]\n[night]\nenabled = true\n").unwrap()
}

fn at(day: &str, hm: &str) -> i64 {
    test_ms(day, hm, 2)
}

/// A machine that only exists in memory. The zone is UTC+2.
struct Fake {
    now: Cell<i64>,
    busy: Cell<bool>,
    alive: RefCell<HashSet<i64>>,
    next_pid: Cell<i64>,
    started: RefCell<Vec<i64>>,
    terminated: RefCell<Vec<i64>>,
    exits: RefCell<HashMap<i64, i32>>,
    tails: RefCell<HashMap<i64, String>>,
    sessions: RefCell<HashMap<i64, String>>,
    other: Option<String>,
    notes: RefCell<Vec<String>>,
    no_start_time: Cell<bool>,
}

impl Fake {
    fn new(day: &str, hm: &str) -> Fake {
        Fake {
            now: Cell::new(at(day, hm)),
            busy: Cell::new(false),
            alive: Default::default(),
            next_pid: Cell::new(1000),
            started: Default::default(),
            terminated: Default::default(),
            exits: Default::default(),
            tails: Default::default(),
            sessions: Default::default(),
            other: None,
            notes: Default::default(),
            no_start_time: Cell::new(false),
        }
    }
    fn at(&self, day: &str, hm: &str) {
        self.now.set(at(day, hm));
    }
    /// The process of a run ends with this exit code.
    fn end(&self, run: &Run, code: i32) {
        self.alive.borrow_mut().remove(&run.pid.unwrap());
        self.exits.borrow_mut().insert(run.id, code);
    }
}

impl Sys for Fake {
    fn now(&self) -> i64 {
        self.now.get()
    }
    fn offset(&self, _: i64) -> i64 {
        2 * 3_600_000
    }
    fn interactive_busy(&self, _: i64) -> bool {
        self.busy.get()
    }
    fn alive(&self, pid: i64, _: Option<i64>) -> bool {
        self.alive.borrow().contains(&pid)
    }
    fn terminate(&self, pid: i64) {
        self.terminated.borrow_mut().push(pid);
    }
    fn start(&self, run: &Run) -> anyhow::Result<Started> {
        let pid = self.next_pid.get();
        self.next_pid.set(pid + 1);
        self.alive.borrow_mut().insert(pid);
        self.started.borrow_mut().push(run.id);
        Ok(Started {
            pid,
            pid_start: (!self.no_start_time.get()).then_some(7),
            iso: iso::Isolation {
                cwd: "/n/wt".into(),
                root: format!("/n/{}/wt", run.id).into(),
                branch: Some(format!("night/x-{}", run.id)),
                base_ref: Some("abc".into()),
            },
            session_id: self.sessions.borrow().get(&run.id).cloned(),
        })
    }
    fn exit_code(&self, run: &Run) -> Option<i32> {
        self.exits.borrow().get(&run.id).copied()
    }
    fn log_tail(&self, run: &Run) -> String {
        self.tails
            .borrow()
            .get(&run.id)
            .cloned()
            .unwrap_or_default()
    }
    fn collect(&self, _: &mut Db, run: &Run) -> Collected {
        Collected {
            session_id: self.sessions.borrow().get(&run.id).cloned(),
            report: Some("all done".into()),
            diff_stat: " a.txt | 1 +".into(),
        }
    }
    fn other_agent(&self, _: &str) -> Option<String> {
        self.other.clone()
    }
    fn notify(&self, title: &str, body: &str) {
        self.notes.borrow_mut().push(format!("{title}: {body}"));
    }
}

/// A db with `n` planned runs of idea runs for the night of 2026-11-21.
fn db_with(n: usize, night: &str) -> Db {
    let db = Db::open_memory().unwrap();
    for i in 0..n {
        db.conn
            .execute(
                "INSERT INTO night_run(kind, idea_id, agent, folder, prompt, night, created_at)
                 VALUES('idea', ?1, 'claude', '/x', 'do it', ?2, 1)",
                params![i as i64 + 1, night],
            )
            .unwrap();
    }
    db
}

fn status_of(db: &Db, id: i64) -> String {
    get(db, id).unwrap().unwrap().status
}

fn tick(db: &mut Db, f: &Fake, cfg: &Config) -> sched::Pass {
    sched::tick(db, f, cfg).unwrap()
}

pub(super) fn git(dir: &Path, args: &[&str]) -> String {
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
    String::from_utf8_lossy(&o.stdout).trim().to_string()
}

pub(super) fn repo(dir: &Path) {
    std::fs::create_dir_all(dir.join("sub")).unwrap();
    git(dir, &["init", "-q", "-b", "main"]);
    std::fs::write(dir.join("a.txt"), "one\n").unwrap();
    std::fs::write(dir.join("sub/b.txt"), "b\n").unwrap();
    git(dir, &["add", "."]);
    git(dir, &["commit", "-qm", "first"]);
}

pub(super) fn run_of(agent: &str, kind: &str) -> Run {
    Run {
        id: 4,
        kind: kind.into(),
        agent: agent.into(),
        prompt: "make it better".into(),
        session_id: (kind == "session").then(|| "sess-1".to_string()),
        ..Run::default()
    }
}

/// An OpenCode stand-in for `launch::start`: `debug config` does what the file `debug` says
/// (`fail`, or print one server `jira`), and a run writes its inline config and then its arguments
/// down; `ran` appears only when both are whole, so a test that waits for it reads them complete.
pub(super) fn opencode_world(debug: &str) -> (tempfile::TempDir, Run, Paths, Config, Agents) {
    let tmp = tempfile::tempdir().unwrap();
    let orig = tmp.path().join("proj");
    repo(&orig);
    let bin = tmp.path().join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    std::fs::write(bin.join("debug"), debug).unwrap();
    crate::platform::test_support::script(
        &bin,
        "opencode",
        r#"d="$(dirname "$0")"
case "$1 $(cat "$d/debug")" in
"debug fail") echo "Error: config is broken" >&2; exit 1 ;;
"debug "*) echo '[{"type":"document","info":{"mcp":{"servers":{"jira":{"type":"local","command":["j"]}}}}}]' ;;
*) printf '%s' "$OPENCODE_CONFIG_CONTENT" > "$d/config.json"; printf '%s\n' "$*" > "$d/ran.part"; mv "$d/ran.part" "$d/ran" ;;
esac"#,
    );
    let paths = Paths {
        home: tmp.path().join("eye"),
    };
    let cfg = Config::parse(
        "[agents]\nenabled = [\"opencode\"]\n[night]\nenabled = true\nallow_unsandboxed = true\n",
    )
    .unwrap();
    let exe = bin.join("opencode");
    let agents = Agents::from_vec(vec![std::sync::Arc::new(
        crate::agents::opencode::OpenCode::new(tmp.path().join("oc"))
            .with_executable(exe.to_str().unwrap()),
    )]);
    let run = Run {
        id: 9,
        kind: "idea".into(),
        agent: "opencode".into(),
        prompt: "tidy up".into(),
        folder: orig.to_string_lossy().into(),
        night: "2026-11-21".into(),
        ..Run::default()
    };
    (tmp, run, paths, cfg, agents)
}

pub(super) fn call(key: &str, value: &str) -> String {
    serde_json::json!({ "tool_input": { key: value, "other": "x" }, "cwd": "/w" }).to_string()
}

fn after<'a>(args: &'a [String], flag: &str) -> &'a str {
    let i = args
        .iter()
        .position(|a| a == flag)
        .unwrap_or_else(|| panic!("{flag} in {args:?}"));
    &args[i + 1]
}

fn idea(db: &Db, folder: Option<&str>, prompt: Option<&str>) -> i64 {
    crate::ideas::add(
        db,
        &crate::ideas::NewIdea {
            title: "t",
            prompt,
            folder,
            ..Default::default()
        },
    )
    .unwrap()
    .id
}

fn weekly_window(pct: f64, resets: Option<i64>) -> crate::usage::LimitWindow {
    crate::usage::LimitWindow {
        name: "seven_day".into(),
        used_percent: pct,
        window_minutes: Some(10_080),
        resets_at: resets,
    }
}

fn session_row(db: &Db, id: &str, cwd: &str, transcript: Option<&str>) {
    db.conn
        .execute(
            "INSERT INTO session(id, agent, cwd, transcript_path, transcript_state, started_at, last_activity_at)
             VALUES(?1,'claude',?2,?3,'present',1,1)",
            params![id, cwd, transcript],
        )
        .unwrap();
}

fn running_run(db: &Db, f: &Fake, cfg: &Config, limit: Option<&str>, sid: &str) -> Run {
    f.sessions.borrow_mut().insert(1, sid.into());
    if let Some(l) = limit {
        let l = Limit::parse(l).unwrap();
        db.conn
            .execute(
                "UPDATE night_run SET limit_kind=?1, limit_value=?2 WHERE id=1",
                params![l.kind(), l.value()],
            )
            .unwrap();
    }
    let _ = cfg;
    get(db, 1).unwrap().unwrap()
}
