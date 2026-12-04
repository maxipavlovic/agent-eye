use super::*;
use crate::agents::AskedStatus;
use crate::decisions::items::{Kind, Status};

const NOW: i64 = 1795003200000; // noon UTC on 18 Nov 2026
const DAY: i64 = 86_400_000;

fn item(key: &str, text: &str, status: Status, days_ago: i64) -> Item {
    Item {
        kind: status.kind(),
        key: key.into(),
        text: text.into(),
        quote: format!("quote of {key}"),
        status,
        at: NOW - days_ago * DAY,
    }
}

fn some() -> Vec<Item> {
    vec![
        item("d1", "Drop the password fallback", Status::Accepted, 2),
        item("d1~1", "Keep the password fallback", Status::Superseded, 5),
        item("d2", "Single sign-on for teams", Status::Deferred, 3),
        item("d3", "Make params required", Status::Rejected, 1),
        item("q1", "Who rotates the signing key?", Status::Open, 1),
        item("q2", "Rename the module?", Status::Resolved, 4),
        item("q3", "Which region?", Status::Open, 3),
    ]
}

#[test]
fn what_stands_is_listed_newest_first_and_an_earlier_state_or_a_settled_question_is_not() {
    let all = some();
    let keys = |v: Vec<&Item>| v.iter().map(|i| i.key.clone()).collect::<Vec<_>>();
    assert_eq!(keys(decided(&all)), ["d3", "d1", "d2"]);
    assert_eq!(keys(open(&all, &[])), ["q1", "q3"]);
    assert!(decided(&[]).is_empty() && open(&[], &[]).is_empty());
    assert!(all
        .iter()
        .all(|i| i.kind == Kind::Decision || i.kind == Kind::Question));
}

#[test]
fn eye_show_lists_the_decisions_and_the_questions_that_were_open_with_their_dates() {
    assert_eq!(
        lines(&some(), &[], NOW),
        [
            "decided:  3 decisions",
            "  17 Nov  rejected  Make params required",
            "  16 Nov  accepted  Drop the password fallback",
            "  15 Nov  deferred  Single sign-on for teams",
            "open:     2 questions",
            "  open as of 17 Nov  Who rotates the signing key?",
            "  open as of 15 Nov  Which region?",
        ]
    );
    assert_eq!(
        lines(&[item("q1", "Who?", Status::Open, 0)], &[], NOW),
        ["open:     1 question", "  open as of 18 Nov  Who?"]
    );
    assert!(lines(&[], &[], NOW).is_empty());
    // a text with a control character cannot reach the terminal
    let lines = lines(
        &[item("d1", "bad \u{1b}[2J text", Status::Accepted, 0)],
        &[],
        NOW,
    );
    assert!(!lines.join("").contains('\u{1b}'));
}

#[test]
fn the_reason_on_a_card_says_how_many_questions_are_still_open() {
    assert_eq!(open_text(1), "1 question still open");
    assert_eq!(open_text(2), "2 questions still open");
}

fn asked(key: &str, question: &str, status: AskedStatus) -> Stored {
    Stored {
        session_id: "s".into(),
        key: key.into(),
        question: question.into(),
        answer: String::new(),
        note: None,
        status,
        at: NOW,
    }
}

/// An open question the pass found, with the words it rests on.
fn found(text: &str, quote: &str) -> Item {
    Item {
        quote: quote.into(),
        ..item("q9", text, Status::Open, 0)
    }
}

#[test]
fn a_question_the_agent_asked_and_nobody_answered_is_shown_once_as_the_question_it_was_asked_as() {
    let open = asked(
        "t1:0",
        "How many retries before giving up?",
        AskedStatus::Open,
    );
    let repeats = |i: &Item| repeats_asked(i, std::slice::from_ref(&open));
    // the pass's own words, or its quote taken from the question, or its quote holding the question
    assert!(repeats(&found("how many retries before giving up", "x")));
    assert!(repeats(&found("Retries?", "many retries before giving up")));
    assert!(repeats(&found(
        "Retries?",
        "How many retries before giving up? (3, 5, 10)"
    )));
    // another question, a quote that is too short to say anything, a quote of other words
    assert!(!repeats(&found(
        "Who rotates the signing key?",
        "who rotates"
    )));
    assert!(!repeats(&found("Retries?", "retries")));
    assert!(!repeats(&found(
        "Retries?",
        "How should the retries be logged afterwards"
    )));
    // only a question that is still open stands for one the pass lists as open
    let answered = asked(
        "t1:0",
        "How many retries before giving up?",
        AskedStatus::Answered,
    );
    assert!(!repeats_asked(
        &found("how many retries before giving up", "x"),
        &[answered]
    ));
    // and what is no open question never repeats one
    let decision = item(
        "d1",
        "How many retries before giving up",
        Status::Accepted,
        0,
    );
    assert!(!repeats_asked(&decision, &[open]));
}

#[test]
fn eye_show_and_the_open_list_leave_out_the_question_the_agents_list_already_has() {
    let all = vec![
        found(
            "How many retries before giving up?",
            "How many retries before giving up?",
        ),
        item("q1", "Who rotates the signing key?", Status::Open, 1),
    ];
    let open_ones = [asked(
        "t1:0",
        "How many retries before giving up?",
        AskedStatus::Open,
    )];
    assert_eq!(
        lines(&all, &open_ones, NOW),
        [
            "open:     1 question",
            "  open as of 17 Nov  Who rotates the signing key?"
        ]
    );
    assert_eq!(open(&all, &open_ones).len(), 1);
    assert_eq!(open(&all, &[]).len(), 2);
}
