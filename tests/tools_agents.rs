//! Tool calls of Codex, agy and OpenCode from their files to the database: the normal read of a
//! session that grows, the backfill of a session an older eye already read (from the transcript or
//! eye's archive copy), the sub-agents' transcripts, and the rule that keeps a call from being
//! counted twice, whichever of the two comes first and wherever the first read stopped. The Claude
//! side is in `tools.rs`.

#[allow(dead_code)]
#[path = "support/world.rs"]
mod world;

use agent_eye::agents::agy::Agy;
use agent_eye::agents::codex::Codex;
use agent_eye::agents::{Agent, Source};
use agent_eye::model::Stamp;
use agent_eye::scan::scan;
use agent_eye::tools::{backfill, ToolOutcome};
use agent_eye::util::now_ms;
use serde_json::Value;
use std::io::Write;
use std::path::{Path, PathBuf};
use world::World;

const CODEX_LEGACY: &str = include_str!("fixtures/codex-tools-legacy.jsonl");
const CODEX_PAGINATED: &str = include_str!("fixtures/codex-tools-paginated.jsonl");
const AGY: &str = include_str!("fixtures/agy-tools.jsonl");
const OPENCODE: &str = include_str!("fixtures/opencode-tools.json");

const CODEX_LEGACY_ID: &str = "019a7100-0000-7000-8000-0000000070a2";
const CODEX_PAGINATED_ID: &str = "019a7100-0000-7000-8000-0000000070a1";
const AGY_ID: &str = "a8888888-8888-4888-8888-888888888888";
const OPENCODE_ID: &str = "ses_tools1";

/// One tool of a session: its name and `[calls, errors, blocked, declined, interrupted, unknown]`.
type Row = (String, [i64; 6]);

fn rows(list: &[(&str, [i64; 6])]) -> Vec<Row> {
    list.iter().map(|(t, n)| (t.to_string(), *n)).collect()
}

/// What each fixture comes to once every call has its result. The legacy rollout and the log end
/// with a call that has none yet.
fn codex_legacy_rows() -> Vec<Row> {
    rows(&[
        ("apply_patch", [1, 0, 0, 0, 0, 0]),
        ("exec", [2, 1, 0, 0, 0, 0]),
        ("exec_command", [3, 1, 0, 1, 0, 0]),
        ("frobnicate", [1, 0, 0, 0, 0, 1]),
        ("local_shell", [1, 0, 0, 0, 1, 0]),
        ("mcp__docs__search", [1, 0, 0, 0, 0, 0]),
        ("shell", [2, 0, 0, 0, 0, 0]),
        ("web_search", [1, 0, 0, 0, 0, 0]),
    ])
}

fn codex_paginated_rows() -> Vec<Row> {
    rows(&[
        ("apply_patch", [2, 0, 0, 1, 0, 0]),
        ("exec_command", [5, 2, 0, 1, 0, 0]),
        ("mcp__docs__fetch", [1, 1, 0, 0, 0, 0]),
        ("mcp__docs__search", [1, 0, 0, 0, 0, 0]),
        ("web_search", [1, 0, 0, 0, 0, 0]),
    ])
}

fn agy_rows() -> Vec<Row> {
    rows(&[
        ("manage_task", [1, 1, 0, 0, 0, 0]),
        ("read_file", [1, 1, 0, 0, 0, 0]),
        ("run_command", [4, 0, 1, 1, 0, 0]),
        ("search_web", [5, 2, 0, 0, 0, 0]),
        ("update_steps", [1, 0, 0, 0, 0, 0]),
    ])
}

fn opencode_rows() -> Vec<Row> {
    rows(&[
        ("bash", [3, 2, 0, 0, 0, 0]),
        ("docs_search", [1, 0, 0, 0, 0, 0]),
        ("edit", [1, 0, 0, 1, 0, 0]),
        ("grep", [1, 1, 0, 0, 0, 0]),
        ("read", [1, 0, 0, 0, 0, 0]),
        ("write", [1, 0, 1, 0, 0, 0]),
    ])
}

/// A world whose sessions may live in temp folders, which eye leaves out by default.
fn world(agent: &str) -> World {
    let mut w = World::new(agent);
    w.cfg.exclude.temp = false;
    w
}

impl World {
    /// The database as it was before schema 19: sessions read, no tool calls.
    fn forget_tools(&self) {
        for t in ["tool_day", "program_day", "tool_state"] {
            self.db
                .conn
                .execute(&format!("DELETE FROM {t}"), [])
                .unwrap();
        }
    }

