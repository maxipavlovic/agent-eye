use super::*;
use serde_json::json;
use std::io::Cursor;

fn read(lines: &[Value]) -> Vec<(String, String)> {
    let text: String = lines.iter().map(|l| format!("{l}\n")).collect();
    dialogue(&mut Cursor::new(text.into_bytes()))
        .into_iter()
        .map(|m| (m.role.to_string(), m.text))
        .collect()
}

fn typed(ts: u32, text: &str) -> Value {
    json!({"type": "user", "timestamp": format!("2026-11-02T10:00:{ts:02}.000Z"),
           "message": {"role": "user", "content": text}})
}

fn said(ts: u32, blocks: Value) -> Value {
    json!({"type": "assistant", "timestamp": format!("2026-11-02T10:00:{ts:02}.000Z"),
           "message": {"id": format!("m{ts}"), "role": "assistant", "content": blocks}})
}

fn words(text: &str) -> Value {
    json!([{"type": "text", "text": text}])
}

fn ask(ts: u32, id: &str, questions: Value) -> Value {
    said(
        ts,
        json!([{"type": "tool_use", "id": id, "name": "AskUserQuestion", "input": {"questions": questions}}]),
    )
}

fn result(ts: u32, id: &str, content: &str, error: bool) -> Value {
    json!({"type": "user", "timestamp": format!("2026-11-02T10:00:{ts:02}.000Z"),
           "message": {"role": "user", "content": [
               {"type": "tool_result", "tool_use_id": id, "content": content, "is_error": error}]}})
}

fn which() -> Value {
    json!([{"question": "Which store?", "header": "Store", "multiSelect": false,
            "options": [{"label": "Keychain", "description": "d"}, {"label": "File, plain", "description": "d"}]}])
}

#[test]
fn the_words_before_a_question_the_question_and_what_came_back_are_in_the_order_they_happened() {
    let got = read(&[
        typed(0, "set it up"),
        said(1, words("Two things first.")),
        ask(2, "t1", which()),
        result(
            3,
            "t1",
            "Your questions have been answered: \"Which store?\"=\"Keychain\".",
            false,
        ),
        said(4, words("Keychain it is. Ship it?")),
    ]);
    assert_eq!(
        got,
        [
            ("user".into(), "set it up".into()),
            ("assistant".into(), "Two things first.".into()),
            ("assistant".into(), "[asks the user] Which store? (Keychain, File, plain)".into()),
            (
                "user".into(),
                "[answer to the agent's question] Your questions have been answered: \"Which store?\"=\"Keychain\".".into()
            ),
            ("assistant".into(), "Keychain it is. Ship it?".into()),
        ]
    );
}

#[test]
fn words_and_a_question_in_one_line_keep_the_order_of_the_line() {
    let got = read(&[said(
        1,
        json!([
            {"type": "thinking", "thinking": "hm", "signature": "s"},
            {"type": "text", "text": "  First.  "},
            {"type": "tool_use", "id": "t1", "name": "AskUserQuestion", "input": {"questions": which()}},
        ]),
    )]);
    assert_eq!(
        got,
        [(
            "assistant".into(),
            "First.\n[asks the user] Which store? (Keychain, File, plain)".into()
        )]
    );
}

#[test]
fn a_plan_is_the_first_fifteen_hundred_characters_of_it() {
    let plan = "p".repeat(1_600);
    let got = read(&[said(
        1,
        json!([{"type": "tool_use", "id": "t1", "name": "ExitPlanMode", "input": {"plan": plan}}]),
    )]);
    assert_eq!(got[0].1, format!("[proposes a plan] {}", "p".repeat(1_500)));
    // the approval that comes back is no answer to a question
    let approved = read(&[
        said(
            1,
            json!([{"type": "tool_use", "id": "t1", "name": "ExitPlanMode", "input": {"plan": "go"}}]),
        ),
        result(2, "t1", "User has approved your plan.", false),
    ]);
    assert_eq!(
        approved,
        [("assistant".to_string(), "[proposes a plan] go".to_string())]
    );
}

#[test]
fn a_question_turned_down_is_its_own_record_and_what_you_typed_with_it_is_not_a_second_prompt() {
    let refusal = "The user doesn't want to proceed with this tool use. To tell you how to proceed, the user said:\nnot now";
    let got = read(&[
        ask(1, "t1", which()),
        result(2, "t1", refusal, true),
        // the same words after a refused call of another tool are a prompt of yours
        result(3, "t2", refusal, true),
    ]);
    assert_eq!(
        got,
        [
            (
                "assistant".into(),
                "[asks the user] Which store? (Keychain, File, plain)".into()
            ),
            (
                "user".into(),
                format!("[answer to the agent's question] {refusal}")
            ),
            ("user".into(), "not now".into()),
        ]
    );
}

#[test]
fn an_answer_is_read_once_and_a_question_with_none_is_only_asked() {
    let answered = result(
        3,
        "t1",
        "Your questions have been answered: \"Which store?\"=\"Keychain\".",
        false,
    );
    let got = read(&[
        ask(1, "t1", which()),
        answered.clone(),
        answered,
        ask(5, "t2", which()),
    ]);
    assert_eq!(got.len(), 3, "{got:?}");
    assert!(got[1]
        .1
        .starts_with("[answer to the agent's question] Your questions"));
    assert_eq!(
        got[2].1,
        "[asks the user] Which store? (Keychain, File, plain)"
    );
}

