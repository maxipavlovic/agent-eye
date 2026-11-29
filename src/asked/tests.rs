use super::store::{self, record};
use super::*;
use crate::agents::Asked;
use crate::db::Db;

fn asked(key: &str, status: AskedStatus, answers: &[&str], note: Option<&str>) -> Asked {
    Asked {
        key: key.into(),
        ts: 1_000,
        answered_at: (status != AskedStatus::Open).then_some(2_000),
        question: "Which one?".into(),
        header: "Pick".into(),
        answers: answers.iter().map(|a| a.to_string()).collect(),
        note: note.map(String::from),
        status,
    }
}

fn db() -> Db {
    let db = Db::open_memory().unwrap();
    db.conn
        .execute("INSERT INTO session(id, agent) VALUES('s1','claude')", [])
        .unwrap();
    db
}

fn stored(db: &Db) -> Vec<Stored> {
    store::of_session(&db.conn, "s1").unwrap()
}

#[test]
fn a_question_is_stored_with_its_picks_on_one_line_and_its_note_on_a_second() {
    let db = db();
    let a = asked(
        "t1:0",
        AskedStatus::Answered,
        &["One", "Two\n  words"],
        Some("because\n  of this"),
    );
    record(&db.conn, "s1", &[a], false).unwrap();
    let q = &stored(&db)[0];
    assert_eq!(
        (q.question.as_str(), q.answer.as_str()),
        ("Which one?", "One; Two words")
    );
    assert_eq!(q.note.as_deref(), Some("because of this"));
    assert_eq!((q.status, q.at), (AskedStatus::Answered, 2_000));
    assert_eq!(q.text(), "Which one? One; Two words because of this");
}

#[test]
fn a_turned_down_question_keeps_the_note_and_has_no_answer() {
    let db = db();
    record(
        &db.conn,
        "s1",
        &[asked("t1:0", AskedStatus::Declined, &[], Some("not now"))],
        false,
    )
    .unwrap();
    let q = &stored(&db)[0];
    assert_eq!(
        (q.answer.as_str(), q.note.as_deref()),
        ("", Some("not now"))
    );
}

#[test]
fn a_long_question_and_a_long_answer_are_cut_and_the_whole_row_stays_in_its_caps() {
    let db = db();
    let mut a = asked(
        "t1:0",
        AskedStatus::Answered,
        &[&"é".repeat(500)],
        Some(&"n".repeat(500)),
    );
    a.question = "q ".repeat(300);
    record(&db.conn, "s1", &[a], false).unwrap();
    let q = &stored(&db)[0];
    assert!(q.question.chars().count() <= 200);
    let detail: String = db
        .conn
        .query_row("SELECT detail FROM stream WHERE kind='asked'", [], |r| {
            r.get(0)
        })
        .unwrap();
    assert!(detail.chars().count() <= 300, "{}", detail.chars().count());
    assert_eq!(q.answer.chars().count(), 240);
    assert!(q.note.as_deref().is_some_and(|n| !n.is_empty()));
}

#[test]
fn an_open_question_never_takes_the_place_of_a_settled_one_and_a_settled_one_takes_an_open_one() {
    let db = db();
    let open = asked("t1:0", AskedStatus::Open, &[], None);
    let done = asked("t1:0", AskedStatus::Answered, &["One"], None);
    record(&db.conn, "s1", std::slice::from_ref(&open), false).unwrap();
    assert_eq!(stored(&db)[0].status, AskedStatus::Open);
    assert_eq!(
        stored(&db)[0].at,
        1_000,
        "an open question is dated by when it was asked"
    );
    record(&db.conn, "s1", std::slice::from_ref(&done), false).unwrap();
    record(&db.conn, "s1", &[open], false).unwrap();
    record(&db.conn, "s1", &[done], false).unwrap();
    let rows = stored(&db);
    assert_eq!(rows.len(), 1);
    assert_eq!(
        (rows[0].status, rows[0].answer.as_str()),
        (AskedStatus::Answered, "One")
    );
}