    fn backfill(&mut self) -> backfill::Pass {
        backfill::run_all(&mut self.db, &self.paths, &self.cfg).unwrap()
    }

    /// Every call stored, by tool, whatever the day, session and sub-agent.
    fn rows(&self) -> Vec<Row> {
        self.db
            .conn
            .prepare(
                "SELECT tool, sum(calls), sum(errors), sum(blocked), sum(declined), sum(interrupted),
                        sum(unknown) FROM tool_day GROUP BY tool ORDER BY tool",
            )
            .unwrap()
            .query_map([], |r| {
                let mut n = [0; 6];
                for (i, v) in n.iter_mut().enumerate() {
                    *v = r.get(i + 1)?;
                }
                Ok((r.get(0)?, n))
            })
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap()
    }

    fn programs(&self) -> Vec<(String, i64, i64)> {
        self.db
            .conn
            .prepare("SELECT program, sum(lines), sum(starts) FROM program_day GROUP BY program ORDER BY program")
            .unwrap()
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap()
    }

    fn state_rows(&self) -> i64 {
        self.db
            .conn
            .query_row("SELECT count(*) FROM tool_state", [], |r| r.get(0))
            .unwrap()
    }
}

fn append(path: &Path, text: &str) {
    let mut f = std::fs::OpenOptions::new().append(true).open(path).unwrap();
    f.write_all(text.as_bytes()).unwrap();
}

fn write(path: &Path, text: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

fn halves(text: &str, at: usize) -> (String, String) {
    let lines: Vec<&str> = text.lines().collect();
    let (a, b) = lines.split_at(at);
    (a.join("\n") + "\n", b.join("\n") + "\n")
}

fn codex_rollout(e: &World, id: &str) -> PathBuf {
    e.dir.join(format!(
        "sessions/2026/11/17/rollout-2026-11-17T09-00-00-{id}.jsonl"
    ))
}

/// The log of the agy conversation, and the files that make agy list it (a database, a folder in
/// `history.jsonl`).
fn agy_log(e: &World) -> PathBuf {
    write(&e.dir.join(format!("conversations/{AGY_ID}.db")), "");
    write(
        &e.dir.join("history.jsonl"),
        &format!("{{\"display\":\"x\",\"timestamp\":1,\"workspace\":\"/tmp/demo\",\"conversationId\":\"{AGY_ID}\"}}\n"),
    );
    e.dir.join(format!(
        "brain/{AGY_ID}/.system_generated/logs/transcript_full.jsonl"
    ))
}

/// The OpenCode session of the fixture as files of its older layout; only the first `upto`
/// messages are written.
fn opencode_files(e: &World, upto: usize) {
    let f: Value = serde_json::from_str(OPENCODE).unwrap();
    let root = e.dir.join("storage");
    let session = serde_json::json!({"id": OPENCODE_ID, "directory": "/tmp/demo", "title": "Tools",
        "time": {"created": 1_793_696_400_000_i64, "updated": 1_793_696_460_000_i64 + upto as i64}});
    write(
        &root.join(format!("session/prj1/{OPENCODE_ID}.json")),
        &session.to_string(),
    );
    let mut n = 0;
    for m in &f["v1"]["messages"].as_array().unwrap()[..upto] {
        let id = m[0].as_str().unwrap();
        let mut data = m[2].clone();
        data["id"] = id.into();
        write(
            &root.join(format!("message/{OPENCODE_ID}/{id}.json")),
            &data.to_string(),
        );
        for p in f["v1"]["parts"][id].as_array().into_iter().flatten() {
            n += 1;
            let mut part = p.clone();
            part["id"] = format!("prt_{n:03}").into();
            write(
                &root.join(format!("part/{id}/prt_{n:03}.json")),
                &part.to_string(),
            );
        }
    }
}

/// A session of one agent: what its files hold at first (all but the last lines or messages), how it
/// grows, and what the database ends up with.
#[derive(Clone, Copy, Debug)]
enum Case {
    CodexLegacy,
    CodexPaginated,
    Agy,
    OpenCode,
}

const CASES: [Case; 4] = [
    Case::CodexLegacy,
    Case::CodexPaginated,
    Case::Agy,
    Case::OpenCode,
];

impl Case {
    fn agent(self) -> &'static str {
        match self {
            Case::CodexLegacy | Case::CodexPaginated => "codex",
            Case::Agy => "agy",
            Case::OpenCode => "opencode",
        }
    }

    fn rows(self) -> Vec<Row> {
        match self {
            Case::CodexLegacy => codex_legacy_rows(),
            Case::CodexPaginated => codex_paginated_rows(),
            Case::Agy => agy_rows(),
            Case::OpenCode => opencode_rows(),
        }
    }

    fn text(self) -> &'static str {
        match self {
            Case::CodexLegacy => CODEX_LEGACY,
            Case::CodexPaginated => CODEX_PAGINATED,
            Case::Agy => AGY,
            Case::OpenCode => OPENCODE,
        }
    }

    /// How many lines (messages) the session has.
    fn len(self) -> usize {
        match self {
            Case::OpenCode => 3,
            _ => self.text().lines().count(),
        }
    }

    /// The file the session grows in, which a read of the first `at` lines made (and for OpenCode,
    /// of `at` messages).
    fn file(self, e: &World) -> PathBuf {
        match self {
            Case::CodexLegacy => codex_rollout(e, CODEX_LEGACY_ID),
            Case::CodexPaginated => codex_rollout(e, CODEX_PAGINATED_ID),
            Case::Agy => agy_log(e),
            Case::OpenCode => e.dir.join("storage"),
        }
    }

    fn write_head(self, e: &World, at: usize) {
        match self {
            Case::OpenCode => opencode_files(e, at),
            _ => write(&self.file(e), &halves(self.text(), at).0),
        }
    }

    fn grow(self, e: &World, at: usize) {
        match self {
            Case::OpenCode => opencode_files(e, self.len()),
            _ => append(&self.file(e), &halves(self.text(), at).1),
        }
    }

    fn remove(self, e: &World) {
        match self {
            // the conversation is the folder that holds the log
            Case::Agy => std::fs::remove_dir_all(e.dir.join(format!("brain/{AGY_ID}"))).unwrap(),
            Case::OpenCode => std::fs::remove_dir_all(self.file(e)).unwrap(),
            _ => std::fs::remove_file(self.file(e)).unwrap(),
        }
    }

    /// A session whose first read stopped after `at` lines, and which then grew by the rest, read
    /// again.
    fn grown(self, at: usize) -> World {
        let mut e = world(self.agent());
        self.write_head(&e, at);
        e.scan();
        self.grow(&e, at);
        e.scan();
        e
    }

    /// Where to stop the first read: in the middle (OpenCode: after the first assistant message).
    fn middle(self) -> usize {
        match self {
            Case::OpenCode => 2,
            _ => self.len() / 2,
        }
    }
}

