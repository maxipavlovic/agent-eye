//! What a session carried, from the files to the database: the backfill sets it (from the
//! transcript, its sub-agents, or the archive copy) and the normal read of a session that grows
//! adds to it, in whichever order they come and wherever a read stopped. The skills a sub-agent
//! ran count for the session; what a sub-agent listed does not.

#[allow(dead_code)]
#[path = "support/world.rs"]
mod world;

use agent_eye::config::Config;
use agent_eye::scan::scan;
use agent_eye::tools::{backfill, report};
use std::io::Write;
use std::path::{Path, PathBuf};
use world::World;

const SID: &str = "cccccccc-0000-4000-8000-000000000011";
const MAIN: &str = include_str!("fixtures/claude-context.jsonl");
const SUB: &str = include_str!("fixtures/claude-context-sub.jsonl");

/// What the session held at the end of the scan and backfill: `(kind, name, items, chars)`.
type Rows = Vec<(String, String, i64, i64)>;

fn env(main: &str, sub: &str) -> World {
    let tmp = tempfile::tempdir().unwrap();
    let claude = tmp.path().join("claude");
    let proj = claude.join("projects/-tmp-demo");
    std::fs::create_dir_all(proj.join(SID).join("subagents")).unwrap();
    std::fs::write(proj.join(format!("{SID}.jsonl")), main).unwrap();
    std::fs::write(proj.join(SID).join("subagents/agent-1.jsonl"), sub).unwrap();
    World::around(tmp, claude.clone(), |paths| {
        let mut cfg = Config::load_or_create(&paths.config_path()).unwrap();
        // the test's sessions live in temp folders, which eye leaves out by default
        cfg.exclude.temp = false;
        cfg.override_agent_dir("claude", claude);
        cfg
    })
}

fn head(text: &str, n: usize) -> String {
    text.lines().take(n).map(|l| format!("{l}\n")).collect()
}

fn tail(text: &str, n: usize) -> String {
    text.lines().skip(n).map(|l| format!("{l}\n")).collect()
}

fn append(path: &Path, text: &str) {
    let mut f = std::fs::OpenOptions::new().append(true).open(path).unwrap();
    f.write_all(text.as_bytes()).unwrap();
}

impl World {
    fn transcript(&self) -> PathBuf {
        self.dir
            .join("projects/-tmp-demo")
            .join(format!("{SID}.jsonl"))
    }

    fn sub(&self) -> PathBuf {
        self.dir
            .join("projects/-tmp-demo")
            .join(SID)
            .join("subagents/agent-1.jsonl")
    }

    fn backfill(&mut self) -> backfill::Pass {
        backfill::run_all(&mut self.db, &self.paths, &self.cfg).unwrap()
    }

    fn seen(&self) -> Rows {
        self.db
            .conn
            .prepare(
                "SELECT kind, name, items, chars FROM context_seen WHERE session_id=?1 ORDER BY kind, name",
            )
            .unwrap()
            .query_map([SID], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap()
    }

    /// The database as it was before the session was counted.
    fn forget_counts(&self) {
        for t in ["tool_day", "program_day", "tool_state", "context_seen"] {
            self.db
                .conn
                .execute(&format!("DELETE FROM {t}"), [])
                .unwrap();
        }
    }
}

fn whole_read() -> Rows {
    let mut e = env(MAIN, SUB);
    e.scan();
    e.backfill();
    e.seen()
}

fn row<'a>(rows: &'a Rows, kind: &str, name: &str) -> &'a (String, String, i64, i64) {
    rows.iter()
        .find(|r| r.0 == kind && r.1 == name)
        .unwrap_or_else(|| panic!("no {kind} {name} in {rows:?}"))
}

#[test]
fn a_session_read_for_the_first_time_has_its_context_set_by_the_backfill() {
    let mut e = env(MAIN, SUB);
    e.scan();
    // a first read leaves the session to the backfill
    assert_eq!(e.seen(), vec![]);
    let pass = e.backfill();
    assert_eq!((pass.counted, pass.unreadable, pass.left), (1, 0, 0));
    let rows = e.seen();
    // the servers, skills and instruction files the session listed
    assert_eq!(row(&rows, "server", "claude_ai_Slack").2, 2);
    assert_eq!(row(&rows, "server", "late").2, 2);
    assert_eq!(row(&rows, "server_notes", "plugin_demo_tracker").2, 1);
    assert_eq!(row(&rows, "skill", "extra").2, 1);
    assert_eq!(row(&rows, "instructions", "CLAUDE.md (project)").3, 300);
    // the skill its own calls ran twice, and the sub-agent's file ran twice more
    assert_eq!(row(&rows, "skill_used", "alpha").2, 2);
    assert_eq!(row(&rows, "skill_used", "code").2, 2);
    // what the sub-agent listed is not the session's
    assert!(rows.iter().all(|r| r.1 != "sidechain"));
    assert_eq!(rows.iter().filter(|r| r.1 == "alpha").count(), 2);
    // done once: another pass and a scan that finds nothing change nothing
    assert_eq!(e.backfill().counted, 0);
    e.scan();
    scan(&mut e.db, &e.cfg, false).unwrap();
    assert_eq!(e.seen(), rows);
}

#[test]
fn a_counted_session_that_grows_gets_only_what_is_new_from_the_normal_read() {
    let whole = whole_read();
    let mut e = env(&head(MAIN, 9), &head(SUB, 3));
    e.scan();
    e.backfill();
    assert_ne!(e.seen(), whole);
    // the late server and the rest of the listings arrive after the session was counted
    append(&e.transcript(), &tail(MAIN, 9));
    append(&e.sub(), &tail(SUB, 3));
    e.scan();
    assert_eq!(e.seen(), whole);
    e.scan();
    assert_eq!(e.seen(), whole);
}

