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
            "tokens": null, "tokens_known": false, "size_text": "unknown", "used": 0,
            "used_text": "used in 0 of 5", "sessions": 5, "note": "Configured."}),
        json!({"agent": "claude", "kind": "mcp", "name": "HiBob", "from": "connector",
            "tokens": 1700, "tokens_known": true, "size_text": "about 1.7k tokens", "used": 4,
            "used_text": "used in 4 of 98", "sessions": 98, "note": ""}),
        json!({"agent": "claude", "kind": "memory", "name": "memory index", "from": "global",
            "tokens": 4600, "tokens_known": true, "size_text": "about 4.6k tokens", "used": null,
            "used_text": "always loaded", "sessions": 122,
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
fn one_line_per_row_in_the_servers_order_with_its_cells_and_note_as_they_are() {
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
            "used in 4 of 98"
        ]
    );
}

#[test]
fn the_cells_are_the_servers_words_and_never_worked_out_from_the_numbers() {
    let out = lines(&rows(), &name);
    assert_eq!(cells(&out[1])[4..6], ["unknown", "used in 0 of 5"]);
    assert_eq!(cells(&out[3])[4..6], ["about 4.6k tokens", "always loaded"]);
    // numbers that say one thing and words that say another: the words are printed
    let row = json!({"agent": "claude", "kind": "mcp", "name": "HiBob", "from": "connector",
        "tokens": 1700, "tokens_known": true, "size_text": "a lot", "used": 7, "sessions": 98,
        "used_text": "not reported", "note": "Nobody uses this."});
    let out = lines(&[row], &name);
    assert!(
        out[1].ends_with("a lot  not reported  Nobody uses this."),
        "{}",
        out[1]
    );
}

#[test]
fn control_characters_in_a_name_do_not_reach_the_terminal() {
    let row = json!({"agent": "claude", "kind": "skill", "name": "evil\u{1b}[31m", "from": "global",
        "tokens": 10, "tokens_known": true, "size_text": "about 10 tokens", "used": 1,
        "used_text": "used in 1 of 2", "sessions": 2, "note": "ok"});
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
