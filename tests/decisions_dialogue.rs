//! What the decisions pass reads of Codex, agy and OpenCode: whole messages, cut once by
//! `decisions::convo` (6,000 characters for yours, 1,500 with the middle cut for the agent's), so
//! the end of a long reply, where a decision or a question often sits, is read. The panel's
//! conversation keeps its own 4,000-character cut. Each session is a real-shaped fixture of the
//! agent (the Codex and agy ones are the checked-in fixtures, with one reply and one prompt made
//! long; the OpenCode one has the `session_v2` tables as `tests/opencode.rs` makes them).

use agent_eye::agents::agy::Agy;
use agent_eye::agents::codex::Codex;
use agent_eye::agents::opencode::OpenCode;
use agent_eye::agents::Agent;
use agent_eye::conversation::{Message, TEXT_CAP};
use agent_eye::decisions::convo::{self, Who, AGENT_CAP, USER_CAP};
use agent_eye::util::head_chars;
use rusqlite::Connection;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

/// The last words of the long reply: the question a person would answer next.
const LAST_WORDS: &str = "Should I tag the release now or wait for the review?";

/// A reply of about 9,000 characters that ends in a question.
fn long_reply() -> String {
    format!(
        "{} {LAST_WORDS}",
        "The census covers every enclosure and its keeper.".repeat(180)
    )
}

/// A prompt of about 5,000 characters, over the panel's cut and under the pass's, with a secret in
/// it.
fn long_prompt() -> String {
    format!(
        "{} use password: hunter2hunter2 please",
        "Notes from the keeper, one line more.".repeat(130)
    )
}

/// `v` with every string that holds `from` having it replaced by `to`.
fn replace_text(v: &mut Value, from: &str, to: &str) {
    match v {
        Value::String(s) if s.contains(from) => *s = s.replace(from, to),
        Value::Array(a) => a.iter_mut().for_each(|x| replace_text(x, from, to)),
        Value::Object(o) => o.values_mut().for_each(|x| replace_text(x, from, to)),
        _ => {}
    }
}

/// A checked-in session with its lines read as JSON, the given texts replaced, written to `to`.
fn fixture_with(src: &str, to: &Path, texts: &[(&str, &str)]) {
    let lines: Vec<String> = src
        .lines()
        .map(|l| {
            let mut v: Value = serde_json::from_str(l).unwrap();
            for (from, with) in texts {
                replace_text(&mut v, from, with);
            }
            v.to_string()
        })
        .collect();
    std::fs::create_dir_all(to.parent().unwrap()).unwrap();
    std::fs::write(to, lines.join("\n") + "\n").unwrap();
}

/// What a session's two readers make of it, and what the pass reads.
fn check(agent: &dyn Agent, path: &Path) {
    let panel = agent.read_conversation(path).unwrap();
    let whole = agent.read_dialogue(path).unwrap();
    let prompt = long_prompt().replace("hunter2hunter2", "[masked]");
    let reply = long_reply();
    let count = |s: &str| s.chars().count();

    // the same messages in the same order, whole in one and cut at the panel's length in the other
    let shape = |m: &[Message]| {
        m.iter()
            .map(|m| (m.role, m.ts, m.tools))
            .collect::<Vec<_>>()
    };
    assert_eq!(shape(&panel), shape(&whole));
    for (p, w) in panel.iter().zip(&whole) {
        assert!(!w.truncated);
        if count(&w.text) > TEXT_CAP {
            assert!(p.truncated, "{}", p.role);
            assert_eq!(p.text, head_chars(&w.text, TEXT_CAP));
        } else {
            assert_eq!((&p.text, p.truncated), (&w.text, false));
        }
    }
    // the panel is as it was: your 5,000 characters cut at 4,000, and the reply's end gone
    let panel_sizes: Vec<_> = panel.iter().map(|m| count(&m.text)).collect();
    assert_eq!(panel_sizes.iter().filter(|n| **n == TEXT_CAP).count(), 2);
    assert!(panel.iter().all(|m| !m.text.contains(LAST_WORDS)));

    // the pass reads your prompt whole, masked, and the reply from both ends
    let turns = convo::conversation(&whole);
    let first = &turns[0];
    assert_eq!(first.who, Who::User);
    assert_eq!(first.text, prompt, "your prompt is under the pass's cap");
    assert!(first.full > TEXT_CAP && first.full < USER_CAP);
    assert!(!first.text.contains("hunter2"));
    let said = turns
        .iter()
        .find(|t| t.who == Who::Agent && t.text.contains("\n[…]\n"))
        .expect("the long reply is cut in the middle by the pass");
    assert!(said.text.ends_with(LAST_WORDS), "{}", said.text);
    assert!(said.full >= count(&reply), "the reply was read whole first");
    assert!(count(&said.text) <= AGENT_CAP + "\n[…]\n".len());
    // what came after it is its own message
    assert!(turns
        .iter()
        .any(|t| t.who == Who::User && t.text == "go with B"));
}

