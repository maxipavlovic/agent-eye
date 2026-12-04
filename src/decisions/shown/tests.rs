use super::*;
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
    assert_eq!(keys(open(&all)), ["q1", "q3"]);
    assert!(decided(&[]).is_empty() && open(&[]).is_empty());
    assert!(all
        .iter()
        .all(|i| i.kind == Kind::Decision || i.kind == Kind::Question));
}

#[test]
fn eye_show_lists_the_decisions_and_the_questions_that_were_open_with_their_dates() {
    assert_eq!(
        lines(&some(), NOW),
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
        lines(&[item("q1", "Who?", Status::Open, 0)], NOW),
        ["open:     1 question", "  open as of 18 Nov  Who?"]
    );
    assert!(lines(&[], NOW).is_empty());
    // a text with a control character cannot reach the terminal
    let lines = lines(
        &[item("d1", "bad \u{1b}[2J text", Status::Accepted, 0)],
        NOW,
    );
    assert!(!lines.join("").contains('\u{1b}'));
}

#[test]
fn the_reason_on_a_card_says_how_many_questions_are_still_open() {
    assert_eq!(open_text(1), "1 question still open");
    assert_eq!(open_text(2), "2 questions still open");
}