/// A session that was read up to `main_at` lines of its transcript and `sub_at` of its sub-agent's,
/// without its counts, that then grew by the rest.
fn grown_without_counts(main_at: usize, sub_at: usize) -> World {
    let mut e = env(&head(MAIN, main_at), &head(SUB, sub_at));
    e.scan();
    e.forget_counts();
    append(&e.transcript(), &tail(MAIN, main_at));
    append(&e.sub(), &tail(SUB, sub_at));
    e
}

/// Every order of the scan, the backfill and a file that grows: each gives the whole read.
fn assert_every_order_gives(whole: &Rows, main_at: usize, sub_at: usize) {
    let at = format!("main split after line {main_at}, sub-agent after {sub_at}");
    let mut e = grown_without_counts(main_at, sub_at);
    e.scan();
    e.backfill();
    e.scan();
    assert_eq!(&e.seen(), whole, "scan first, {at}");

    let mut e = grown_without_counts(main_at, sub_at);
    e.backfill();
    e.scan();
    e.backfill();
    e.scan();
    assert_eq!(&e.seen(), whole, "backfill first, {at}");

    let mut e = env(&head(MAIN, main_at), &head(SUB, sub_at));
    e.scan();
    e.backfill();
    append(&e.transcript(), &tail(MAIN, main_at));
    append(&e.sub(), &tail(SUB, sub_at));
    e.scan();
    e.backfill();
    e.scan();
    assert_eq!(&e.seen(), whole, "counted early, {at}");
}

#[test]
fn a_session_that_grew_before_the_backfill_got_to_it_is_counted_once_whichever_comes_first() {
    let whole = whole_read();
    for at in 1..MAIN.lines().count() {
        assert_every_order_gives(&whole, at, SUB.lines().count());
    }
    for at in 1..SUB.lines().count() {
        assert_every_order_gives(&whole, MAIN.lines().count(), at);
    }
}

#[test]
fn a_session_in_a_folder_excluded_after_it_was_indexed_keeps_no_context() {
    let mut e = env(MAIN, SUB);
    e.scan();
    e.cfg.exclude.paths = vec!["/tmp/demo".into()];
    assert_eq!(e.backfill().counted, 1);
    assert_eq!(e.seen(), vec![]);
}

#[test]
fn a_folder_excluded_after_a_session_was_counted_adds_no_more_context() {
    let mut e = env(&head(MAIN, 9), &head(SUB, 3));
    e.scan();
    e.backfill();
    let before = e.seen();
    e.cfg.exclude.paths = vec!["/tmp/demo".into()];
    append(&e.transcript(), &tail(MAIN, 9));
    append(&e.sub(), &tail(SUB, 3));
    e.scan();
    assert_eq!(e.seen(), before);
}

#[test]
fn a_full_scan_and_a_rewritten_transcript_leave_the_session_to_the_backfill_again() {
    let whole = whole_read();
    let mut e = env(MAIN, SUB);
    e.scan();
    e.backfill();
    scan(&mut e.db, &e.cfg, true).unwrap();
    assert_eq!(e.seen(), vec![], "a full scan starts over");
    e.backfill();
    assert_eq!(e.seen(), whole);

    // shorter than before: the adapter reads it again from the start
    std::fs::write(e.transcript(), head(MAIN, 4)).unwrap();
    e.scan();
    assert_eq!(e.seen(), vec![]);
    e.backfill();
    let rows = e.seen();
    assert_eq!(row(&rows, "server", "claude_ai_Slack").2, 2);
    assert!(rows.iter().all(|r| r.1 != "late"));
}

#[test]
fn a_session_whose_transcript_is_gone_is_read_from_its_archive_copy_without_its_sub_agents() {
    let mut e = env(MAIN, SUB);
    e.scan();
    let agents = e.agents();
    agent_eye::archive::archive_all(&e.db, &e.paths, &agents, &e.cfg).unwrap();
    e.forget_counts();
    std::fs::remove_file(e.transcript()).unwrap();
    std::fs::remove_dir_all(e.dir.join("projects/-tmp-demo").join(SID)).unwrap();
    e.scan();
    assert_eq!(e.backfill().counted, 1);
    let rows = e.seen();
    assert_eq!(row(&rows, "server", "late").2, 2);
    // the skill ran twice in the session's own file; the sub-agent's two runs are not there
    assert_eq!(row(&rows, "skill_used", "alpha").2, 2);
    assert!(rows.iter().all(|r| !(r.0 == "skill_used" && r.1 == "code")));
}

#[test]
fn the_report_counts_the_session_in_its_window_and_a_server_nobody_called_is_unused() {
    let mut e = env(MAIN, SUB);
    e.scan();
    e.backfill();
    let now = 1_793_664_000_000; // 2026-11-03
    let r = report::build(&e.db, &e.cfg, 30, now, &|_| 0).unwrap();
    let slack = r
        .carried
        .iter()
        .find(|c| c.kind == "mcp" && c.name == "Slack")
        .expect("Slack");
    assert_eq!((slack.sessions, slack.used), (1, Some(0)));
    assert_eq!(
        (slack.used_text.as_str(), slack.note.as_str()),
        ("used in 0 of 1", "")
    );
    let alpha = r
        .carried
        .iter()
        .find(|c| c.kind == "skill" && c.name == "alpha")
        .expect("alpha");
    assert_eq!((alpha.sessions, alpha.used), (1, Some(1)));
    // the sub-agent's two runs make `code` used in the session that listed it
    let code = r
        .carried
        .iter()
        .find(|c| c.kind == "skill" && c.name == "code")
        .expect("code");
    assert_eq!(code.used, Some(1));
    assert!(r.json()["carried"].as_array().unwrap().len() >= 5);
}
