//! The multiple-choice questions an agent asked, from the files to the database: the normal read
//! (a file read whole, and one that grows between two reads at any line), the back-fill of
//! sessions an older eye already read, the search, and the rules that keep a question from being
//! stored twice or kept after `eye forget`.

#[allow(dead_code)]
#[path = "support/world.rs"]
mod world;

use agent_eye::asked::backfill;
use agent_eye::config::Config;
use agent_eye::forget;
use agent_eye::search::find;
use std::io::Write;
use std::path::{Path, PathBuf};
use world::World;

const SID: &str = "ffffffff-0000-4000-8000-000000000006";
/// One session of every shape of question; see the fixture's test in the Claude adapter.
const FIXTURE: &str = include_str!("fixtures/claude-asked.jsonl");

/// A Claude Code session with `text` as its transcript.
fn env(text: &str) -> World {
    let tmp = tempfile::tempdir().unwrap();
    let claude = tmp.path().join("claude");
    let proj = claude.join("projects/-work-demo");
    std::fs::create_dir_all(&proj).unwrap();
    std::fs::write(proj.join(format!("{SID}.jsonl")), text).unwrap();
    World::around(tmp, claude.clone(), |paths| {
        let mut cfg = Config::load_or_create(&paths.config_path()).unwrap();
        cfg.override_agent_dir("claude", claude);
        cfg
    })
}

/// A row as the tests compare it: the key, then what the row says.
type Row = (String, String, String, String, i64);

impl World {
    fn transcript(&self) -> PathBuf {
        self.dir
            .join("projects/-work-demo")
            .join(format!("{SID}.jsonl"))
    }

    fn rows(&self) -> Vec<Row> {
        self.db
            .conn
            .prepare(
                "SELECT key, title, status, COALESCE(detail,''), updated_at FROM stream
                 WHERE session_id=?1 AND kind='asked' ORDER BY sort, key",
            )
            .unwrap()
            .query_map([SID], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
            })
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap()
    }

    /// The database as it was before 0.6: sessions read, no questions kept.
    fn forget_questions(&self) {
        self.db
            .conn
            .execute("DELETE FROM stream WHERE kind='asked'", [])
            .unwrap();
        self.db
            .conn
            .execute("DELETE FROM meta WHERE key LIKE 'asked_seen:%'", [])
            .unwrap();
    }

    fn backfill(&mut self) -> backfill::Pass {
        backfill::run_all(&mut self.db, &self.paths, &self.cfg).unwrap()
    }
}

fn append(path: &Path, text: &str) {
    let mut f = std::fs::OpenOptions::new().append(true).open(path).unwrap();
    f.write_all(text.as_bytes()).unwrap();
}

/// The rows one read of the whole fixture gives.
fn whole() -> Vec<Row> {
    let mut e = env(FIXTURE);
    e.scan();
    e.rows()
}

fn lines() -> Vec<&'static str> {
    FIXTURE.lines().collect()
}

fn text(lines: &[&str]) -> String {
    lines.iter().map(|l| format!("{l}\n")).collect()
}

#[test]
fn a_session_read_for_the_first_time_has_its_questions_and_nothing_waits() {
    let mut e = env(FIXTURE);
    e.scan();
    let rows = e.rows();
    let status = |key: &str| rows.iter().find(|r| r.0 == key).unwrap().2.clone();
    assert_eq!(rows.len(), 7);
    assert_eq!(status("toolu_ask1:0"), "answered");
    assert_eq!(status("toolu_ask2:0"), "declined");
    assert_eq!(status("toolu_ask3:1"), "open");
    let row = |key: &str| rows.iter().find(|r| r.0 == key).unwrap();
    // the question, then the pick; a note goes on a second line; one line each
    assert_eq!(
        row("toolu_ask1:0").1,
        "Where should the demo keep its tokens?"
    );
    assert_eq!(row("toolu_ask1:0").3, "OS keychain");
    assert_eq!(
        row("toolu_ask1:1").3,
        "Unit tests; Lint, format and types; Smoke run"
    );
    assert_eq!(
        row("toolu_ask1:3").3,
        "Next release\nthe docs are not ready"
    );
    assert_eq!(row("toolu_ask2:0").3, "\nnot now, ask me later");
    assert_eq!(row("toolu_ask3:0").3, "");
    assert_eq!(backfill::waiting(&e.db, &e.agents()).unwrap(), 0);
    // reading it again adds nothing
    e.scan();
    e.db.conn.execute("DELETE FROM cursor", []).unwrap();
    e.scan();
    assert_eq!(e.rows(), rows);
}

