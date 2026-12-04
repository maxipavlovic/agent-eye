use super::*;
use crate::db::Db;
use serde_json::json;

fn said(text: &str, status: Option<Status>, quote: &str) -> Said {
    Said {
        text: text.into(),
        status,
        quote: quote.into(),
    }
}

fn decision(text: &str, status: Status, quote: &str) -> Said {
    said(text, Some(status), quote)
}

fn question(text: &str, quote: &str) -> Said {
    said(text, None, quote)
}

fn answer(decisions: Vec<Said>, questions: Vec<Said>) -> Answer {
    Answer {
        decisions,
        questions,
    }
}

const AS_OF: i64 = 1_000;

/// What `merge` writes, given what is stored, a read that finds the quotes at the times in `found`.
fn read(stored: &[Item], a: &Answer, found: &[(&str, i64)]) -> Vec<Item> {
    let said_at = |q: &str| found.iter().find(|(f, _)| *f == q).map(|(_, t)| *t);
    merge(
        stored,
        a,
        &Dates {
            said_at: &said_at,
            as_of: AS_OF,
        },
    )
}

/// One read the way the pass does it: merge into what the session holds, write, and read back
/// everything the session holds.
fn step(db: &Db, a: &Answer, found: &[(&str, i64)]) -> Vec<Item> {
    let stored = of_session(&db.conn, "s").unwrap();
    put(&db.conn, "s", &read(&stored, a, found)).unwrap();
    of_session(&db.conn, "s").unwrap()
}

#[test]
fn what_is_found_gets_keys_dates_and_its_quote() {
    let a = answer(
        vec![
            decision(
                "Keep tokens in the OS keychain",
                Status::Accepted,
                "go with the keychain",
            ),
            decision("Single sign-on", Status::Deferred, "later"),
        ],
        vec![question("Who rotates the signing key?", "who rotates")],
    );
    let rows = read(&[], &a, &[("go with the keychain", 500)]);
    let line = |i: &Item| (i.key.clone(), i.status, i.at);
    assert_eq!(
        rows.iter().map(line).collect::<Vec<_>>(),
        [
            ("d1".to_string(), Status::Accepted, 500),
            // a quote that is not in what was read: dated by the end of it
            ("d2".to_string(), Status::Deferred, AS_OF),
            ("q1".to_string(), Status::Open, AS_OF),
        ]
    );
    assert_eq!(rows[0].quote, "go with the keychain");
}

#[test]
fn an_item_listed_again_keeps_its_key_and_is_not_written_again() {
    let db = Db::open_memory().unwrap();
    let a = answer(
        vec![decision(
            "Drop the password fallback",
            Status::Accepted,
            "drop the fallback entirely",
        )],
        vec![],
    );
    let stored = step(&db, &a, &[("drop the fallback entirely", 400)]);
    // the same words: nothing to write
    assert!(read(&stored, &a, &[]).is_empty());
    // the same quote in other words: the text follows, the key and the date stay
    let again = answer(
        vec![decision(
            "No password fallback",
            Status::Accepted,
            "Drop the fallback, entirely!",
        )],
        vec![],
    );
    let rows = read(&stored, &again, &[("Drop the fallback, entirely!", 900)]);
    assert_eq!(rows.len(), 1);
    assert_eq!((rows[0].key.as_str(), rows[0].at), ("d1", 400));
    assert_eq!(rows[0].text, "No password fallback");
    put(&db.conn, "s", &rows).unwrap();
    assert_eq!(of_session(&db.conn, "s").unwrap().len(), 1);
}

#[test]
fn a_decision_a_later_read_does_not_list_keeps_its_status() {
    let db = Db::open_memory().unwrap();
    let first = answer(
        vec![
            decision("Use Postgres", Status::Accepted, "postgres"),
            decision("No Spot instances", Status::Accepted, "no spot"),
        ],
        vec![],
    );
    let stored = step(&db, &first, &[]);
    let later = answer(
        vec![decision("Use Postgres", Status::Accepted, "postgres")],
        vec![],
    );
    assert!(
        read(&stored, &later, &[]).is_empty(),
        "nothing is written for what is not listed"
    );
    let after: Vec<_> = stored.iter().map(|i| (i.text.as_str(), i.status)).collect();
    assert_eq!(
        after,
        [
            ("Use Postgres", Status::Accepted),
            ("No Spot instances", Status::Accepted)
        ]
    );
}

