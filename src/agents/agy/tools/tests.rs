use super::*;
use crate::agents::agy::log::decode;
use crate::tools::testing::{assert_every_split_matches_whole, outcomes, NOT_BLOCKED};
use crate::util::iso_to_ms;
use serde_json::json;
use ToolOutcome::*;

/// The shapes of the 36 real conversation logs on the build machine (547 calls to six tools): a
/// model step with several calls and their results in the order of the calls, the two failure
/// kinds (`ERROR`, `INVALID`), the two refusals by the permission check (a deny rule and "user
/// denied"), a command that went on as a background task (`RUNNING`), the steps that are no result
/// (`SYSTEM_MESSAGE`, `ERROR_MESSAGE`), a result that never came and a call with no result yet.
/// The commands, searches and answers are made up.
const FIXTURE: &str = include_str!("../../../../tests/fixtures/agy-tools.jsonl");

/// The outcomes agy can report. `interrupted` is not one: a stopped turn leaves no step. `unknown`
/// is not either: the three real `INVALID` calls are arguments the model wrote wrongly, and no
/// record says a tool does not exist.
const REPORTED: [ToolOutcome; 4] = [Ok, Error, Blocked, Declined];

fn read(carry: Option<&Value>, text: &str) -> (Vec<ToolCall>, Option<Value>) {
    let mut t = Tools::resume(carry);
    for line in text.lines() {
        t.step(&decode(line.as_bytes()).unwrap());
    }
    let (calls, carry) = t.finish();
    (calls, carry.map(|c| json!({ "tools": c })))
}

fn whole(text: &str) -> (Vec<ToolCall>, Option<Value>) {
    read(None, text)
}

fn at(s: &str) -> i64 {
    iso_to_ms(&format!("2026-11-05T15:{s}Z")).unwrap()
}

fn step(kind: &str, status: &str, error: Option<&str>, content: &str) -> String {
    json!({"type": kind, "status": status, "created_at": "2026-11-05T15:00:00Z",
        "error": error, "content": content})
    .to_string()
}

fn plan(calls: &[&str]) -> String {
    let calls: Vec<Value> = calls
        .iter()
        .map(|n| json!({"name": n, "args": {"CommandLine": "make"}}))
        .collect();
    json!({"type": "PLANNER_RESPONSE", "status": "DONE", "created_at": "2026-11-05T15:00:00Z",
        "tool_calls": calls})
    .to_string()
}

/// The outcome of a `run_command` whose result step is this.
fn outcome_of(status: &str, error: Option<&str>, content: &str) -> ToolOutcome {
    let text = format!(
        "{}\n{}",
        plan(&["run_command"]),
        step("GENERIC", status, error, content)
    );
    whole(&text).0[0].outcome
}

#[test]
fn a_whole_log_reports_every_call_with_its_result_in_the_order_of_the_calls() {
    let (calls, carry) = whole(FIXTURE);
    assert_eq!(
        outcomes(&calls),
        vec![
            ("search_web", Ok),
            ("search_web", Ok),
            ("search_web", Ok),
            ("search_web", Error),
            ("run_command", Blocked),
            ("run_command", Declined),
            ("search_web", Error),
            ("read_file", Error),
            ("manage_task", Error),
            // a background task started: the call ran
            ("run_command", Ok),
            // its output quotes a refusal, which is no refusal
            ("run_command", Ok),
            ("update_steps", Ok),
        ]
    );
    // the second call of that step never got a result and the next model step dropped it; the
    // last call has none yet and waits for the next read
    let open = carry.unwrap();
    let open = open["tools"]["open"].as_array().unwrap();
    assert_eq!(open.len(), 1);
    assert_eq!(
        (open[0]["tool"].as_str(), open[0]["ts"].as_i64()),
        (Some("run_command"), Some(at("32:05")))
    );
}

#[test]
fn a_call_has_the_time_of_its_model_step_and_the_size_of_its_result() {
    let (calls, _) = whole(FIXTURE);
    assert_eq!(calls[0].ts, at("30:05"));
    assert_eq!(calls[4].ts, at("30:20"));
    let first = FIXTURE
        .lines()
        .map(|l| decode(l.as_bytes()).unwrap())
        .find(|s| s.kind == "GENERIC")
        .unwrap();
    assert_eq!(calls[0].out_bytes, first.content.len() as i64);
}

#[test]
fn only_a_command_has_programs() {
    let (calls, _) = whole(FIXTURE);
    let ran: Vec<(&str, Vec<&str>, Vec<&str>)> = calls
        .iter()
        .filter(|c| !c.programs.is_empty())
        .map(|c| {
            (
                c.tool.as_str(),
                c.programs.iter().map(String::as_str).collect(),
                c.starts.iter().map(String::as_str).collect(),
            )
        })
        .collect();
    assert_eq!(
        ran,
        vec![
            ("run_command", vec!["ls"], vec!["ls"]),
            ("run_command", vec!["pwd", "ls"], vec!["pwd", "ls"]),
            ("run_command", vec!["sleep"], vec!["sleep"]),
            // `head` only filters a pipe
            ("run_command", vec!["git", "head"], vec!["git"]),
        ]
    );
}

