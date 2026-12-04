use super::*;
use serde_json::json;

fn name(id: &str) -> String {
    match id {
        "claude" => "Claude".into(),
        "codex" => "Codex".into(),
        other => other.into(),
    }
}

/// Rows shaped like the contract (PLAN.md): a loaded server, a memory row eye cannot see use for,
/// and a configured server of another agent whose size is not known.
fn rows() -> Vec<Value> {
    vec![
        json!({"agent": "codex", "kind": "mcp", "name": "docs", "from": "config",
            "tokens": null, "tokens_known": false, "used": 0, "sessions": 5,
            "note": "Configured, never used in 30 days."}),
        json!({"agent": "claude", "kind": "mcp", "name": "HiBob", "from": "connector",
            "tokens": 1700, "tokens_known": true, "used": 4, "sessions": 98,
            "note": "Loaded in 98 sessions, used in 4."}),
        json!({"agent": "claude", "kind": "memory", "name": "memory index", "from": "global",
            "tokens": 4600, "tokens_known": true, "used": null, "sessions": 122,
            "note": "77% of its limit · about 5 weeks left"}),
    ]
}

/// The cells of a line: columns are told apart by two spaces, padding trimmed.
fn cells(line: &str) -> Vec<&str> {
    line.split("  ")
        .map(str::trim)
        .filter(|c| !c.is_empty())
        .collect()
}

#[test]
fn one_line_per_row_in_the_servers_order_with_its_note_as_it_is() {
    let out = lines(&rows(), &name);
    assert_eq!(out.len(), 4);
    assert_eq!(
        cells(&out[0]),
        ["agent", "kind", "name", "from", "size", "used", "note"]
    );
    assert!(out[1].starts_with("Codex"), "{}", out[1]);
    assert!(out[2].starts_with("Claude"), "{}", out[2]);
    assert!(out[3].ends_with("77% of its limit · about 5 weeks left"));
    assert_eq!(
        cells(&out[2]),
        [
            "Claude",
            "mcp",
            "HiBob",
            "connector",
            "about 1.7k tokens",
            "4 of 98",
            "Loaded in 98 sessions, used in 4."
        ]
    );
}

#[test]
fn a_size_eye_cannot_see_is_unknown_and_use_it_cannot_see_is_not_reported_never_zero() {
    let out = lines(&rows(), &name);
    assert_eq!(cells(&out[1])[4..6], ["unknown", "0 of 5"]);
    assert_eq!(cells(&out[3])[4..6], ["about 4.6k tokens", "not reported"]);
    // a size flagged unknown is never printed as a number, whatever else the row holds
    let flagged = json!({"agent": "claude", "kind": "skill", "name": "x", "from": "global",
        "tokens": 0, "tokens_known": false, "used": null, "sessions": 1, "note": ""});
    assert!(lines(&[flagged], &name)[1].contains("unknown"));
}

#[test]
fn a_note_that_disagrees_with_the_numbers_is_printed_as_the_server_wrote_it() {
    let row = json!({"agent": "claude", "kind": "mcp", "name": "HiBob", "from": "connector",
        "tokens": 1700, "tokens_known": true, "used": 7, "sessions": 98,
        "note": "Nobody uses this."});
    let out = lines(&[row], &name);
    assert!(out[1].ends_with("7 of 98  Nobody uses this."), "{}", out[1]);
}

#[test]
fn control_characters_in_a_name_do_not_reach_the_terminal() {
    let row = json!({"agent": "claude", "kind": "skill", "name": "evil\u{1b}[31m", "from": "global",
        "tokens": 10, "tokens_known": true, "used": 1, "sessions": 2, "note": "ok"});
    assert!(!lines(&[row], &name)[1].contains('\u{1b}'));
}

#[test]
fn a_long_name_is_cut_and_the_columns_still_line_up() {
    let mut rows = rows();
    rows[1]["name"] = json!("a-very-long-skill-name-that-goes-on-and-on-and-on");
    let out = lines(&rows, &name);
    let from = |l: &str| l.find("about").unwrap();
    assert_eq!(from(&out[2]), from(&out[3]), "{out:?}");
    assert_eq!(cells(&out[2])[2].chars().count(), NAME_MAX);
}
