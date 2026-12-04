use super::*;
use agent_eye::decisions::items::{self, Item, Kind, Marker, Status};

/// One session of every shape of question (see `tests/asked.rs`): any session will do.
const FIXTURE: &str = include_str!("../fixtures/claude-asked.jsonl");
const SESSION: &str = "ffffffff-0000-4000-8000-000000000006";

/// The items of the session as (key, status, quote, time), and how far it was read.
type Found = (Vec<(String, String, String, i64)>, Option<Marker>);

fn found(h: &Home) -> Found {
    let db = Db::open(&h.eye_home().join("eye.db")).unwrap();
    let rows = items::of_session(&db.conn, SESSION)
        .unwrap()
        .into_iter()
        .map(|i| (i.key, i.status.as_str().to_string(), i.quote, i.at))
        .collect();
    (rows, items::marker(&db.conn, SESSION).unwrap())
}

#[test]
fn the_decisions_and_questions_found_in_a_session_and_how_far_it_was_read_travel_in_a_pack() {
    let t = tempfile::tempdir().unwrap();
    let a = Home::new(t.path(), "a/Users/max");
    let dir = a.home.join(".claude/projects/-work-demo");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join(format!("{SESSION}.jsonl")), FIXTURE).unwrap();
    a.ok(&["scan"]);
    let db = Db::open(&a.eye_home().join("eye.db")).unwrap();
    let item = |kind, key: &str, status, at| Item {
        kind,
        key: key.into(),
        text: format!("text of {key}"),
        quote: format!("words of {key}"),
        status,
        at,
    };
    items::put(
        &db.conn,
        SESSION,
        &[
            item(Kind::Decision, "d1", Status::Accepted, 100),
            item(Kind::Decision, "d1~1", Status::Superseded, 50),
            item(Kind::Question, "q1", Status::Open, 200),
            item(Kind::Question, "q2", Status::Resolved, 150),
        ],
    )
    .unwrap();
    items::set_marker(
        &db.conn,
        SESSION,
        Marker {
            messages: 9,
            last_chars: 321,
            at: 77,
        },
    )
    .unwrap();
    drop(db);
    let here = found(&a);
    assert_eq!(here.0.len(), 4);

    let pack = a.eye(&["export", "--to", "-"]);
    assert!(pack.status.success(), "{}", text(&pack));
    let b = Home::new(t.path(), "b/Users/max");
    let done = b.piped(&["import", "-", "--yes"], &pack.stdout);
    assert!(done.status.success(), "{}", text(&done));
    assert_eq!(found(&b), here);
}
