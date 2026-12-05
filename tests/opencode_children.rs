//! OpenCode's sub-agent sessions (rows with a `parent_id`, or `parentID` in the older files) are no
//! sessions of their own, and their calls and tokens count toward the session they belong to, as a
//! Claude Code sub-agent's do. The database has the real 2.3.2 schema (`tests/fixtures/opencode-real`)
//! and the messages the shape of its real export; the text is made up.

#[allow(dead_code)]
#[path = "support/world.rs"]
mod world;

use agent_eye::agents::opencode::OpenCode;
use agent_eye::agents::Agent;
use agent_eye::config::Config;
use agent_eye::tools::backfill as tools_backfill;
use agent_eye::usage::backfill as usage_backfill;
use rusqlite::Connection;
use serde_json::{json, Value};
use std::path::Path;
use world::World;

const PARENT: &str = "ses_parent";
const CHILD: &str = "ses_child";
const GRANDCHILD: &str = "ses_grandchild";

fn database(dir: &Path) -> Connection {
    let c = Connection::open(dir.join("opencode.db")).unwrap();
    c.execute_batch(
        &std::fs::read_to_string(
            Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/opencode-real/schema.sql"),
        )
        .unwrap(),
    )
    .unwrap();
    c.execute_batch("PRAGMA foreign_keys=OFF").unwrap();
    c
}

/// The database again, for a test that changes it after the scan.
fn reopen(dir: &Path) -> Connection {
    let c = Connection::open(dir.join("opencode.db")).unwrap();
    c.execute_batch("PRAGMA foreign_keys=OFF").unwrap();
    c
}

fn session(c: &Connection, id: &str, parent: Option<&str>, updated: i64) {
    c.execute(
        "INSERT INTO session_v2(id, project_id, slug, directory, parent_id, title, version, time_created, time_updated)
         VALUES(?1,'global','s','/work/demo',?2,?3,'2.3.2',1,?4)
         ON CONFLICT(id) DO UPDATE SET time_updated=excluded.time_updated",
        (id, parent, format!("title of {id}"), updated),
    )
    .unwrap();
}

/// A shell call as OpenCode 2.3.2 writes it into the content of an assistant message.
fn shell(command: &str, exit: i64) -> Value {
    json!({"type": "tool", "id": format!("call-{command}"), "name": "shell", "executed": false,
        "state": {"status": "completed", "input": {"command": command},
            "content": [{"type": "text", "text": "(no output)"}],
            "metadata": {"status": "completed", "truncated": false, "exit": exit}},
        "time": {"created": 1, "ran": 2, "completed": 3}})
}

fn read(path: &str) -> Value {
    json!({"type": "tool", "id": format!("call-{path}"), "name": "read", "executed": false,
        "state": {"status": "completed", "input": {"filePath": path},
            "content": [{"type": "text", "text": "x"}], "metadata": {}},
        "time": {"created": 1, "ran": 2, "completed": 3}})
}

/// A user message and the assistant message that answered it, with `tools` and `tokens` of input.
fn turn(c: &Connection, sid: &str, n: i64, at: i64, tools: Vec<Value>, tokens: i64) {
    let ins = "INSERT INTO session_message VALUES(?1,?2,?3,?4,?5,?5,?6)";
    c.execute(
        ins,
        (
            format!("msg_{sid}_{n}u"),
            sid,
            "user",
            2 * n,
            at,
            json!({"text": "do it", "files": []}).to_string(),
        ),
    )
    .unwrap();
    let mut content = vec![json!({"type": "text", "text": "On it."})];
    content.extend(tools);
    c.execute(
        ins,
        (
            format!("msg_{sid}_{n}a"),
            sid,
            "assistant",
            2 * n + 1,
            at + 1_000,
            json!({"agent": "build", "model": {"id": "koala-2", "providerID": "acme", "variant": "default"},
                "content": content,
                "tokens": {"input": tokens, "output": 10, "reasoning": 0, "cache": {"read": 0, "write": 0}}})
            .to_string(),
        ),
    )
    .unwrap();
}