#[test]
fn a_file_that_grows_between_two_reads_at_any_line_gives_the_rows_of_one_read() {
    let expected = whole();
    let lines = lines();
    for split in 1..lines.len() {
        let mut e = env(&text(&lines[..split]));
        e.scan();
        append(&e.transcript(), &text(&lines[split..]));
        e.scan();
        assert_eq!(
            e.rows(),
            expected,
            "read in two goes, split after line {split}"
        );
    }
    // and one line at a time
    let mut e = env("");
    for line in &lines {
        append(&e.transcript(), &format!("{line}\n"));
        e.scan();
    }
    assert_eq!(e.rows(), expected, "read one line at a time");
}

#[test]
fn the_back_fill_and_the_scan_agree_in_either_order() {
    let expected = whole();
    let lines = lines();
    for split in 1..lines.len() {
        for backfill_first in [false, true] {
            // an eye from before 0.6 read the first lines and kept no questions
            let mut e = env(&text(&lines[..split]));
            e.scan();
            e.forget_questions();
            append(&e.transcript(), &text(&lines[split..]));
            if backfill_first {
                e.backfill();
                e.scan();
            } else {
                e.scan();
                e.backfill();
            }
            let rows = e.rows();
            assert_eq!(
                rows.iter().map(|r| (&r.0, &r.1)).collect::<Vec<_>>(),
                expected.iter().map(|r| (&r.0, &r.1)).collect::<Vec<_>>(),
                "split after line {split}, back-fill first: {backfill_first}"
            );
            // each question ends the way it did, except one the old read passed open and the
            // scan then settled without having seen its call (the time of its own is lost)
            for (got, want) in rows.iter().zip(&expected) {
                assert_eq!((&got.2, &got.3), (&want.2, &want.3), "{} at {split}", got.0);
            }
            assert_eq!(backfill::waiting(&e.db, &e.agents()).unwrap(), 0);
        }
    }
}

#[test]
fn a_question_open_when_an_older_eye_stopped_is_settled_by_the_answer_that_comes_later() {
    let lines = lines();
    // the call is read, its answer is not there yet, and the carry that would pair them is not kept
    let mut e = env(&text(&lines[..3]));
    e.scan();
    e.forget_questions();
    e.db.conn
        .execute("DELETE FROM meta WHERE key LIKE 'pending:%'", [])
        .unwrap();
    e.backfill();
    assert!(e.rows().iter().all(|r| r.2 == "open"));
    append(&e.transcript(), &text(&lines[3..5]));
    e.scan();
    let rows = e.rows();
    assert_eq!(rows.iter().filter(|r| r.2 == "answered").count(), 4);
    assert_eq!(rows[3].3, "Next release\nthe docs are not ready");
}

#[test]
fn a_transcript_that_is_rewritten_replaces_what_was_stored() {
    let mut e = env(FIXTURE);
    e.scan();
    // the file is replaced by a shorter one: only the first question is left
    let lines = lines();
    std::fs::write(e.transcript(), text(&lines[..3])).unwrap();
    e.db.conn.execute("DELETE FROM cursor", []).unwrap();
    e.scan();
    let rows = e.rows();
    assert_eq!(rows.len(), 4);
    assert!(rows.iter().all(|r| r.2 == "open"));
}

#[test]
fn what_you_were_asked_and_picked_is_found_by_search() {
    let mut e = env(FIXTURE);
    e.scan();
    // a word only a question has, a word only a pick has, a word only a note has
    for word in ["demo keep its tokens", "keychain", "docs", "fastest"] {
        let hits = find(&e.db, &[word.to_string()], 5, true, 0).unwrap();
        assert_eq!(hits.len(), 1, "{word}");
    }
    // nothing for a word nobody said
    assert!(find(&e.db, &["hobgoblin".to_string()], 5, true, 0)
        .unwrap()
        .is_empty());
    // the back-fill of a session read before 0.6 makes it findable too
    e.forget_questions();
    e.db.conn.execute("DELETE FROM session_fts", []).unwrap();
    e.backfill();
    assert_eq!(
        find(&e.db, &["keychain".to_string()], 5, true, 0)
            .unwrap()
            .len(),
        1
    );
}

#[test]
fn forget_takes_the_questions_and_the_marker_with_the_session() {
    let mut e = env(FIXTURE);
    e.scan();
    assert_eq!(e.rows().len(), 7);
    let s = forget::by_ids(&e.db, &[SID.to_string()]).unwrap();
    forget::forget(&e.db, &e.paths, &e.cfg, &e.agents(), &s, false).unwrap();
    assert!(e.rows().is_empty());
    let markers: i64 =
        e.db.conn
            .query_row(
                "SELECT count(*) FROM meta WHERE key LIKE 'asked_seen:%'",
                [],
                |r| r.get(0),
            )
            .unwrap();
    assert_eq!(markers, 0);
}
