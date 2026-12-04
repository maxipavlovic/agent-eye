use super::*;
use crate::config::Config;
use crate::ideas;
use crate::server::test_support::*;
use crate::util::{now_ms, DAY_MS};
use crate::worked::WorkEvent;

#[tokio::test]
async fn state_source_names_where_the_state_comes_from() {
    let e = env();
    add_session(&e.db, "cccccccc-1", "Written", None, 3, now_ms());
    add_session(&e.db, "cccccccc-2", "Recap only", None, 3, now_ms());
    e.db.conn
        .execute(
            "UPDATE session SET state_line=NULL, recap='Goal: x. Next: y.' WHERE id='cccccccc-2'",
            [],
        )
        .unwrap();
    add_session(&e.db, "cccccccc-3", "Nothing", None, 3, now_ms());
    e.db.conn
        .execute(
            "UPDATE session SET state_line=NULL WHERE id='cccccccc-3'",
            [],
        )
        .unwrap();
    for (id, source) in [
        ("cccccccc-1", "summary"),
        ("cccccccc-2", "recap"),
        ("cccccccc-3", "none"),
    ] {
        let (_, c) = call(&e, req("GET", &format!("/api/cards/{id}"), None)).await;
        assert_eq!(c["state_source"], source, "{id}");
    }
}

#[tokio::test]
async fn the_panel_lists_the_questions_the_agent_asked_and_the_board_card_does_not() {
    use crate::agents::{Asked, AskedStatus};
    let e = env();
    add_session(&e.db, "dddddddd-1", "Asked", Some("needs_you"), 3, now_ms());
    let ask = |key: &str, status, answers: &[&str], note: Option<&str>| Asked {
        key: key.into(),
        ts: 1_000,
        answered_at: (status != AskedStatus::Open).then_some(2_000),
        question: format!("Question {key}?"),
        header: String::new(),
        answers: answers.iter().map(|a| a.to_string()).collect(),
        note: note.map(String::from),
        status,
    };
    let items = [
        ask("t1:0", AskedStatus::Answered, &["One", "Two"], Some("why")),
        ask("t2:0", AskedStatus::Declined, &[], None),
        ask("t3:0", AskedStatus::Open, &[], None),
    ];
    crate::asked::store::record(&e.db.conn, "dddddddd-1", &items, true).unwrap();

    let (_, c) = call(&e, req("GET", "/api/cards/dddddddd-1", None)).await;
    let asked: Vec<&Value> = c["streams"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|s| s["kind"] == "asked")
        .collect();
    let said: Vec<(&str, &str, Option<&str>, i64)> = asked
        .iter()
        .map(|s| {
            (
                s["status"].as_str().unwrap(),
                s["pick"].as_str().unwrap(),
                s["note"].as_str(),
                s["at"].as_i64().unwrap(),
            )
        })
        .collect();
    assert_eq!(
        said,
        [
            ("answered", "One; Two", Some("why"), 2_000),
            ("declined", "turned down", None, 2_000),
            ("open", "no answer yet", None, 1_000),
        ]
    );
    assert_eq!(asked[0]["title"], "Question t1:0?");
    // the board's card carries topics only
    let (_, b) = call(&e, req("GET", "/api/board", None)).await;
    let card = &b["columns"][2]["cards"][0];
    assert_eq!(card["id"], "dddddddd-1");
    assert!(card["streams"].as_array().unwrap().is_empty());
}

/// What the pass would have stored for a session: two decisions (one reversed), a question
/// still open and one that is settled.
fn found(e: &Env, sid: &str, open: usize) {
    use crate::decisions::items::{put, Item, Kind, Status};
    let item = |kind, key: &str, status, at| Item {
        kind,
        key: key.into(),
        text: format!("text of {key}"),
        quote: format!("words of {key}"),
        status,
        at,
    };
    let mut rows = vec![
        item(Kind::Decision, "d1", Status::Accepted, 3_000),
        item(Kind::Decision, "d1~1", Status::Superseded, 1_000),
        item(Kind::Decision, "d2", Status::Deferred, 4_000),
        item(Kind::Question, "q0", Status::Resolved, 2_000),
    ];
    rows.extend((1..=open).map(|i| item(Kind::Question, &format!("q{i}"), Status::Open, 5_000)));
    put(&e.db.conn, sid, &rows).unwrap();
}

