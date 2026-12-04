use super::*;

/// The dialogue reader hands the messages over whole, so these are too.
fn user(text: &str, ts: i64) -> Message {
    Message::whole("user", text, Some(ts), 0)
}

fn agent(text: &str, ts: i64, tools: u32) -> Message {
    Message::whole("assistant", text, Some(ts), tools)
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
    let turns = conversation(&messages);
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
    let turns = conversation(&messages);
    assert_eq!(
        texts(&turns),
        [(Who::Agent, "first\nsecond"), (Who::User, "ok")]
    );
    assert_eq!(turns[0].ts, Some(2));
}

#[test]
fn a_long_reply_keeps_its_first_and_last_half_and_a_short_one_is_whole() {
    let long = format!("{}{}", "a".repeat(1_000), "z".repeat(1_000));
    let turns = conversation(&[agent(&long, 1, 0), agent("short", 2, 0)]);
    let head = "a".repeat(750);
    let tail = "z".repeat(750);
    assert_eq!(turns[0].text, format!("{head}\n[…]\n{tail}\nshort"));
}

#[test]
fn what_you_typed_is_cut_at_six_thousand_characters_and_not_before() {
    // the panel's 4,000-character cap is not the pass's: 5,000 characters of yours are all read
    let said = "u".repeat(5_000);
    assert_eq!(conversation(&[user(&said, 1)])[0].text, said);
    let more = format!("{}{}", "a".repeat(USER_CAP), "z".repeat(500));
    let turn = &conversation(&[user(&more, 1)])[0];
    assert_eq!(turn.text, "a".repeat(USER_CAP), "the first part stays");
    assert_eq!(turn.full, USER_CAP + 500);
}

#[test]
fn the_end_of_a_long_reply_is_cut_from_the_whole_of_it_and_not_from_a_cut_one() {
    // a reply of 6,000 characters that asks something at its end: the 4,000 characters of a
    // panel message would have lost the question before the middle was cut
    let long = format!("{}{}?", "a".repeat(5_500), " Which one do you want");
    let turns = conversation(&[agent(&long, 1, 0)]);
    assert!(turns[0].text.ends_with("Which one do you want?"));
    assert_eq!(turns[0].text.chars().count(), AGENT_CAP + 5);
}

#[test]
fn a_turn_knows_how_long_it_was_before_the_cut_and_grows_with_what_is_joined_to_it() {
    let long = "x".repeat(2_000);
    let one = conversation(&[user("go", 1), agent(&long, 2, 0)]);
    assert_eq!(one[0].full, 2);
    assert_eq!(one[1].full, 2_000);
    // the agent goes on speaking: the turn is one longer by the join and the new words
    let two = conversation(&[user("go", 1), agent(&long, 2, 0), agent("and", 3, 1)]);
    assert_eq!(two.len(), 2);
    assert_eq!(two[1].full, 2_000 + 1 + 3);
    assert_eq!(two[1].ts, Some(3));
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
    let whole = build(&messages, AGENT_CAP);
    assert!(rendered_len(&whole) > LONG_CHARS);
    let turns = conversation(&messages);
    assert!(turns
        .iter()
        .filter(|t| t.who == Who::Agent)
        .all(|t| t.text.chars().count() <= LONG_AGENT_CAP + 5));
    // under the limit the longer cap stays
    let few = conversation(&messages[..20]);
    assert_eq!(few[1].text.chars().count(), AGENT_CAP);
}

#[test]
fn the_length_of_a_turn_is_what_the_model_is_sent_for_it() {
    let turns = conversation(&[user("hello", 1), agent("hi there", 2, 0)]);
    let text = crate::decisions::prompt::input("t", None, &turns, 0);
    let body = text.split("CONVERSATION\n\n").nth(1).unwrap();
    assert_eq!(rendered_len(&turns), body.chars().count() + 2);
}

#[test]
fn a_conversation_with_no_messages_is_empty() {
    assert!(conversation(&[]).is_empty());
    assert!(conversation(&[agent("", 1, 3)]).is_empty());
}