#[test]
fn a_record_of_an_answer_is_cut_at_fifteen_hundred_characters() {
    let long = format!("Your questions have been answered: {}", "a".repeat(2_000));
    let got = read(&[ask(1, "t1", which()), result(2, "t1", &long, false)]);
    assert_eq!(got[1].1.chars().count(), ANSWER.chars().count() + 1_500);
}

#[test]
fn nothing_is_cut_but_the_plan_and_the_answer() {
    let long = "x".repeat(9_000);
    let got = read(&[typed(0, &long), said(1, words(&long))]);
    assert_eq!(
        got[0].1.chars().count(),
        9_000,
        "the panel's 4,000 is not the pass's"
    );
    assert_eq!(got[1].1.chars().count(), 9_000);
}

#[test]
fn tool_calls_tool_output_sub_agents_and_lines_that_are_not_prompts_are_left_out() {
    let mut sub = said(3, words("a sub-agent talking"));
    sub["isSidechain"] = json!(true);
    let got = read(&[
        typed(0, "fix it"),
        said(
            1,
            json!([{"type": "tool_use", "id": "b1", "name": "Bash", "input": {"command": "ls"}}]),
        ),
        result(2, "b1", "file.rs", false),
        sub,
        typed(
            4,
            "<task-notification><task-id>x</task-id></task-notification>",
        ),
        json!({"type": "user", "timestamp": "2026-11-02T10:00:05.000Z", "isMeta": true,
               "message": {"role": "user", "content": "a caveat the user never typed"}}),
        json!({"type": "user", "timestamp": "2026-11-02T10:00:06.000Z",
               "message": {"role": "user", "content": [{"type": "text", "text": "[Request interrupted by user]"}]}}),
        json!({"type": "system", "subtype": "away_summary", "content": "recap"}),
        said(7, words("Fixed.")),
    ]);
    assert_eq!(
        got,
        [
            ("user".into(), "fix it".into()),
            ("assistant".into(), "Fixed.".into())
        ]
    );
}

#[test]
fn a_secret_in_a_question_an_answer_a_plan_or_a_reply_is_masked() {
    let secret = "password: hunter2hunter2";
    let q = json!([{"question": format!("Use {secret}?"), "options": [{"label": "Yes"}]}]);
    let got = read(&[
        said(1, words(&format!("I will use {secret}"))),
        ask(2, "t1", q),
        result(
            3,
            "t1",
            &format!("Your questions have been answered: \"x\"=\"{secret}\""),
            false,
        ),
        said(
            4,
            json!([{"type": "tool_use", "id": "t2", "name": "ExitPlanMode", "input": {"plan": secret}}]),
        ),
    ]);
    let all: String = got.iter().map(|(_, t)| t.as_str()).collect();
    assert!(!all.contains("hunter2hunter2"), "{all}");
    assert!(all.contains("[masked]"));
}

#[test]
fn a_shape_that_is_not_there_leaves_the_line_out() {
    let got = read(&[
        // a question call with no questions, one whose input is not an object, a plan with no text
        said(
            1,
            json!([{"type": "tool_use", "id": "t1", "name": "AskUserQuestion", "input": {}}]),
        ),
        said(
            2,
            json!([{"type": "tool_use", "id": "t2", "name": "AskUserQuestion", "input": "x"}]),
        ),
        said(
            3,
            json!([{"type": "tool_use", "id": "t3", "name": "ExitPlanMode", "input": {}}]),
        ),
        said(4, json!("not a list of blocks")),
        typed(5, "still here"),
    ]);
    assert_eq!(got, [("user".to_string(), "still here".to_string())]);
}

/// Every transcript the suite has holds the same prompts of yours in the dialogue and in the
/// conversation of the board: one prompt rule. What the dialogue adds to your side are the records
/// of answers to the agent's questions, and what you typed with a question you turned down is in
/// that record instead of a prompt of its own.
#[test]
fn the_dialogue_holds_the_prompts_the_conversation_holds() {
    let mut seen = 0;
    for (name, text) in [
        (
            "claude-asked",
            include_str!("../../../../tests/fixtures/claude-asked.jsonl"),
        ),
        (
            "claude-dialogue",
            include_str!("../../../../tests/fixtures/claude-dialogue.jsonl"),
        ),
        (
            "claude-tools-asked",
            include_str!("../../../../tests/fixtures/claude-tools-asked.jsonl"),
        ),
        (
            "claude-turns",
            include_str!("../../../../tests/fixtures/claude-turns.jsonl"),
        ),
        (
            "claude-tools",
            include_str!("../../../../tests/fixtures/claude-tools.jsonl"),
        ),
        (
            "full",
            include_str!("../../../../tests/fixtures/full.jsonl"),
        ),
    ] {
        let prompts = |messages: Vec<Message>| -> Vec<String> {
            messages
                .into_iter()
                .filter(|m| m.role == "user")
                .filter_map(|m| match m.text.strip_prefix(ANSWER) {
                    None => Some(m.text),
                    Some(record) => record
                        .split_once("the user said:")
                        .map(|(_, typed)| typed.trim().to_string()),
                })
                .collect()
        };
        let dialogue = prompts(dialogue(&mut Cursor::new(text.as_bytes())));
        let conversation = prompts(super::super::conversation::conversation(&mut Cursor::new(
            text.as_bytes(),
        )));
        // the board's panel cuts a prompt at 4,000 characters; the dialogue does not
        let cut: Vec<String> = dialogue
            .iter()
            .map(|p| head_chars(p, crate::conversation::TEXT_CAP))
            .collect();
        assert_eq!(cut, conversation, "{name}");
        seen += dialogue.len();
    }
    assert!(seen > 10, "the fixtures hold {seen} prompts");
}
