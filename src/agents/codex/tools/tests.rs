use super::*;
use crate::tools::testing::{assert_every_split_matches_whole, outcomes, NOT_BLOCKED};
use serde_json::json;
use ToolOutcome::*;

/// Both dialects of a rollout. The paginated one copies the shapes of the real rollouts of 17 Nov
/// (a code mode `exec` call and the `CommandExecution` items it ran, one completed with exit 0 and
/// one failed with exit 1) and of the older fixtures (`FileChange`); the `declined` status, the
/// `user_shell` source and the MCP and web search items follow the app-server schema, which no
/// rollout on the build machine holds. The legacy one has no real rollout at all: its calls and
/// outputs follow Codex's own tools, and the wordings of the refusal, the abort and the
/// unsupported call are strings of the shipped Codex binary.
const PAGINATED: &str = include_str!("../../../../tests/fixtures/codex-tools-paginated.jsonl");
const LEGACY: &str = include_str!("../../../../tests/fixtures/codex-tools-legacy.jsonl");

fn read(carry: Option<&Value>, text: &str) -> (Vec<ToolCall>, Option<Value>) {
    let mut t = Tools::resume(carry);
    for line in text.lines() {
        let (v, event) = read_line(line.as_bytes()).expect("a line of a kind eye reads");
        let ts = v
            .get("timestamp")
            .and_then(Value::as_str)
            .and_then(iso_to_ms)
            .unwrap_or(0);
        t.line(&v, &event, ts);
    }
    t.finish()
}

fn whole(text: &str) -> (Vec<ToolCall>, Option<Value>) {
    read(None, text)
}

fn at(s: &str) -> i64 {
    iso_to_ms(&format!("2026-11-17T09:{s}.000Z")).unwrap()
}

fn names(calls: &[ToolCall], field: fn(&ToolCall) -> &Vec<String>) -> Vec<Vec<String>> {
    calls
        .iter()
        .filter(|c| !field(c).is_empty())
        .map(|c| field(c).clone())
        .collect()
}

fn list(items: &[&[&str]]) -> Vec<Vec<String>> {
    items
        .iter()
        .map(|i| i.iter().map(|s| s.to_string()).collect())
        .collect()
}

#[test]
fn a_paginated_rollout_reports_each_item_once_and_skips_the_raw_call() {
    let (calls, carry) = whole(PAGINATED);
    assert_eq!(
        outcomes(&calls),
        vec![
            ("exec_command", Ok),
            ("exec_command", Error),
            ("exec_command", Error),
            ("exec_command", Ok),
            // the `!` command is nobody's call, and the raw `exec` is its items
            ("exec_command", Declined),
            ("apply_patch", Ok),
            ("apply_patch", Declined),
            ("mcp__docs__search", Ok),
            ("mcp__docs__fetch", Error),
            ("web_search", Ok),
        ]
    );
    assert!(carry.is_none(), "an item is a call with its result");
}

#[test]
fn a_legacy_rollout_pairs_calls_with_their_outputs_in_the_order_they_came() {
    let (calls, carry) = whole(LEGACY);
    assert_eq!(
        outcomes(&calls),
        vec![
            ("exec_command", Ok),
            ("exec_command", Error),
            // two calls at once, answered in the other order
            ("exec_command", Ok),
            ("exec_command", Ok),
            ("apply_patch", Ok),
            ("exec_command", Declined),
            ("exec_command", Ok),
            ("frobnicate", Unknown),
            ("exec_command", Interrupted),
            ("mcp__docs__search", Ok),
            ("exec_command", Error),
            ("web_search", Ok),
        ]
    );
    // the last call has no output yet: it waits for the next read
    let open = carry.unwrap();
    assert_eq!(open["open"].as_array().unwrap().len(), 1);
    assert_eq!(open["open"][0][0], "c12");
}

#[test]
fn one_tool_has_one_name_in_both_dialects() {
    // `R3-6` of the v0.6 review: a legacy file's `exec`, `shell`, `container.exec` and
    // `local_shell` are the paginated file's `exec_command`
    let names = |text: &str| -> std::collections::BTreeSet<String> {
        whole(text).0.into_iter().map(|c| c.tool).collect()
    };
    let (legacy, paginated) = (names(LEGACY), names(PAGINATED));
    for raw in COMMAND_CALLS {
        assert!(!legacy.contains(raw) && !paginated.contains(raw), "{raw}");
    }
    // everything a legacy file calls, a paginated one names the same, but the made-up tool
    let known: Vec<&String> = legacy.iter().filter(|n| *n != "frobnicate").collect();
    assert!(
        known.iter().all(|n| paginated.contains(*n)),
        "{legacy:?} / {paginated:?}"
    );
    // and a namespaced call keeps its server, whatever it is called
    let namespaced =
        json!({"payload": {"type": "function_call", "name": "exec", "namespace": "mcp__docs__"}});
    assert_eq!(call_name(&namespaced).as_deref(), Some("mcp__docs__exec"));
}