#[test]
fn a_session_that_grew_is_counted_by_the_backfill_with_every_call_of_the_whole_file() {
    for case in CASES {
        let mut e = case.grown(case.middle());
        // the reads that came before left the session to the backfill
        assert!(e.rows().is_empty(), "{case:?}");
        assert_eq!(
            backfill::waiting(&e.db, &e.agents()).unwrap(),
            1,
            "{case:?}"
        );
        let pass = e.backfill();
        assert_eq!(
            (pass.counted, pass.unreadable, pass.left),
            (1, 0, 0),
            "{case:?}"
        );
        assert_eq!(e.rows(), case.rows(), "{case:?}");
        // done once: another pass finds nothing, and writes the mark
        assert_eq!(e.backfill().counted, 0, "{case:?}");
        assert_eq!(e.rows(), case.rows(), "{case:?}");
        assert!(e.db.meta_get(backfill::DONE_KEY).unwrap().is_some());
    }
}

/// The agent's own list of outcomes, as the report carries it.
fn reported(case: Case) -> Vec<ToolOutcome> {
    let e = world(case.agent());
    e.agents()
        .get(case.agent())
        .unwrap()
        .tool_outcomes()
        .to_vec()
}

#[test]
fn a_count_of_an_outcome_the_agent_does_not_report_is_never_stored() {
    for case in CASES {
        let mut e = case_world(case);
        e.backfill();
        let list = reported(case);
        for (outcome, column) in [
            (ToolOutcome::Error, "errors"),
            (ToolOutcome::Blocked, "blocked"),
            (ToolOutcome::Declined, "declined"),
            (ToolOutcome::Interrupted, "interrupted"),
            (ToolOutcome::Unknown, "unknown"),
        ] {
            let n: i64 =
                e.db.conn
                    .query_row(
                        &format!("SELECT COALESCE(sum({column}),0) FROM tool_day"),
                        [],
                        |r| r.get(0),
                    )
                    .unwrap();
            if !list.contains(&outcome) {
                assert_eq!(n, 0, "{case:?} reports no {column}, so none is counted");
            }
        }
        // and the report says what the agent can show
        let r = agent_eye::tools::report::build(&e.db, &e.cfg, 3650, now_ms(), &|_| 0).unwrap();
        assert_eq!(r.agents.len(), 1, "{case:?}");
        assert_eq!(r.agents[0].outcomes, list, "{case:?}");
    }
}