#[tokio::test]
async fn the_panel_lists_what_the_nightly_pass_found_and_the_board_card_does_not() {
    let e = env();
    add_session(&e.db, "eeeeeeee-1", "Read", Some("done"), 3, now_ms());
    found(&e, "eeeeeeee-1", 2);
    let (_, c) = call(&e, req("GET", "/api/cards/eeeeeeee-1", None)).await;
    let found: Vec<(String, String, String, String, i64)> = c["streams"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|s| s["kind"] == "decision" || s["kind"] == "question")
        .map(|s| {
            (
                s["kind"].as_str().unwrap().into(),
                s["title"].as_str().unwrap().into(),
                s["status"].as_str().unwrap().into(),
                s["detail"].as_str().unwrap().into(),
                s["at"].as_i64().unwrap(),
            )
        })
        .collect();
    // an earlier state of a reversed decision is kept in the database and not sent
    let want = |kind: &str, key: &str, status: &str, at: i64| {
        (
            kind.into(),
            format!("text of {key}"),
            status.into(),
            format!("words of {key}"),
            at,
        )
    };
    assert_eq!(
        found,
        [
            want("question", "q0", "resolved", 2_000),
            want("decision", "d1", "accepted", 3_000),
            want("question", "q1", "open", 5_000),
            want("decision", "d2", "deferred", 4_000),
            want("question", "q2", "open", 5_000),
        ]
    );
    let (_, b) = call(&e, req("GET", "/api/board", None)).await;
    let board = serde_json::to_string(&b).unwrap();
    assert!(
        !board.contains("words of d1") && !board.contains("text of q1"),
        "the board's card carries topics only"
    );
}

#[tokio::test]
async fn an_unanswered_question_of_the_agent_is_in_the_panel_once_and_counted_once() {
    use crate::agents::{Asked, AskedStatus};
    use crate::decisions::items::{put, Item, Kind, Status};
    let e = env();
    add_session(&e.db, "abababab-1", "Twice", Some("needs_you"), 3, now_ms());
    let asked = Asked {
        key: "t1:0".into(),
        ts: 1_000,
        answered_at: None,
        question: "How many retries before giving up?".into(),
        header: String::new(),
        answers: vec![],
        note: None,
        status: AskedStatus::Open,
    };
    crate::asked::store::record(&e.db.conn, "abababab-1", &[asked], true).unwrap();
    // the pass lists it as an open question too, beside one of its own
    let item = |key: &str, text: &str, quote: &str| Item {
        kind: Kind::Question,
        key: key.into(),
        text: text.into(),
        quote: quote.into(),
        status: Status::Open,
        at: 5_000,
    };
    let rows = [
        item(
            "q1",
            "How many retries before giving up?",
            "How many retries",
        ),
        item("q2", "Who rotates the signing key?", "who rotates the key"),
    ];
    put(&e.db.conn, "abababab-1", &rows).unwrap();

    let (_, c) = call(&e, req("GET", "/api/cards/abababab-1", None)).await;
    let titles = |kind: &str| -> Vec<String> {
        c["streams"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|s| s["kind"] == kind)
            .map(|s| s["title"].as_str().unwrap().to_string())
            .collect()
    };
    assert_eq!(titles("asked"), ["How many retries before giving up?"]);
    assert_eq!(titles("question"), ["Who rotates the signing key?"]);
    assert_eq!(c["open_questions"]["count"], 1);
    // once it is answered it is no open question, and the pass's copy of it is listed again
    // until the next read settles it
    let answered = Asked {
        key: "t1:0".into(),
        ts: 1_000,
        answered_at: Some(2_000),
        question: "How many retries before giving up?".into(),
        header: String::new(),
        answers: vec!["5".into()],
        note: None,
        status: AskedStatus::Answered,
    };
    crate::asked::store::record(&e.db.conn, "abababab-1", &[answered], false).unwrap();
    let (_, c) = call(&e, req("GET", "/api/cards/abababab-1", None)).await;
    assert_eq!(c["open_questions"]["count"], 2);
}