/// A session with one call, a sub-agent of it with three, and a sub-agent of that with one.
fn world() -> World {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("opencode");
    std::fs::create_dir_all(&dir).unwrap();
    let c = database(&dir);
    session(&c, PARENT, None, 1_793_100_010_000);
    session(&c, CHILD, Some(PARENT), 1_793_100_020_000);
    session(&c, GRANDCHILD, Some(CHILD), 1_793_100_030_000);
    turn(&c, PARENT, 1, 1_793_100_000_000, vec![shell("ls", 0)], 100);
    turn(
        &c,
        CHILD,
        1,
        1_793_100_001_000,
        vec![shell("grep x src | head", 1), read("/work/demo/a.rs")],
        50,
    );
    turn(
        &c,
        GRANDCHILD,
        1,
        1_793_100_002_000,
        vec![shell("git status", 0)],
        7,
    );
    drop(c);
    World::around(tmp, dir.clone(), |_| {
        Config::parse(&format!(
            "[agents]\nenabled = [\"opencode\"]\n[agents.opencode]\ndir = \"{}\"\n",
            dir.display()
        ))
        .unwrap()
    })
}

/// `(tool, sub, calls, errors)` of the session's calls, and `(program, lines)`.
type Counted = (Vec<(String, i64, i64, i64)>, Vec<(String, i64)>);

impl World {
    /// Count what the scan found, as the daemon and `eye usage` do.
    fn count(&mut self) {
        tools_backfill::run_all(&mut self.db, &self.paths, &self.cfg).unwrap();
        let agents = self.agents();
        usage_backfill::run_all(&mut self.db, &self.paths, &agents).unwrap();
    }

    fn counted(&self) -> Counted {
        let tools = self
            .db
            .conn
            .prepare(
                "SELECT tool, sub, sum(calls), sum(errors) FROM tool_day WHERE session_id=?1
                 GROUP BY tool, sub ORDER BY tool, sub",
            )
            .unwrap()
            .query_map([PARENT], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
            })
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap();
        let programs = self
            .db
            .conn
            .prepare("SELECT program, sum(lines) FROM program_day WHERE session_id=?1 GROUP BY program ORDER BY program")
            .unwrap()
            .query_map([PARENT], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap();
        (tools, programs)
    }

    /// The tokens counted by day against the session's own columns and its sub-agents'.
    fn tokens(&self) -> (i64, i64) {
        let by_day = self
            .db
            .conn
            .query_row(
                "SELECT COALESCE(sum(tok_in+tok_out+tok_cw+tok_cr),0) FROM usage_day WHERE session_id=?1",
                [PARENT],
                |r| r.get(0),
            )
            .unwrap();
        let t = self.session(PARENT).tokens.unwrap();
        (by_day, t.total())
    }
}

fn row(tool: &str, sub: i64, calls: i64, errors: i64) -> (String, i64, i64, i64) {
    (tool.to_string(), sub, calls, errors)
}

/// Everything the three sessions come to when they are read whole.
fn whole() -> (Counted, (i64, i64)) {
    let mut w = world();
    w.scan();
    w.count();
    (w.counted(), w.tokens())
}

#[test]
fn a_sub_agent_session_is_no_session_and_its_calls_and_tokens_count_toward_the_one_it_belongs_to() {
    let mut w = world();
    let st = w.scan();
    assert_eq!(st.files_seen, 1, "only the session the person started");
    assert!(w.db.session_by_id(CHILD).unwrap().is_none());
    assert!(w.db.session_by_id(GRANDCHILD).unwrap().is_none());
    w.count();
    let (calls, programs) = w.counted();
    assert_eq!(
        calls,
        vec![
            row("read", 1, 1, 0),
            // its own `ls`; the sub-agent's failed `grep`; the sub-agent's sub-agent's `git`
            row("shell", 0, 1, 0),
            row("shell", 1, 2, 1),
        ]
    );
    let names: Vec<&str> = programs.iter().map(|p| p.0.as_str()).collect();
    assert_eq!(names, ["git", "grep", "head", "ls"]);
    // the tokens of the sub-agents (60 and 18, with the output of each) are the session's `tok_sub`
    // and are in the days
    let s = w.session(PARENT).tokens.unwrap();
    assert_eq!((s.input + s.output, s.subagents_total), (110, 77));
    assert_eq!(w.tokens(), (187, 187));
}