#[test]
fn every_split_point_gives_the_calls_of_a_whole_read() {
    assert_every_split_matches_whole(FIXTURE, read);
}

#[test]
fn a_result_with_no_call_in_the_queue_is_left_out() {
    // a read that starts at a result whose call an earlier read never kept
    let lines: Vec<&str> = FIXTURE.lines().collect();
    let (calls, carry) = whole(lines[2]);
    assert!(calls.is_empty() && carry.is_none());
}

#[test]
fn only_the_error_of_a_permission_check_is_a_block_or_a_denial() {
    let check = |tail: &str| format!("permission check failed for unsandboxed \"ls -la\": {tail}");
    for (error, want) in [
        (
            check("Permission denied for unsandboxed(ls -la). Matches user-configured deny rule."),
            Blocked,
        ),
        (
            check("user denied permission to run command:\nls -la"),
            Declined,
        ),
        // a refusal of a reason not seen yet is still the permission check's
        (check("sandbox policy forbids it"), Blocked),
        // a command that quotes the other's words is judged by how the error ends
        (
            "permission check failed for unsandboxed \"echo 'x': user denied permission to run command:'\": Permission denied for unsandboxed(echo). Matches user-configured deny rule.".to_string(),
            Blocked,
        ),
        ("exit status 2".to_string(), Error),
        ("file does not exist".to_string(), Error),
        // the words must begin the error
        (
            "step failed: permission check failed for unsandboxed \"x\": user denied permission to run command:".to_string(),
            Error,
        ),
    ] {
        assert_eq!(outcome_of("ERROR", Some(&error), &error), want, "{error}");
    }
    assert_eq!(
        outcome_of("INVALID", Some("permission check failed for x"), ""),
        Error
    );
}

#[test]
fn a_failed_command_that_says_permission_denied_or_rejected_is_an_error_not_a_refusal() {
    for said in NOT_BLOCKED {
        assert_eq!(outcome_of("ERROR", Some(said), said), Error, "{said}");
        // the same words in what a command printed are only output
        assert_eq!(outcome_of("DONE", None, said), Ok, "{said}");
    }
}

#[test]
fn an_outcome_agy_cannot_see_is_never_reported() {
    let mut every: Vec<ToolOutcome> = whole(FIXTURE).0.iter().map(|c| c.outcome).collect();
    for text in NOT_BLOCKED.iter().chain(&[
        "Permission denied",
        "The user rejected permission to use this specific tool call.",
        "unknown tool: frobnicate",
        "aborted by user",
        "tool not found",
    ]) {
        for status in ["ERROR", "INVALID", "DONE", "RUNNING", "CANCELLED"] {
            every.push(outcome_of(status, Some(text), text));
        }
    }
    assert!(every.iter().all(|o| REPORTED.contains(o)), "{every:?}");
    for o in REPORTED {
        assert!(every.contains(&o), "{o:?}");
    }
}

#[test]
fn a_model_step_or_a_prompt_drops_the_calls_that_got_no_result() {
    let done = step("GENERIC", "DONE", None, "ok");
    let prompt = step(
        "USER_INPUT",
        "DONE",
        None,
        "<USER_REQUEST>\nnext\n</USER_REQUEST>",
    );
    for (name, text) in [
        (
            "model step",
            format!("{}\n{}\n{done}", plan(&["a", "b"]), plan(&["c"])),
        ),
        (
            "prompt",
            format!("{}\n{prompt}\n{}\n{done}", plan(&["a", "b"]), plan(&["c"])),
        ),
    ] {
        let (calls, carry) = whole(&text);
        assert_eq!(outcomes(&calls), vec![("c", Ok)], "{name}");
        assert!(carry.is_none(), "{name}");
    }
}

#[test]
fn a_step_without_a_time_makes_no_calls() {
    let no_time = json!({"type": "PLANNER_RESPONSE", "status": "DONE",
        "tool_calls": [{"name": "a", "args": {}}]})
    .to_string();
    let (calls, carry) = whole(&format!(
        "{no_time}\n{}",
        step("GENERIC", "DONE", None, "x")
    ));
    assert!(calls.is_empty() && carry.is_none());
}

#[test]
fn a_log_with_no_steps_has_no_calls_and_nothing_to_carry() {
    let (calls, carry) = whole("");
    assert!(calls.is_empty() && carry.is_none());
}

#[test]
fn the_calls_of_a_file_are_those_of_its_steps() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("log.jsonl");
    std::fs::write(&path, FIXTURE).unwrap();
    assert_eq!(
        crate::agents::agy::log::tool_calls(&path).unwrap(),
        whole(FIXTURE).0
    );
}