#[tokio::test]
async fn open_questions_are_the_reason_text_of_a_needs_you_card_and_move_nothing() {
    let e = env();
    // the same two open questions on a session that needs you and on one that does not
    add_session(&e.db, "ffffffff-1", "Needs", Some("needs_you"), 3, now_ms());
    add_session(&e.db, "ffffffff-2", "Done", Some("done"), 3, now_ms());
    add_session(
        &e.db,
        "ffffffff-3",
        "Needs, no questions",
        Some("needs_you"),
        3,
        now_ms(),
    );
    let column = |c: &Value| c["column"].as_str().unwrap().to_string();
    let (_, before) = call(&e, req("GET", "/api/cards/ffffffff-2", None)).await;
    found(&e, "ffffffff-1", 2);
    found(&e, "ffffffff-2", 2);
    let (_, one) = call(&e, req("GET", "/api/cards/ffffffff-1", None)).await;
    assert_eq!(column(&one), "needs_you");
    assert_eq!(
        one["open_questions"],
        json!({"count": 2, "text": "2 questions still open"})
    );
    let (_, two) = call(&e, req("GET", "/api/cards/ffffffff-2", None)).await;
    assert_eq!(
        column(&two),
        column(&before),
        "open questions put no card in Needs you"
    );
    assert_eq!(column(&two), "done");
    assert!(two.get("open_questions").is_none());
    let (_, three) = call(&e, req("GET", "/api/cards/ffffffff-3", None)).await;
    assert!(three.get("open_questions").is_none());
    // one question reads in the singular, and the board's card says it too
    e.db.conn
        .execute(
            "DELETE FROM stream WHERE session_id='ffffffff-1' AND key='q2'",
            [],
        )
        .unwrap();
    let (_, b) = call(&e, req("GET", "/api/board", None)).await;
    let card = b["columns"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|c| c["cards"].as_array().unwrap())
        .find(|c| c["id"] == "ffffffff-1")
        .unwrap();
    assert_eq!(card["open_questions"]["text"], "1 question still open");
    assert_eq!(b["columns"][2]["id"], "needs_you");
}

#[tokio::test]
async fn a_stopped_session_says_what_it_asks() {
    let e = env();
    add_session(&e.db, "bbbbbbbb-1", "Blocked", None, 3, now_ms());
    e.db.conn
        .execute(
            "UPDATE session SET live_status='waiting', waiting_since=1, waiting_note='answer: Which repo?',
             waiting_prompt=1, next_step='Sam: later' WHERE id='bbbbbbbb-1'",
            [],
        )
        .unwrap();
    let (_, c) = call(&e, req("GET", "/api/cards/bbbbbbbb-1", None)).await;
    assert_eq!(
        (c["next"].as_str(), c["blocked"].as_bool()),
        (Some("You: answer: Which repo?"), Some(true))
    );
    // a finished reply that asks something waits on you without blocking
    e.db.conn
        .execute(
            "UPDATE session SET waiting_prompt=0 WHERE id='bbbbbbbb-1'",
            [],
        )
        .unwrap();
    let (_, c) = call(&e, req("GET", "/api/cards/bbbbbbbb-1", None)).await;
    assert_eq!(
        (c["next"].as_str(), c["blocked"].as_bool()),
        (Some("You: answer: Which repo?"), Some(false))
    );
    e.db.conn
        .execute(
            "UPDATE session SET live_status='busy' WHERE id='bbbbbbbb-1'",
            [],
        )
        .unwrap();
    let (_, c) = call(&e, req("GET", "/api/cards/bbbbbbbb-1", None)).await;
    assert_eq!(
        (c["next"].as_str(), c["blocked"].as_bool()),
        (Some("Sam: later"), Some(false))
    );
}