#[test]
fn what_a_sub_agent_did_after_it_was_counted_is_counted_once_in_any_order() {
    let want = {
        let mut w = world();
        let c = reopen(&w.dir);
        turn(&c, CHILD, 2, 1_793_100_040_000, vec![shell("make", 0)], 20);
        session(&c, CHILD, Some(PARENT), 1_793_100_050_000);
        drop(c);
        w.scan();
        w.count();
        (w.counted(), w.tokens())
    };
    assert_ne!(whole(), want);
    // counted early, then the sub-agent went on: the scan finds its stamp moved, the count is made again
    let mut w = world();
    w.scan();
    w.count();
    let c = reopen(&w.dir);
    turn(&c, CHILD, 2, 1_793_100_040_000, vec![shell("make", 0)], 20);
    session(&c, CHILD, Some(PARENT), 1_793_100_050_000);
    drop(c);
    w.scan();
    w.count();
    w.scan();
    w.count();
    assert_eq!((w.counted(), w.tokens()), want);
    // the sub-agent went on before the first count
    let mut w = world();
    w.scan();
    let c = reopen(&w.dir);
    turn(&c, CHILD, 2, 1_793_100_040_000, vec![shell("make", 0)], 20);
    session(&c, CHILD, Some(PARENT), 1_793_100_050_000);
    drop(c);
    w.count();
    w.scan();
    w.count();
    assert_eq!((w.counted(), w.tokens()), want);
}

#[test]
fn a_home_counted_by_rc1_gets_its_sub_agents_in_one_round_and_the_next_changes_nothing() {
    let want = whole();
    let mut w = world();
    w.scan();
    w.count();
    // as 0.6.0-rc.1 left it: only the session's own calls and tokens, and the sub-agents unread
    let c = &w.db.conn;
    for q in [
        "DELETE FROM tool_day WHERE sub=1",
        "DELETE FROM program_day WHERE program IN ('grep','head','git')",
        // the tokens of the two sub-agents: 50 and 7 in, 10 and 10 out
        "UPDATE usage_day SET tok_in=tok_in-57, tok_out=tok_out-20",
        "UPDATE session SET tok_sub=NULL",
        "DELETE FROM cursor WHERE path LIKE '%#ses_child' OR path LIKE '%#ses_grandchild'",
        "DELETE FROM meta WHERE key LIKE 'subtok:%' OR key='counting_version'",
    ] {
        c.execute(q, []).unwrap();
    }
    assert_ne!((w.counted(), w.tokens()), want);
    assert_eq!(w.tokens(), (110, 110));
    // one round
    w.scan();
    w.count();
    assert_eq!((w.counted(), w.tokens()), want);
    assert_eq!(
        w.tokens(),
        (187, 187),
        "the tokens of the sub-agents are in once"
    );
    // and the next one
    w.scan();
    w.count();
    assert_eq!((w.counted(), w.tokens()), want);
}

#[test]
fn a_new_sub_agent_of_a_counted_session_is_counted_by_the_next_read() {
    let mut w = world();
    w.scan();
    w.count();
    let c = reopen(&w.dir);
    session(&c, "ses_second", Some(PARENT), 1_793_100_060_000);
    turn(
        &c,
        "ses_second",
        1,
        1_793_100_055_000,
        vec![read("/work/demo/b.rs")],
        3,
    );
    drop(c);
    w.scan();
    w.count();
    let (calls, _) = w.counted();
    assert_eq!(calls[0], row("read", 1, 2, 0));
}

#[test]
fn a_session_without_sub_agents_and_a_sub_agent_whose_parent_is_unknown_change_nothing() {
    let mut w = world();
    let c = reopen(&w.dir);
    session(&c, "ses_alone", None, 1_793_100_070_000);
    turn(
        &c,
        "ses_alone",
        1,
        1_793_100_065_000,
        vec![shell("pwd", 0)],
        1,
    );
    session(&c, "ses_orphan", Some("ses_missing"), 1_793_100_071_000);
    turn(
        &c,
        "ses_orphan",
        1,
        1_793_100_066_000,
        vec![shell("whoami", 0)],
        1,
    );
    drop(c);
    assert_eq!(w.scan().files_seen, 2);
    w.count();
    assert_eq!(
        w.counted(),
        whole().0,
        "the other session's work is its own"
    );
    let agents = w.agents();
    let agent = agents.get("opencode").unwrap();
    let alone = agent.transcripts().files;
    let alone = alone.iter().find(|t| t.session_id == "ses_alone").unwrap();
    assert!(agent.subagents(alone).transcripts.is_empty());
}