#[test]
fn a_call_has_the_time_it_was_made_and_the_size_of_its_output() {
    let (calls, _) = whole(LEGACY);
    assert_eq!(calls[0].ts, at("00:05"));
    assert_eq!(
        calls[0].out_bytes,
        "Chunk ID: a1b2c3\nWall time: 0.1 seconds\nProcess exited with code 0\nOriginal token count: 9\nOutput:\nserver/retry.py:3: def retry():\n".len() as i64
    );
    // a code mode output is a list of text blocks
    let script = calls
        .iter()
        .find(|c| {
            c.out_bytes == "Script completed\nWall time 0.1 seconds\nOutput:\n\n12\n".len() as i64
        })
        .unwrap();
    assert_eq!(
        script.out_bytes,
        "Script completed\nWall time 0.1 seconds\nOutput:\n\n12\n".len() as i64
    );
    let (items, _) = whole(PAGINATED);
    assert_eq!(
        items[0].out_bytes,
        "/opt/homebrew/bin/claude\n2.1.311 (Claude Code)\n".len() as i64
    );
}

#[test]
fn only_a_shell_call_has_programs_and_an_argv_is_its_first_word() {
    let (items, _) = whole(PAGINATED);
    assert_eq!(
        names(&items, |c| &c.programs),
        list(&[
            &["claude", "head"],
            &["claude"],
            &["(script)"],
            // `python3 -c <program>`: the program text holds `import` and `print`, which are no commands
            &["python3"],
            &["rm"],
        ])
    );
    let (legacy, _) = whole(LEGACY);
    assert_eq!(
        names(&legacy, |c| &c.programs),
        list(&[
            &["rg"],
            &["git"],
            &["python3"],
            &["ls", "head"],
            &["rm"],
            // a code mode program: the commands it holds
            &["cat", "wc"],
            &["sleep"],
            &["npm"],
        ])
    );
    // `head` only filters a pipe, and `wc` too
    assert_eq!(
        names(&legacy, |c| &c.starts),
        list(&[
            &["rg"],
            &["git"],
            &["python3"],
            &["ls"],
            &["rm"],
            &["cat"],
            &["sleep"],
            &["npm"]
        ])
    );
}

#[test]
fn every_split_point_gives_the_calls_of_a_whole_read() {
    assert_every_split_matches_whole(LEGACY, read);
    assert_every_split_matches_whole(PAGINATED, read);
}

#[test]
fn an_output_whose_call_an_earlier_read_never_saw_is_left_out() {
    let lines: Vec<&str> = LEGACY.lines().collect();
    // only the output of the first call: its call is not in this read, and there is no carry
    let (calls, carry) = whole(lines[3]);
    assert!(calls.is_empty() && carry.is_none());
    // a carry that holds something else is no carry
    let (calls, _) = read(Some(&json!({"background": 1})), lines[3]);
    assert!(calls.is_empty());
}

fn output_line(text: &str) -> String {
    json!({"timestamp": "2026-11-17T09:00:01.000Z", "type": "response_item",
        "payload": {"type": "function_call_output", "call_id": "x", "output": text}})
    .to_string()
}

fn call_line(name: &str) -> String {
    json!({"timestamp": "2026-11-17T09:00:00.000Z", "type": "response_item",
        "payload": {"type": "function_call", "call_id": "x", "name": name,
            "arguments": json!({"cmd": "make"}).to_string()}})
    .to_string()
}

fn item_line(status: &str, code: i64, text: &str) -> String {
    json!({"timestamp": "2026-11-17T09:00:00.000Z", "ordinal": 1, "type": "event_msg",
        "payload": {"type": "item_completed", "item": {"type": "CommandExecution",
            "command": ["/bin/zsh", "-lc", "make"], "status": status, "exit_code": code,
            "aggregated_output": text}}})
    .to_string()
}

fn outcome_of_output(text: &str) -> ToolOutcome {
    let (calls, _) = whole(&format!(
        "{}\n{}",
        call_line("exec_command"),
        output_line(text)
    ));
    calls[0].outcome
}