#[test]
fn codex_gives_the_pass_a_whole_reply_and_the_panel_its_cut_one() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("rollout.jsonl");
    fixture_with(
        include_str!(
            "fixtures/codex-home/sessions/2026/11/09/rollout-2026-11-09T15-03-11-019a6b2e-7c10-7a41-9d3e-5f0c2b7a1e44.jsonl"
        ),
        &path,
        &[
            ("Fix the flaky retry loop, see APP-123", &long_prompt()),
            (
                "Done. I opened https://github.com/org/app/pull/42 for review. Want me to also add a changelog entry?",
                &long_reply(),
            ),
            ("Yes, add the changelog entry", "go with B"),
        ],
    );
    check(&Codex::new(tmp.path().join("codex")), &path);
}

#[test]
fn agy_gives_the_pass_a_whole_reply_and_the_panel_its_cut_one() {
    let tmp = tempfile::tempdir().unwrap();
    let log = Path::new(env!("CARGO_MANIFEST_DIR")).join(
        "tests/fixtures/agy-home/brain/a1111111-1111-4111-8111-111111111111/.system_generated/logs/transcript_full.jsonl",
    );
    let folder = tmp
        .path()
        .join("brain/a1111111-1111-4111-8111-111111111111");
    fixture_with(
        &std::fs::read_to_string(log).unwrap(),
        &folder.join(".system_generated/logs/transcript_full.jsonl"),
        &[
            (
                "Count the quokkas in the census CSV and mention APP-12",
                &long_prompt(),
            ),
            (
                "There are 41 quokkas. Details in https://github.com/acme/zoo/pull/7",
                &long_reply(),
            ),
            ("Thanks, now list the enclosures", "go with B"),
        ],
    );
    check(&Agy::new(tmp.path().to_path_buf()), &folder);
}

/// A `session_v2` session: a long prompt, a turn of a tool call and two replies of which the second
/// is long, then a short prompt and a short reply.
fn opencode_session(dir: &Path) -> PathBuf {
    const ID: &str = "ses_v2koala";
    let db = dir.join("opencode.db");
    let c = Connection::open(&db).unwrap();
    c.execute_batch(
        "CREATE TABLE session_v2 (id text PRIMARY KEY, project_id text, directory text NOT NULL, parent_id text, title text, time_created integer, time_updated integer);
         CREATE TABLE session_message (id text PRIMARY KEY, session_id text NOT NULL, type text NOT NULL, seq integer NOT NULL, time_created integer, time_updated integer, data text NOT NULL);
         CREATE TABLE session_part (message_id text NOT NULL, session_id text NOT NULL, ordinal integer NOT NULL, type text NOT NULL, data text NOT NULL, PRIMARY KEY (message_id, ordinal));",
    )
    .unwrap();
    c.execute(
        "INSERT INTO session_v2 VALUES(?1,'p','/work/koala hub',NULL,'Koala census',1793100000000,1793100010000)",
        [ID],
    )
    .unwrap();
    let msg = |id: &str, kind: &str, seq: i64, t: i64, data: Value| {
        c.execute(
            "INSERT INTO session_message VALUES(?1,?2,?3,?4,?5,?5,?6)",
            (id, ID, kind, seq, t, data.to_string()),
        )
        .unwrap();
    };
    let part = |msg: &str, ordinal: i64, kind: &str, data: Value| {
        c.execute(
            "INSERT INTO session_part VALUES(?1,?2,?3,?4,?5)",
            (msg, ID, ordinal, kind, data.to_string()),
        )
        .unwrap();
    };
    msg(
        "msg_1",
        "user",
        1,
        1_793_100_000_000,
        json!({"text": long_prompt(), "files": []}),
    );
    msg(
        "msg_2",
        "assistant",
        2,
        1_793_100_005_000,
        json!({"agent": "build", "model": {"id": "koala-2", "providerID": "acme"}, "content": [],
               "tokens": {"input": 200, "output": 50, "reasoning": 5, "cache": {"read": 800, "write": 0}}}),
    );
    part(
        "msg_2",
        0,
        "tool",
        json!({"type": "tool", "id": "t1", "name": "read", "state": {"status": "completed", "input": {"filePath": "/work/koala hub/map.txt"}}}),
    );
    part(
        "msg_2",
        1,
        "text",
        json!({"type": "text", "text": "Looking at the enclosures."}),
    );
    part(
        "msg_2",
        2,
        "text",
        json!({"type": "text", "text": long_reply()}),
    );
    msg(
        "msg_3",
        "user",
        3,
        1_793_100_008_000,
        json!({"text": "go with B", "files": []}),
    );
    msg(
        "msg_4",
        "assistant",
        4,
        1_793_100_009_000,
        json!({"agent": "build", "model": {"id": "koala-2", "providerID": "acme"}, "content": []}),
    );
    part(
        "msg_4",
        0,
        "text",
        json!({"type": "text", "text": "Tagged."}),
    );
    drop(c);
    PathBuf::from(format!("{}#{ID}", db.display()))
}

#[test]
fn opencode_gives_the_pass_a_whole_reply_and_the_panel_its_cut_one() {
    let tmp = tempfile::tempdir().unwrap();
    let path = opencode_session(tmp.path());
    check(&OpenCode::new(tmp.path().to_path_buf()), &path);
}