#[test]
fn the_adapter_lists_every_level_of_sub_agents_once_even_if_the_rows_loop_back() {
    let w = world();
    let c = reopen(&w.dir);
    // a row that names its own descendant as its parent: a broken database, not an endless walk
    session(&c, PARENT, Some(GRANDCHILD), 1_793_100_010_000);
    drop(c);
    let oc = OpenCode::new(w.dir.clone());
    let sub = oc.subagents(&agent_eye::agents::Transcript {
        project_dir: String::new(),
        path: w.dir.join("opencode.db#ses_parent"),
        session_id: PARENT.into(),
        stamp: agent_eye::model::Stamp { size: 0, mtime: 0 },
    });
    let mut ids: Vec<String> = sub
        .transcripts
        .iter()
        .map(|s| {
            s.path
                .to_string_lossy()
                .rsplit('#')
                .next()
                .unwrap()
                .to_string()
        })
        .collect();
    ids.sort();
    assert_eq!(
        ids,
        [CHILD, GRANDCHILD],
        "each once, and never the session itself"
    );
}

/// The older layout: JSON files, a sub-agent session names its parent in `parentID`.
#[test]
fn a_sub_agent_of_the_json_file_layout_counts_too() {
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("opencode");
    let put = |rel: &str, v: Value| {
        let p = dir.join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, v.to_string()).unwrap();
    };
    for (id, parent, at) in [("ses_jp", None, 3), ("ses_jc", Some("ses_jp"), 4)] {
        put(
            &format!("storage/session/prj1/{id}.json"),
            json!({"id": id, "version": "1.1.1", "projectID": "prj1", "directory": "/work/demo",
                "parentID": parent, "title": "t", "time": {"created": 1_793_000_000_000i64, "updated": 1_793_000_000_000i64 + at}}),
        );
        let (m, p) = (format!("msg_{id}"), format!("prt_{id}"));
        put(
            &format!("storage/message/{id}/{m}.json"),
            json!({"id": m, "sessionID": id, "role": "assistant", "time": {"created": 1_793_000_010_000i64},
                "modelID": "wombat-1", "providerID": "acme",
                "tokens": {"input": 10, "output": 1, "reasoning": 0, "cache": {"read": 0, "write": 0}}}),
        );
        put(
            &format!("storage/part/{m}/{p}.json"),
            json!({"id": p, "messageID": m, "sessionID": id, "type": "tool", "callID": "c", "tool": "bash",
                "state": {"status": "completed", "input": {"command": if parent.is_some() { "wc -l x" } else { "ls" }},
                    "output": "1", "metadata": {}, "time": {"start": 1_793_000_011_000i64, "end": 1_793_000_012_000i64}}}),
        );
    }
    let mut w = World::around(tmp, dir.clone(), |_| {
        Config::parse(&format!(
            "[agents]\nenabled = [\"opencode\"]\n[agents.opencode]\ndir = \"{}\"\n",
            dir.display()
        ))
        .unwrap()
    });
    assert_eq!(w.scan().files_seen, 1);
    tools_backfill::run_all(&mut w.db, &w.paths, &w.cfg).unwrap();
    let agents = w.agents();
    usage_backfill::run_all(&mut w.db, &w.paths, &agents).unwrap();
    let rows: Vec<(i64, i64)> = w
        .db
        .conn
        .prepare("SELECT sub, sum(calls) FROM tool_day WHERE session_id='ses_jp' GROUP BY sub ORDER BY sub")
        .unwrap()
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap();
    assert_eq!(rows, [(0, 1), (1, 1)]);
    let by_day: i64 =
        w.db.conn
            .query_row(
                "SELECT sum(tok_in+tok_out+tok_cw+tok_cr) FROM usage_day WHERE session_id='ses_jp'",
                [],
                |r| r.get(0),
            )
            .unwrap();
    assert_eq!(by_day, 22);
    assert_eq!(w.session("ses_jp").tokens.unwrap().total(), 22);
}