#[test]
fn only_the_start_of_an_output_says_it_was_refused_aborted_or_unsupported() {
    for (text, want) in [
        ("exec command rejected by user", Declined),
        ("patch rejected by user", Declined),
        ("  exec command rejected by user", Declined),
        ("aborted by user after 1.5s", Interrupted),
        ("Wall time: 5.0 seconds\naborted by user", Interrupted),
        ("unsupported call: frobnicate", Unknown),
        ("unsupported custom tool call: frobnicate", Unknown),
        ("Script failed\nWall time 0.2 seconds\nOutput:\n", Error),
        ("Process exited with code 2\nOutput:\n", Error),
        ("Process exited with code 0\nOutput:\n", Ok),
        // the same words after what the command printed are only output
        (
            "Process exited with code 0\nOutput:\nexec command rejected by user\naborted by user\nunsupported call: x",
            Ok,
        ),
        (
            "Wall time: 0.1 seconds\nOutput:\nthe build was aborted by user",
            Ok,
        ),
        (
            "Script completed\nWall time 0.1 seconds\nOutput:\nScript failed",
            Ok,
        ),
        ("", Ok),
    ] {
        assert_eq!(outcome_of_output(text), want, "{text:?}");
    }
}

#[test]
fn a_failed_command_that_says_permission_denied_or_rejected_is_an_error_not_a_refusal() {
    for said in NOT_BLOCKED {
        // as the unified exec tool writes its result, and as a paginated item records it
        let output = format!("Process exited with code 1\nOutput:\n{said}");
        assert_eq!(outcome_of_output(&output), Error, "{said}");
        let (items, _) = whole(&item_line("failed", 1, said));
        assert_eq!(items[0].outcome, Error, "{said}");
        // and a command that exited 0 and printed it is fine
        let output = format!("Process exited with code 0\nOutput:\n{said}");
        assert_eq!(outcome_of_output(&output), Ok, "{said}");
    }
}

#[test]
fn an_outcome_codex_cannot_see_is_never_reported() {
    // every call of the fixtures, and every hostile text, ends in an outcome Codex reports
    let mut every: Vec<ToolOutcome> = [LEGACY, PAGINATED]
        .iter()
        .flat_map(|t| whole(t).0)
        .map(|c| c.outcome)
        .collect();
    for text in NOT_BLOCKED.iter().chain(&[
        "Permission denied",
        "blocked by policy: command is forbidden by a rule",
        "The user has specified a rule which prevents you from using this tool call",
        "approval required, but no one could be asked",
    ]) {
        every.push(outcome_of_output(text));
        every.push(outcome_of_output(&format!(
            "Process exited with code 1\nOutput:\n{text}"
        )));
        every.push(whole(&item_line("failed", 1, text)).0[0].outcome);
    }
    assert!(every.iter().all(|o| OUTCOMES.contains(o)), "{every:?}");
    assert!(!every.contains(&Blocked));
    // each of the five does happen in the fixtures
    for o in OUTCOMES {
        assert!(every.contains(&o), "{o:?}");
    }
}

#[test]
fn a_call_that_waits_too_long_for_its_output_is_dropped_past_the_cap() {
    let mut text = String::new();
    for i in 0..OPEN_CAP + 3 {
        text += &json!({"timestamp": "2026-11-17T09:00:00.000Z", "type": "response_item",
            "payload": {"type": "function_call", "call_id": format!("c{i}"), "name": "exec_command",
                "arguments": "{\"cmd\":\"make\"}"}})
        .to_string();
        text.push('\n');
    }
    let (calls, carry) = whole(&text);
    assert!(calls.is_empty());
    let open = carry.unwrap();
    let open = open["open"].as_array().unwrap();
    assert_eq!(open.len(), OPEN_CAP);
    assert_eq!(open[0][0], "c3");
}

#[test]
fn the_calls_of_a_file_are_those_of_its_lines() {
    let dir = tempfile::tempdir().unwrap();
    for (name, text) in [("legacy.jsonl", LEGACY), ("paginated.jsonl", PAGINATED)] {
        let path = dir.path().join(name);
        std::fs::write(&path, text).unwrap();
        assert_eq!(read_calls(&path).unwrap(), whole(text).0, "{name}");
    }
    assert!(read_calls(&dir.path().join("missing.jsonl")).is_err());
}

#[test]
fn an_empty_rollout_has_no_calls_and_nothing_to_carry() {
    let (calls, carry) = whole("");
    assert!(calls.is_empty() && carry.is_none());
}