#[test]
fn the_programs_of_the_shell_calls_are_counted_with_the_calls() {
    let mut e = case_world(Case::CodexLegacy);
    e.backfill();
    // a code mode program holds `cat | wc`; `head` and `wc` only filter a pipe
    let program = |p: &str, lines, starts| (p.to_string(), lines, starts);
    assert_eq!(
        e.programs(),
        vec![
            program("cat", 1, 1),
            program("git", 1, 1),
            program("head", 1, 0),
            program("ls", 1, 1),
            program("npm", 1, 1),
            program("python3", 1, 1),
            program("rg", 1, 1),
            program("rm", 1, 1),
            program("sleep", 1, 1),
            program("wc", 1, 0),
        ]
    );
    let agy = {
        let mut e = case_world(Case::Agy);
        e.backfill();
        e.programs()
    };
    let names: Vec<&str> = agy.iter().map(|(p, _, _)| p.as_str()).collect();
    assert_eq!(names, ["git", "head", "ls", "pwd", "sleep"]);
}

/// The session of `case`, read whole once and left to the backfill.
fn case_world(case: Case) -> World {
    let mut e = world(case.agent());
    case.write_head(&e, case.len());
    e.scan();
    e
}

/// Every order of the scan, the backfill and a file that grows: each gives the whole read.
fn assert_every_order_gives_the_whole(case: Case, at: usize) {
    let whole = case.rows();
    let label = format!("{case:?}, first read after {at}");

    // the scan first: it adds nothing to a session without tool calls, the backfill then reads it whole
    let mut e = case.grown(at);
    e.forget_tools();
    e.scan();
    e.backfill();
    e.scan();
    assert_eq!(e.rows(), whole, "scan first, {label}");

    // the backfill first: it waits for the scan if that has not read the new lines yet
    let mut e = world(case.agent());
    case.write_head(&e, at);
    e.scan();
    case.grow(&e, at);
    e.backfill();
    e.scan();
    e.backfill();
    e.scan();
    assert_eq!(e.rows(), whole, "backfill first, {label}");

    // counted early, the rest read by the normal read
    let mut e = world(case.agent());
    case.write_head(&e, at);
    e.scan();
    e.backfill();
    case.grow(&e, at);
    e.scan();
    e.backfill();
    e.scan();
    assert_eq!(e.rows(), whole, "counted early, {label}");
}

#[test]
fn a_session_that_grew_before_the_backfill_got_to_it_is_counted_once_whichever_comes_first() {
    for case in [Case::CodexLegacy, Case::CodexPaginated, Case::Agy] {
        // wherever the first read stopped, with the carry of a call that waited for its result
        for at in 1..case.len() {
            assert_every_order_gives_the_whole(case, at);
        }
    }
    // OpenCode is read whole each time: a session counted early is counted again once it grew
    for at in 1..Case::OpenCode.len() {
        assert_every_order_gives_the_whole(Case::OpenCode, at);
    }
}

#[test]
fn a_counted_session_that_grows_gets_only_what_is_new_from_the_normal_read() {
    for case in [Case::CodexLegacy, Case::CodexPaginated, Case::Agy] {
        let mut e = world(case.agent());
        let at = case.middle();
        case.write_head(&e, at);
        e.scan();
        e.backfill();
        let before = e.rows();
        assert_ne!(before, case.rows(), "{case:?}");
        case.grow(&e, at);
        e.scan();
        assert_eq!(e.rows(), case.rows(), "{case:?}");
        // a scan that finds nothing new changes nothing
        e.scan();
        scan(&mut e.db, &e.cfg, false).unwrap();
        assert_eq!(e.rows(), case.rows(), "{case:?}");
    }
}