#[test]
fn a_read_of_the_whole_session_replaces_the_rows_and_marks_the_session_read() {
    let db = db();
    record(
        &db.conn,
        "s1",
        &[asked("t1:0", AskedStatus::Open, &[], None)],
        false,
    )
    .unwrap();
    assert!(!store::is_seen(&db.conn, "s1").unwrap());
    record(
        &db.conn,
        "s1",
        &[asked("t2:0", AskedStatus::Open, &[], None)],
        true,
    )
    .unwrap();
    let keys: Vec<String> = stored(&db).into_iter().map(|q| q.key).collect();
    assert_eq!(keys, ["t2:0"]);
    assert!(store::is_seen(&db.conn, "s1").unwrap());
    // a read that goes on adds to them and leaves the marker alone
    record(
        &db.conn,
        "s1",
        &[asked("t3:0", AskedStatus::Open, &[], None)],
        false,
    )
    .unwrap();
    assert_eq!(stored(&db).len(), 2);
}

#[test]
fn the_questions_come_in_the_order_they_were_asked_whatever_the_order_they_were_stored() {
    let db = db();
    let mut late = asked("t9:0", AskedStatus::Open, &[], None);
    late.ts = 9_000;
    let mut early = asked("t1:1", AskedStatus::Open, &[], None);
    early.ts = 1_000;
    let mut first = asked("t1:0", AskedStatus::Open, &[], None);
    first.ts = 1_000;
    record(&db.conn, "s1", &[late, early, first], false).unwrap();
    let keys: Vec<String> = stored(&db).into_iter().map(|q| q.key).collect();
    assert_eq!(keys, ["t1:0", "t1:1", "t9:0"]);
}

#[test]
fn a_row_of_another_kind_or_with_an_unknown_status_is_no_question() {
    let s = |kind: &str, status: &str| crate::model::Stream {
        id: 1,
        session_id: "s1".into(),
        kind: kind.into(),
        key: "k".into(),
        title: Some("q".into()),
        status: Some(status.into()),
        detail: None,
        link: None,
        sort: None,
        updated_at: Some(5),
    };
    assert!(Stored::of(&s("topic", "answered")).is_none());
    assert!(Stored::of(&s("asked", "maybe")).is_none());
    assert_eq!(Stored::of(&s("asked", "open")).unwrap().at, 5);
}

#[test]
fn eye_show_lists_the_questions_newest_first_with_what_each_came_to() {
    let db = db();
    // noon UTC on 2 Jan 1970: the same day in nearly every zone
    const NOON: i64 = 129_600_000;
    let mut early = asked("t1:0", AskedStatus::Answered, &["One"], Some("why"));
    early.question = "First?".into();
    early.answered_at = Some(NOON);
    let mut late = asked("t2:0", AskedStatus::Declined, &[], None);
    late.question = "Second?".into();
    late.ts = NOON + 5_000;
    late.answered_at = Some(NOON + 6_000);
    let mut open = asked("t3:0", AskedStatus::Open, &[], None);
    open.question = "Third?".into();
    open.ts = NOON + 7_000;
    record(&db.conn, "s1", &[early, late, open], false).unwrap();
    let lines = lines(&stored(&db), NOON + 100_000);
    assert_eq!(
        lines[0],
        "asked:    3 questions: 1 answered, 1 turned down, 1 open"
    );
    assert!(lines[1].ends_with("Third? → no answer yet"), "{lines:?}");
    assert!(lines[2].ends_with("Second? → turned down"), "{lines:?}");
    assert!(lines[3].ends_with("First? → One (note: why)"), "{lines:?}");
    assert!(
        lines.iter().skip(1).all(|l| l.starts_with("  2 Jan")),
        "{lines:?}"
    );
    // none asked: nothing to say
    assert!(super::lines(&[], 0).is_empty());
    let one = lines_of_one();
    assert_eq!(one[0], "asked:    1 question: 1 open");
}

fn lines_of_one() -> Vec<String> {
    let db = db();
    record(
        &db.conn,
        "s1",
        &[asked("t1:0", AskedStatus::Open, &[], None)],
        false,
    )
    .unwrap();
    lines(&stored(&db), 0)
}