#[tokio::test]
async fn the_configured_user_name_shows_as_you() {
    let cfg = Config::parse("[user]\nname = \"Sam\"").unwrap();
    let e = env_cfg(cfg);
    add_session(&e.db, "cccccccc-1", "Named", Some("paused"), 3, now_ms());
    e.db.conn
        .execute(
            "UPDATE session SET next_step='Sam: review the PR' WHERE id='cccccccc-1'",
            [],
        )
        .unwrap();
    let (_, c) = call(&e, req("GET", "/api/cards/cccccccc-1", None)).await;
    assert_eq!(c["next"], "You: review the PR");
    e.db.conn
        .execute(
            "UPDATE session SET next_step='Claude: fix it' WHERE id='cccccccc-1'",
            [],
        )
        .unwrap();
    let (_, c) = call(&e, req("GET", "/api/cards/cccccccc-1", None)).await;
    assert_eq!(c["next"], "Claude: fix it");
}

#[tokio::test]
async fn cards_carry_tokens_or_null() {
    let e = env();
    add_session(&e.db, "aaaaaaaa-1", "t", Some("paused"), 1, now_ms());
    add_session(&e.db, "bbbbbbbb-2", "u", Some("paused"), 1, now_ms());
    ideas::add(
        &e.db,
        &ideas::NewIdea {
            title: "i",
            notes: Some("n"),
            folder: Some("/tmp"),
            ..Default::default()
        },
    )
    .unwrap();
    e.db.conn
        .execute(
            "UPDATE session SET tok_in=1000, tok_out=200, tok_cw=30, tok_cr=4, tok_sub=500 WHERE id='aaaaaaaa-1'",
            [],
        )
        .unwrap();
    let want = json!({"input":1000,"output":200,"cache_write":30,"cache_read":4,"total":1734,"subagents_total":500});
    let (_, c) = call(&e, req("GET", "/api/cards/aaaaaaaa-1", None)).await;
    assert_eq!(c["tokens"], want);
    let (_, c) = call(&e, req("GET", "/api/cards/bbbbbbbb-2", None)).await;
    assert!(c["tokens"].is_null());
    let (_, b) = call(&e, req("GET", "/api/board", None)).await;
    let cards: Vec<&Value> = b["columns"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|c| c["cards"].as_array().unwrap())
        .collect();
    assert_eq!(cards.len(), 3);
    for c in cards {
        assert!(c.get("tokens").is_some(), "{c}");
        assert_eq!(c["tokens"] == want, c["id"] == "aaaaaaaa-1");
    }
}

#[tokio::test]
async fn the_detail_card_has_the_days_worked_when_they_are_counted() {
    let e = env();
    add_session(&e.db, "aaaaaaaa-1", "Counted", None, 3, now_ms());
    add_session(&e.db, "bbbbbbbb-2", "Not yet", None, 3, now_ms());
    let noon = 1_790_000_000_000 / DAY_MS * DAY_MS + 12 * 3_600_000;
    let events = [
        WorkEvent {
            ts: noon,
            prompt: true,
        },
        WorkEvent {
            ts: noon + 600_000,
            prompt: false,
        },
    ];
    crate::worked::store::record(&e.db.conn, "aaaaaaaa-1", &events, true).unwrap();
    let (_, c) = call(&e, req("GET", "/api/cards/aaaaaaaa-1", None)).await;
    let w = &c["worked"];
    assert_eq!(w["active_ms"], 600_000);
    assert_eq!(
        (w["days_count"].clone(), w["span_days"].clone()),
        (json!(1), json!(1))
    );
    assert_eq!(w["days"][0]["prompts"], 1);
    assert_eq!(w["last_at"], noon + 600_000);
    assert_eq!(w["more_days"], 0);
    let (_, c) = call(&e, req("GET", "/api/cards/bbbbbbbb-2", None)).await;
    assert!(c["worked"].is_null());
    let (_, b) = call(&e, req("GET", "/api/board", None)).await;
    assert!(b["columns"][0]["cards"]
        .as_array()
        .unwrap()
        .iter()
        .all(|c| c.get("worked").is_none()));
}