#[test]
fn a_full_scan_and_a_rewritten_file_leave_the_session_to_the_backfill_again() {
    for case in CASES {
        let mut e = case_world(case);
        e.backfill();
        scan(&mut e.db, &e.cfg, true).unwrap();
        assert!(e.rows().is_empty(), "a full scan starts over, {case:?}");
        e.backfill();
        assert_eq!(e.rows(), case.rows(), "{case:?}");
    }
}

#[test]
fn an_old_session_gets_its_calls_from_its_files_and_nothing_else_changes() {
    for case in CASES {
        let mut e = case_world(case);
        let cursors = |e: &World| -> Vec<String> {
            e.db.conn
                .prepare("SELECT path||'|'||COALESCE(marker,'') FROM cursor ORDER BY path")
                .unwrap()
                .query_map([], |r| r.get(0))
                .unwrap()
                .collect::<rusqlite::Result<_>>()
                .unwrap()
        };
        let before = cursors(&e);
        e.forget_tools();
        e.backfill();
        assert_eq!(cursors(&e), before, "{case:?}");
        assert_eq!(e.rows(), case.rows(), "{case:?}");
    }
}

#[test]
fn a_session_whose_transcript_is_gone_gets_its_calls_from_eyes_archive_copy() {
    for case in CASES {
        let mut e = case_world(case);
        let id: String =
            e.db.conn
                .query_row("SELECT id FROM session", [], |r| r.get(0))
                .unwrap();
        agent_eye::archive::archive_session(&e.db, &e.paths, &e.agents(), &id).unwrap();
        e.forget_tools();
        case.remove(&e);
        e.scan();
        assert_eq!(
            backfill::waiting(&e.db, &e.agents()).unwrap(),
            1,
            "{case:?}"
        );
        e.backfill();
        assert_eq!(e.rows(), case.rows(), "{case:?}");
    }
}

#[test]
fn a_session_of_any_agent_whose_files_are_gone_waits_for_nothing() {
    for case in CASES {
        let mut e = case_world(case);
        e.forget_tools();
        case.remove(&e);
        e.scan();
        assert_eq!(
            backfill::waiting(&e.db, &e.agents()).unwrap(),
            0,
            "{case:?}"
        );
        assert_eq!(e.state_rows(), 0, "{case:?}");
    }
}

#[test]
fn an_empty_home_of_any_agent_has_nothing_to_backfill() {
    for agent in ["codex", "agy", "opencode"] {
        let mut e = world(agent);
        e.scan();
        e.backfill();
        assert!(e.rows().is_empty(), "{agent}");
        assert_eq!(backfill::waiting(&e.db, &e.agents()).unwrap(), 0, "{agent}");
    }
}

#[test]
fn a_session_in_a_folder_excluded_after_it_was_indexed_gets_no_calls() {
    for case in CASES {
        let mut e = case_world(case);
        e.cfg.exclude.paths = vec!["/tmp/demo".into()];
        e.backfill();
        assert!(e.rows().is_empty(), "{case:?}");
        assert_eq!(
            backfill::waiting(&e.db, &e.agents()).unwrap(),
            0,
            "{case:?}"
        );
    }
}

/// A sub-agent's transcript is read whole, and its calls count toward its parent as `sub` calls.
#[test]
fn the_transcript_of_a_sub_agent_gives_its_calls() {
    let tmp = tempfile::tempdir().unwrap();

    let rollout = tmp.path().join("rollout.jsonl");
    write(&rollout, CODEX_LEGACY);
    let source = |path: &Path| Source {
        path: path.to_path_buf(),
        stamp: Stamp::of_file(path).unwrap(),
    };
    let codex = Codex::new(tmp.path().join("codex"));
    let read = codex.read_usage(&source(&rollout), None, None).unwrap();
    assert_eq!(read.tool_calls.len(), 12);
    assert_eq!(read.tool_calls, codex.tool_calls(&rollout).unwrap());
    assert!(
        read.replaces,
        "a rollout is read whole again at every change"
    );

    let folder = tmp
        .path()
        .join("agy/brain/b9999999-9999-4999-8999-999999999999");
    let log = folder.join(".system_generated/logs/transcript_full.jsonl");
    write(&log, AGY);
    let agy = Agy::new(tmp.path().join("agy"));
    let read = agy.read_usage(&source(&folder), None, None).unwrap();
    assert_eq!(read.tool_calls.len(), 12);
    assert_eq!(read.tool_calls, agy.tool_calls(&folder).unwrap());
}
