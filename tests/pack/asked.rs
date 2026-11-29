use super::*;

/// One session of every shape of question (see `tests/asked.rs`).
const FIXTURE: &str = include_str!("../fixtures/claude-asked.jsonl");
const ASKED: &str = "ffffffff-0000-4000-8000-000000000006";

fn questions(h: &Home) -> Vec<(String, String)> {
    let db = Db::open(&h.eye_home().join("eye.db")).unwrap();
    let mut st = db
        .conn
        .prepare(
            "SELECT key, status FROM stream WHERE kind='asked' AND session_id=?1 ORDER BY sort, key",
        )
        .unwrap();
    let rows = st
        .query_map([ASKED], |r| Ok((r.get(0)?, r.get(1)?)))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap();
    rows
}

#[test]
fn the_questions_of_a_session_travel_in_a_pack() {
    let t = tempfile::tempdir().unwrap();
    let a = Home::new(t.path(), "a/Users/max");
    let dir = a.home.join(".claude/projects/-work-demo");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join(format!("{ASKED}.jsonl")), FIXTURE).unwrap();
    a.ok(&["scan"]);
    let here = questions(&a);
    assert_eq!(here.len(), 7);

    let pack = a.eye(&["export", "--to", "-"]);
    assert!(pack.status.success(), "{}", text(&pack));
    let b = Home::new(t.path(), "b/Users/max");
    let done = b.piped(&["import", "-", "--yes"], &pack.stdout);
    assert!(done.status.success(), "{}", text(&done));
    assert_eq!(questions(&b), here);
}
