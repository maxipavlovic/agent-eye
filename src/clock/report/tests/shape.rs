//! The report as it is sent: empty, switched off, and its JSON.

use super::*;

#[test]
fn an_empty_database_gives_a_whole_empty_report() {
    let r = World::new().report("");
    assert_eq!((r.prompts, r.corrections, r.pending), (0, 0, 0));
    assert_eq!(r.hours.len(), 24);
    assert_eq!(r.since_break.len(), 4);
    assert_eq!(r.verdict.kind, Kind::TooFew);
    assert_eq!(
        (r.now.in_bad, r.now.since_break_min, r.now.hint.clone()),
        (false, None, None)
    );
    assert!(r.agents.is_empty());
}

#[test]
fn a_switched_off_clock_reports_nothing() {
    let mut w = World::new();
    w.steady_days_worse_evenings(1000);
    let r = w.report("[clock]\nenabled = false");
    assert!(!r.enabled && !r.llm);
    assert_eq!(r.prompts, 0);
    assert_eq!(r.verdict.kind, Kind::TooFew);
}

#[test]
fn with_judging_off_nothing_is_pending_and_nothing_is_corrected() {
    let mut w = World::new();
    w.steady_days_worse_evenings(1000);
    // a prompt after an agent turn that the pass has not judged yet
    w.turn(NOW - H, "end", 5);
    w.turn(NOW - H + 500, "prompt", 30);
    let on = w.report("");
    assert!(on.llm && on.pending == 1);
    let off = w.report("[clock]\nllm = false");
    assert!(!off.llm);
    assert_eq!(off.pending, 0);
}

#[test]
fn agents_are_listed_with_their_thinking_unit() {
    let mut w = World::new();
    w.hour(10, 3, 1, 100);
    let r = w.report("");
    assert_eq!(
        r.agents,
        [AgentRow {
            agent: "claude".into(),
            prompts: 3,
            corrections: 1,
            think: Some("signature"),
            think_unit: Some("signature"),
            think_ratio: None,
            tool_error_ratio: None,
            think_note: Some("no worse hours to compare"),
            tool_error_note: Some("no worse hours to compare"),
            signals: vec![
                "prompt",
                "end",
                "interrupt",
                "tool",
                "tool_error",
                "refusal",
                "think",
                "compact"
            ],
        }]
    );
    assert_eq!(r.think_agent.as_deref(), Some("claude"));
}

#[test]
fn the_json_has_the_documented_fields() {
    let mut w = World::new();
    w.steady_days_worse_evenings(1000);
    let j = w.report("").json();
    // the facts are sentences, the first one the average over the whole window
    assert!(
        j["facts"][0]
            .as_str()
            .is_some_and(|f| f.starts_with("You correct about 1 in ")),
        "{}",
        j["facts"]
    );
    let keys = |v: &serde_json::Value| {
        let mut k: Vec<String> = v.as_object().unwrap().keys().cloned().collect();
        k.sort();
        k
    };
    assert_eq!(
        keys(&j),
        [
            "agents",
            "bad",
            "corrections",
            "enabled",
            "facts",
            "from",
            "hints",
            "hours",
            "idle",
            "judging",
            "judging_reason",
            "llm",
            "now",
            "pending",
            "prompts",
            "since_break",
            "think_agent",
            "to",
            "tool_agent",
            "verdict"
        ]
    );
    assert_eq!(
        keys(&j["hours"][0]),
        [
            "corrections",
            "h",
            "interrupts",
            "prompts",
            "think",
            "think_n",
            "tool_calls",
            "tool_errors"
        ]
    );
    assert_eq!(
        keys(&j["verdict"]),
        [
            "kind",
            "text",
            "think_ratio",
            "tool_error_ratio",
            "you_n",
            "you_ratio"
        ]
    );
    assert_eq!(keys(&j["now"]), ["hint", "in_bad", "since_break_min"]);
    assert!(j["now"]["hint"].is_null());
    assert_eq!(j["verdict"]["kind"], "you");
    assert_eq!(
        j["bad"][0],
        serde_json::json!({"from_h": 19, "to_h": 21, "label": "evening"})
    );
    assert_eq!(
        keys(&j["agents"][0]),
        [
            "agent",
            "corrections",
            "prompts",
            "signals",
            "think",
            "think_note",
            "think_ratio",
            "think_unit",
            "tool_error_note",
            "tool_error_ratio"
        ]
    );
    assert_eq!(j["judging"], "on");
    assert!(j["judging_reason"].is_null());
    assert_eq!(
        keys(&j["since_break"][0]),
        ["band", "corrections", "prompts"]
    );
    // every field is documented for readers of the API and typed for the face
    let docs = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/docs/api.md"));
    let types = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/face/src/api/clock.ts"
    ));
    let word = |text: &str, key: &str| {
        let is_word = |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric() || c == '_');
        text.match_indices(key).any(|(i, _)| {
            !is_word(text[..i].chars().next_back())
                && !is_word(text[i + key.len()..].chars().next())
        })
    };
    for key in keys(&j).into_iter().chain(keys(&j["hours"][0])) {
        assert!(word(docs, &key), "{key} is not in docs/api.md");
        assert!(word(types, &key), "{key} is not in api/clock.ts");
    }
}