#[test]
fn a_question_a_later_read_no_longer_lists_is_resolved_and_kept() {
    let db = Db::open_memory().unwrap();
    let first = answer(
        vec![],
        vec![
            question("Who rotates the key?", "who"),
            question("Rename it?", "rename"),
        ],
    );
    step(&db, &first, &[]);
    let later = answer(vec![], vec![question("Rename it?", "rename")]);
    let stored = step(&db, &later, &[]);
    let state = |text: &str| stored.iter().find(|i| i.text == text).unwrap().status;
    assert_eq!(state("Who rotates the key?"), Status::Resolved);
    assert_eq!(state("Rename it?"), Status::Open);
    // a question listed again later is open again, under the same key
    let back = answer(vec![], vec![question("Who rotates the key?", "who")]);
    let rows = read(&stored, &back, &[]);
    assert!(rows
        .iter()
        .any(|i| i.key == "q1" && i.status == Status::Open));
}

#[test]
fn a_reversed_decision_shows_its_final_state_and_the_earlier_one_stays_marked() {
    let db = Db::open_memory().unwrap();
    let first = answer(
        vec![decision(
            "Make params required",
            Status::Accepted,
            "required",
        )],
        vec![],
    );
    step(&db, &first, &[("required", 100)]);
    let reversed = answer(
        vec![decision(
            "Make params required",
            Status::Rejected,
            "required",
        )],
        vec![],
    );
    let stored = step(&db, &reversed, &[("required", 700)]);
    let rows: Vec<_> = stored
        .iter()
        .map(|i| (i.key.as_str(), i.status, i.at))
        .collect();
    assert_eq!(
        rows,
        [
            ("d1", Status::Rejected, 700),
            ("d1~1", Status::Superseded, 100),
        ]
    );
    assert!(stored.iter().filter(|i| i.is_current()).count() == 1);
    // and it changes its mind again: a second earlier state, never deleted
    let third = answer(
        vec![decision(
            "Make params required",
            Status::Accepted,
            "required",
        )],
        vec![],
    );
    let stored = step(&db, &third, &[("required", 900)]);
    let keys: Vec<_> = stored.iter().map(|i| i.key.as_str()).collect();
    assert_eq!(keys, ["d1", "d1~1", "d1~2"]);
    assert_eq!(stored[0].status, Status::Accepted);
    // new items go on after the numbers taken, earlier states included
    let more = answer(
        vec![decision("Ship Friday", Status::Accepted, "friday")],
        vec![],
    );
    assert_eq!(read(&stored, &more, &[])[0].key, "d2");
}

#[test]
fn an_item_listed_twice_in_one_answer_is_one_item() {
    let a = answer(
        vec![
            decision("Use Postgres", Status::Accepted, "a"),
            decision("use postgres!", Status::Accepted, "b"),
        ],
        vec![question("Who?", "x"), question("who", "y")],
    );
    let rows = read(&[], &a, &[]);
    assert_eq!(
        rows.iter().map(|i| i.key.as_str()).collect::<Vec<_>>(),
        ["d1", "q1"]
    );
}

#[test]
fn the_answer_is_read_to_the_schema_and_what_is_not_an_item_is_left_out() {
    let a = Answer::parse(&json!({
        "decisions": [
            {"text": "  Use   Postgres ", "status": "accepted", "quote": "yes\nplease"},
            {"text": "No status", "quote": "q"},
            {"text": "Odd status", "status": "maybe", "quote": "q"},
            {"text": "A question as a decision", "status": "open", "quote": "q"},
            {"text": "  ", "status": "accepted", "quote": "q"},
        ],
        "open_questions": [{"text": "Who rotates the key?", "quote": "who"}, {"quote": "no text"}],
    }))
    .unwrap();
    assert_eq!(
        a.decisions,
        [decision("Use Postgres", Status::Accepted, "yes please")]
    );
    assert_eq!(a.questions, [question("Who rotates the key?", "who")]);
    // an answer with neither list is no answer
    for bad in [
        json!({}),
        json!({"decisions": []}),
        json!({"open_questions": []}),
        json!("x"),
    ] {
        assert!(Answer::parse(&bad).is_err(), "{bad}");
    }
    // a long text is cut to what is stored
    let long = "w ".repeat(300);
    let a =
        Answer::parse(&json!({"decisions": [], "open_questions": [{"text": long, "quote": long}]}))
            .unwrap();
    assert_eq!(a.questions[0].text.chars().count(), TEXT_CAP);
}

