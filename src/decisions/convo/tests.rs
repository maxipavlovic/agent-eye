use super::*;
use crate::agents::{Asked, AskedStatus};

fn user(text: &str, ts: i64) -> Message {
    Message::new("user", text, Some(ts), 0)
}

fn agent(text: &str, ts: i64, tools: u32) -> Message {
    Message::new("assistant", text, Some(ts), tools)
}

fn call(key: &str, ts: i64, question: &str, answer: Option<&str>, note: Option<&str>) -> Asked {
    Asked {
        key: key.into(),
        ts,
        answered_at: answer.map(|_| ts + 1),
        question: question.into(),
        header: String::new(),
        answers: answer.map(String::from).into_iter().collect(),
        note: note.map(String::from),
        status: if answer.is_some() {
            AskedStatus::Answered
        } else {
            AskedStatus::Open
        },
    }
}

fn texts(turns: &[Turn]) -> Vec<(Who, &str)> {
    turns.iter().map(|t| (t.who, t.text.as_str())).collect()
}

#[test]
fn what_you_typed_and_what_the_agent_wrote_is_all_there_is() {
    let messages = [
        user("fix the login", 10),
        // a turn of tool calls with no words is nothing to read
        agent("", 11, 4),
        agent("Done. Want me to add a test?", 12, 2),
        user("yes", 13),
    ];
    let turns = conversation(&messages, &[]);
    assert_eq!(
        texts(&turns),
        [
            (Who::User, "fix the login"),
            (Who::Agent, "Done. Want me to add a test?"),
            (Who::User, "yes"),
        ]
    );
    assert_eq!(turns[1].ts, Some(12));
}

#[test]
fn one_agent_turn_after_another_is_one_reply() {
    let messages = [agent("first", 1, 0), agent("second", 2, 0), user("ok", 3)];
    let turns = conversation(&messages, &[]);
    assert_eq!(
        texts(&turns),
        [(Who::Agent, "first\nsecond"), (Who::User, "ok")]
    );
    assert_eq!(turns[0].ts, Some(2));
}

#[test]
fn a_long_reply_keeps_its_first_and_last_half_and_a_short_one_is_whole() {
    let long = format!("{}{}", "a".repeat(1_000), "z".repeat(1_000));
    let turns = conversation(&[agent(&long, 1, 0), agent("short", 2, 0)], &[]);
    let head = "a".repeat(750);
    let tail = "z".repeat(750);
    assert_eq!(turns[0].text, format!("{head}\n[…]\n{tail}\nshort"));
    // what you typed is never cut
    let said = "u".repeat(3_000);
    assert_eq!(conversation(&[user(&said, 1)], &[])[0].text, said);
}

#[test]
fn a_session_too_long_to_read_whole_has_its_replies_cut_shorter() {
    // 600 messages of 1,500 characters each pass the whole-session limit; the cap drops to 600
    let messages: Vec<Message> = (0..400)
        .flat_map(|i| {
            [
                user(&"q".repeat(900), i * 2),
                agent(&"r".repeat(1_500), i * 2 + 1, 0),
            ]
        })
        .collect();
    let whole = build(&messages, &[], AGENT_CAP);
    assert!(rendered_len(&whole) > LONG_CHARS);
    let turns = conversation(&messages, &[]);
    assert!(turns
        .iter()
        .filter(|t| t.who == Who::Agent)
        .all(|t| t.text.chars().count() <= LONG_AGENT_CAP + 5));
    // under the limit the longer cap stays
    let few = conversation(&messages[..20], &[]);
    assert_eq!(few[1].text.chars().count(), AGENT_CAP);
}

#[test]
fn the_length_of_a_turn_is_what_the_model_is_sent_for_it() {
    let turns = conversation(&[user("hello", 1), agent("hi there", 2, 0)], &[]);
    let text = crate::decisions::prompt::input("t", None, &turns, 0);
    let body = text.split("CONVERSATION\n\n").nth(1).unwrap();
    assert_eq!(rendered_len(&turns), body.chars().count() + 2);
}

#[test]
fn the_questions_the_agent_asked_and_your_picks_come_before_the_words_of_its_turn() {
    let messages = [
        user("set up the demo", 10),
        agent(
            "Two questions first. Which store? ... Done, tests pass. Ship it?",
            30,
            5,
        ),
        user("yes", 40),
    ];
    let asked = [
        call(
            "t1:0",
            15,
            "Where should the tokens live?",
            Some("OS keychain"),
            None,
        ),
        call(
            "t1:1",
            15,
            "Which checks?",
            Some("Unit tests; Lint"),
            Some("skip smoke"),
        ),
    ];
    let turns = conversation(&messages, &asked);
    assert_eq!(
        texts(&turns),
        [
            (Who::User, "set up the demo"),
            (
                Who::Agent,
                "[asks the user] Where should the tokens live? | Which checks?"
            ),
            (
                Who::User,
                "[answer to the agent's question] User has answered your questions: \
                 \"Where should the tokens live?\"=\"OS keychain\", \
                 \"Which checks?\"=\"Unit tests; Lint\" user notes: skip smoke."
            ),
            (
                Who::Agent,
                "Two questions first. Which store? ... Done, tests pass. Ship it?"
            ),
            (Who::User, "yes"),
        ]
    );
    // the answer carries the time it was given, so a decision can be dated by it
    assert_eq!(turns[2].ts, Some(16));
}

#[test]
fn a_question_nobody_answered_is_only_asked_and_a_turned_down_one_says_so() {
    let mut declined = call("t2:0", 25, "Rename the module?", Some("x"), None);
    declined.status = AskedStatus::Declined;
    declined.answers.clear();
    let asked = [call("t1:0", 15, "Ship it?", None, None), declined];
    let messages = [
        user("go", 10),
        agent("Waiting on you.", 20, 0),
        agent("Asked again.", 30, 0),
    ];
    let turns = conversation(&messages, &asked);
    assert_eq!(
        texts(&turns),
        [
            (Who::User, "go"),
            // a question nobody answered, and the reply it came with, are one agent reply
            (
                Who::Agent,
                "[asks the user] Ship it?\nWaiting on you.\n[asks the user] Rename the module?"
            ),
            (
                Who::User,
                "[answer to the agent's question] The user turned the question down."
            ),
            (Who::Agent, "Asked again."),
        ]
    );
}

#[test]
fn a_question_after_the_last_reply_still_ends_the_conversation() {
    let asked = [call("t1:0", 99, "Which one?", None, None)];
    let turns = conversation(&[user("go", 1), agent("ok", 2, 0)], &asked);
    assert_eq!(
        texts(&turns),
        [
            (Who::User, "go"),
            (Who::Agent, "ok\n[asks the user] Which one?")
        ]
    );
}

#[test]
fn a_conversation_with_no_messages_is_empty() {
    assert!(conversation(&[], &[]).is_empty());
    assert!(conversation(&[agent("", 1, 3)], &[]).is_empty());
}

#[test]
fn a_secret_in_a_question_a_pick_or_a_note_is_masked_like_the_rest() {
    let asked = [call(
        "t1:0",
        5,
        "Use password: hunter2hunter2 for the demo?",
        Some("token=abcdef123456abcdef"),
        Some("my password: swordfish12345"),
    )];
    let turns = conversation(&[user("go", 1), agent("ok", 9, 0)], &asked);
    let all: String = turns.iter().map(|t| t.text.as_str()).collect();
    for secret in ["hunter2hunter2", "abcdef123456abcdef", "swordfish12345"] {
        assert!(!all.contains(secret), "{secret}: {all}");
    }
    assert!(all.contains("[masked]"), "{all}");
}
