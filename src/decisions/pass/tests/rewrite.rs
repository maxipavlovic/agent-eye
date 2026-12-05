//! A session read again from the start over items already kept (its transcript was rewritten, or
//! the marker was lost): the model is shown what was found, so it lists those items again as they
//! are and a reworded one is not a second item.

use super::*;

/// The decision as the model words it the first time it reads the session.
const FIRST: &str = "Keep tokens in the OS keychain";
/// The same decision in other words, with a quote too short to tell items apart ("yes").
const REWORDED: &str = "Keep the tokens in the keychain";

/// A model that words the one decision of this session a different way each time it is not shown
/// the items so far, as the probe of the review did, and lists them as they are when it is shown
/// them, as the prompt tells it to.
fn rewords(input: &str, asked_before: usize) -> Value {
    if let Some((_, rest)) = input.split_once("PREVIOUS ITEMS (from the earlier part)\n") {
        return serde_json::from_str(rest.lines().next().unwrap()).unwrap();
    }
    let text = if asked_before == 0 { FIRST } else { REWORDED };
    json!({
        "decisions": [{"text": text, "status": "accepted", "quote": "yes"}],
        "open_questions": []
    })
}

/// A session that ends on "yes" to a question about where the tokens go.
const TOKENS: [(char, &str); 3] = [
    ('u', "Where should the tokens go?"),
    ('a', "In the keychain or in a file?"),
    ('u', "yes"),
];

/// The input of the nth question put to the model.
fn input(e: &Env, n: usize) -> String {
    e.agent.calls()[n].2.clone()
}

/// Rewrite the session's transcript as these lines and make the session due again.
fn rewrite(e: &mut Env, lines: &[(char, &str)]) {
    e.write(SID, CWD, lines);
    e.db.conn
        .execute(
            "UPDATE session SET last_activity_at=last_activity_at+9999999",
            [],
        )
        .unwrap();
}

#[test]
fn a_decision_the_model_words_again_on_a_whole_re_read_keeps_its_key() {
    let mut e = Env::new();
    e.agent.says(rewords);
    e.write(SID, CWD, &TOKENS);
    assert_eq!(e.run().read, 1);
    let keys = |e: &Env| -> Vec<(String, String)> {
        items::of_session(&e.db.conn, SID)
            .unwrap()
            .into_iter()
            .filter(|i| i.kind == items::Kind::Decision)
            .map(|i| (i.key, i.text))
            .collect()
    };
    assert_eq!(keys(&e), [("d1".to_string(), FIRST.to_string())]);

    // the transcript was compacted: fewer messages than the marker, so it is read whole again
    rewrite(&mut e, &[TOKENS[0], TOKENS[2]]);
    assert_eq!(e.run().read, 1);
    assert_eq!(
        keys(&e),
        [("d1".to_string(), FIRST.to_string())],
        "one decision, the same row"
    );
    let second = input(&e, 1);
    assert!(second.contains("PREVIOUS ITEMS (from the earlier part)\n{"));
    assert!(second.contains("### USER (message 1)\nWhere should the tokens go?"));
    assert_eq!(e.marker(SID).unwrap().messages, 2);
}

#[test]
fn a_session_read_whole_for_the_first_time_is_shown_no_items() {
    let mut e = Env::new();
    e.agent.says(rewords);
    e.write(SID, CWD, &TOKENS);
    e.run();
    assert!(!input(&e, 0).contains("PREVIOUS ITEMS"));
    assert!(input(&e, 0).contains("CONVERSATION\n\n### USER (message 1)"));
}