#[test]
fn the_model_is_given_the_decisions_that_stand_and_the_questions_still_open() {
    let item = |key: &str, text: &str, status: Status| Item {
        kind: status.kind(),
        key: key.into(),
        text: text.into(),
        quote: format!("q-{text}"),
        status,
        at: 0,
    };
    let stored = [
        item("d1", "Rejected one", Status::Rejected),
        item("d1~1", "Earlier state", Status::Superseded),
        item("d2", "Accepted one", Status::Accepted),
        item("q1", "Open one", Status::Open),
        item("q2", "Settled one", Status::Resolved),
    ];
    assert_eq!(
        previous(&stored),
        json!({
            "decisions": [
                {"text": "Rejected one", "status": "rejected", "quote": "q-Rejected one"},
                {"text": "Accepted one", "status": "accepted", "quote": "q-Accepted one"},
            ],
            "open_questions": [{"text": "Open one", "quote": "q-Open one"}],
        })
    );
}

#[test]
fn rows_of_another_kind_or_an_unknown_status_are_not_items() {
    let db = Db::open_memory().unwrap();
    for (kind, key, status) in [
        ("decision", "d1", "accepted"),
        ("decision", "d2", "someday"),
        ("question", "q1", "accepted"),
        ("topic", "t1", "active"),
        ("question", "q2", "open"),
    ] {
        db.conn
            .execute(
                "INSERT INTO stream(session_id, kind, key, title, status) VALUES('s',?1,?2,'x',?3)",
                params![kind, key, status],
            )
            .unwrap();
    }
    let keys: Vec<String> = of_session(&db.conn, "s")
        .unwrap()
        .into_iter()
        .map(|i| i.key)
        .collect();
    assert_eq!(keys, ["d1", "q2"]);
    assert_eq!(all(&db.conn).unwrap().len(), 2);
}

#[test]
fn the_marker_is_kept_per_session_and_replaced() {
    let db = Db::open_memory().unwrap();
    assert_eq!(marker(&db.conn, "s").unwrap(), None);
    set_marker(
        &db.conn,
        "s",
        Marker {
            messages: 12,
            last_chars: 345,
            at: 5,
        },
    )
    .unwrap();
    set_marker(
        &db.conn,
        "other",
        Marker {
            messages: 1,
            last_chars: 7,
            at: 1,
        },
    )
    .unwrap();
    set_marker(
        &db.conn,
        "s",
        Marker {
            messages: 20,
            last_chars: 9,
            at: 0,
        },
    )
    .unwrap();
    assert_eq!(
        marker(&db.conn, "s").unwrap(),
        Some(Marker {
            messages: 20,
            last_chars: 9,
            at: 0
        })
    );
    assert_eq!(marker(&db.conn, "other").unwrap().unwrap().messages, 1);
}

#[test]
fn words_come_before_a_quote_and_a_short_quote_never_makes_two_items_one() {
    let db = Db::open_memory().unwrap();
    // two decisions the user agreed to with the same "yes", and two with the same long words
    let first = answer(
        vec![
            decision("Use Postgres", Status::Accepted, "yes"),
            decision("Ship on Friday", Status::Accepted, "yes"),
            decision(
                "Keep the audit trail",
                Status::Accepted,
                "keep it for thirty days please",
            ),
        ],
        vec![],
    );
    step(&db, &first, &[]);
    // a later read lists them in another order: each is still its own item
    let later = answer(
        vec![
            decision("Ship on Friday", Status::Accepted, "yes"),
            decision("Use Postgres", Status::Accepted, "yes"),
            decision(
                "Audit trail for 30 days",
                Status::Accepted,
                "Keep it for thirty days, please",
            ),
        ],
        vec![],
    );
    let stored = step(&db, &later, &[]);
    let by_key: Vec<(&str, &str)> = stored
        .iter()
        .map(|i| (i.key.as_str(), i.text.as_str()))
        .collect();
    assert_eq!(
        by_key,
        [
            ("d1", "Use Postgres"),
            ("d2", "Ship on Friday"),
            ("d3", "Audit trail for 30 days")
        ],
        "a long quote follows its item and a short one does not"
    );
}
