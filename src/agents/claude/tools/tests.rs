use super::*;
use crate::tools::testing::{assert_every_split_matches_whole, outcomes, NOT_BLOCKED};
use ToolOutcome::*;

/// Counted on real transcripts, then made up: every outcome, a parallel pair of calls, a call whose
/// result comes much later (the agent), a refusal and the interrupt notice with a snapshot line
/// between them, and calls with no result at the end.
const MAIN: &str = include_str!("../../../../tests/fixtures/claude-tools.jsonl");
/// A sub-agent's transcript: every line is a side chain.
const SUB: &str = include_str!("../../../../tests/fixtures/claude-tools-sub.jsonl");

fn read_with(sub: bool) -> impl Fn(Option<&Value>, &str) -> (Vec<ToolCall>, Option<Value>) {
    move |carry, text| {
        let mut t = Tools::resume(carry, sub);
        for line in text.lines() {
            feed(&mut t, line.as_bytes());
        }
        t.finish()
    }
}

fn read(text: &str) -> (Vec<ToolCall>, Option<Value>) {
    read_with(false)(None, text)
}

fn line(content: Value) -> Value {
    serde_json::json!({"type": "user", "timestamp": "2026-11-02T10:00:00.000Z",
        "message": {"content": content}})
}

fn asked(id: &str, name: &str, input: Value) -> Value {
    serde_json::json!({"type": "assistant", "timestamp": "2026-11-02T10:00:00.000Z",
        "message": {"content": [{"type": "tool_use", "id": id, "name": name, "input": input}]}})
}

fn result(id: &str, text: &str, error: bool) -> Value {
    line(
        serde_json::json!([{"type": "tool_result", "tool_use_id": id,
        "is_error": error, "content": text}]),
    )
}

/// Feed lines (as JSON values) and finish.
fn run(lines: &[Value]) -> (Vec<ToolCall>, Option<Value>) {
    let mut t = Tools::resume(None, false);
    for l in lines {
        let ty = l["type"].as_str().unwrap().to_string();
        t.line(l, &ty);
    }
    t.finish()
}

const REFUSED: &str =
    "The user doesn't want to proceed with this tool use. The tool use was rejected.";

#[test]
fn a_whole_transcript_reports_every_outcome_once_in_the_order_the_results_came() {
    let (calls, carry) = read(MAIN);
    assert_eq!(
        outcomes(&calls),
        vec![
            ("Bash", Ok),
            ("Bash", Error),
            ("Bash", Blocked),
            ("Edit", Declined),
            ("Bash", Interrupted),
            ("bash", Unknown),
            ("mcp__claude_ai_Slack__slack_search_public", Ok),
            ("mcp__claude_ai_Gmail__search_threads", Error),
            ("Bash", Error),
            ("Bash", Error),
            ("Bash", Blocked),
            ("Agent", Ok),
            // a foreground sleep Claude Code's own rule refused
            ("Bash", Blocked),
        ]
    );
    // the last call has no result yet: it waits for the next read
    let open = carry.unwrap();
    assert_eq!(open["open"].as_array().unwrap().len(), 1);
    assert_eq!(open["open"][0][0], "t14");
    assert!(open["held"].as_array().unwrap().is_empty());
}

#[test]
fn a_call_has_the_time_it_was_made_and_the_size_of_its_result() {
    let (calls, _) = read(MAIN);
    let at = |s: &str| iso_to_ms(&format!("2026-11-02T{s}.000Z")).unwrap();
    // the agent call was made at 10:01:30 and answered at 10:05:00
    let agent = calls.iter().find(|c| c.tool == "Agent").unwrap();
    assert_eq!(agent.ts, at("10:01:30"));
    assert_eq!(agent.out_bytes, "The failing test is in a.rs".len() as i64);
    // a result that is a list of text blocks counts its text
    let slack = calls.iter().find(|c| c.tool.contains("Slack")).unwrap();
    assert_eq!(slack.out_bytes, "3 results".len() as i64);
}

#[test]
fn only_a_shell_call_has_programs_and_a_heredoc_is_no_command() {
    let (calls, _) = read(MAIN);
    let programs: Vec<(&str, &[String])> = calls
        .iter()
        .filter(|c| !c.programs.is_empty())
        .map(|c| (c.tool.as_str(), c.programs.as_slice()))
        .collect();
    let names: Vec<Vec<&str>> = programs
        .iter()
        .map(|(_, p)| p.iter().map(String::as_str).collect())
        .collect();
    assert_eq!(
        names,
        vec![
            vec!["git", "head"],
            vec!["cat", "python3"],
            vec!["rm", "make"],
            vec!["npm"],
            vec!["(script)", "tail"],
            vec!["git"],
            vec!["ls"],
            vec!["sleep", "echo"],
        ]
    );
    // the ones that started a command: `head` and `tail` only filter a pipe
    let starts: Vec<Vec<&str>> = calls
        .iter()
        .filter(|c| !c.programs.is_empty())
        .map(|c| c.starts.iter().map(String::as_str).collect())
        .collect();
    assert_eq!(
        starts,
        vec![
            vec!["git"],
            vec!["cat", "python3"],
            vec!["rm", "make"],
            vec!["npm"],
            vec!["(script)"],
            vec!["git"],
            vec!["ls"],
            vec!["sleep", "echo"],
        ]
    );
    // a lower-case `bash` is no shell, and no tool but Bash is read for programs
    assert!(calls
        .iter()
        .filter(|c| c.tool != "Bash")
        .all(|c| c.programs.is_empty()));
    let edit = run(&[
        asked("e", "Edit", serde_json::json!({"command": "rm -rf /"})),
        result("e", "ok", false),
    ]);
    assert!(edit.0[0].programs.is_empty() && edit.0[0].starts.is_empty());
}

#[test]
fn a_carry_from_before_starts_were_kept_still_reads() {
    let carry = serde_json::json!({
        "open": [["a", {"ts": 5, "tool": "Bash", "programs": ["git", "head"], "out_bytes": 0}]],
        "held": []
    });
    let mut t = Tools::resume(Some(&carry), false);
    feed(&mut t, result("a", "ok", false).to_string().as_bytes());
    let (calls, _) = t.finish();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].programs, ["git", "head"]);
    assert!(calls[0].starts.is_empty());
}

#[test]
fn every_split_point_gives_the_calls_of_a_whole_read() {
    assert_every_split_matches_whole(MAIN, read_with(false));
    assert_every_split_matches_whole(SUB, read_with(true));
}

#[test]
fn a_result_in_a_later_read_pairs_with_its_call_and_a_waiting_call_survives_the_carry() {
    // the agent call is line 23 and its answer line 30
    let (a, b, carry) = crate::tools::testing::read_in_two(MAIN, 25, read_with(false));
    assert!(!a.iter().any(|c| c.tool == "Agent"));
    assert!(b.iter().any(|c| c.tool == "Agent"));
    assert_eq!(carry.unwrap()["open"][0][0], "t14");
}

#[test]
fn a_result_whose_call_was_read_before_eye_kept_calls_is_left_out() {
    let (calls, carry) = run(&[result("older", "fine", false)]);
    assert!(calls.is_empty() && carry.is_none());
}

#[test]
fn what_makes_a_failed_result_blocked_declined_unknown_or_an_error() {
    for (text, want) in [
        (
            "Permission for this action was denied by the Claude Code classifier.",
            Blocked,
        ),
        (
            "Permission for this command was denied by a built-in safety check.",
            Blocked,
        ),
        (
            "Permission to use Bash with command rm x has been denied.",
            Blocked,
        ),
        ("PreToolUse:Bash hook error: [guard]: no", Blocked),
        (
            "<tool_use_error>Blocked: sleep 5 followed by: tail -5 x. Foreground sleep is blocked; use the Monitor tool.</tool_use_error>",
            Blocked,
        ),
        (
            "<tool_use_error>Error: No such tool available: bash</tool_use_error>",
            Unknown,
        ),
        ("Exit code 1", Error),
        (
            "<tool_use_error>File has not been read yet.</tool_use_error>",
            Error,
        ),
        (
            "<tool_use_error>InputValidationError: x</tool_use_error>",
            Error,
        ),
        ("timeout of 30000ms exceeded", Error),
        ("", Error),
    ] {
        let (calls, _) = run(&[
            asked("a", "Bash", serde_json::json!({"command": "x"})),
            result("a", text, true),
        ]);
        assert_eq!(calls.len(), 1, "{text}");
        assert_eq!(calls[0].outcome, want, "{text}");
    }
}

#[test]
fn a_failed_command_that_says_permission_denied_or_rejected_is_an_error_not_a_block() {
    for text in NOT_BLOCKED
        .iter()
        .chain(crate::turns::testing::NOT_REFUSALS.iter())
    {
        let (calls, carry) = run(&[
            asked("a", "Bash", serde_json::json!({"command": "x"})),
            result("a", text, true),
        ]);
        assert_eq!(calls[0].outcome, Error, "{text}");
        assert!(carry.is_none(), "{text}");
        assert!(!is_refused(text) && !is_declined(text), "{text}");
    }
}

#[test]
fn the_words_of_a_refusal_count_only_when_the_agent_wrote_them_as_an_error() {
    // not an error: nothing was refused
    let (calls, _) = run(&[
        asked("a", "Bash", serde_json::json!({"command": "cat notes"})),
        result(
            "a",
            "Permission for this action was denied by the Claude Code classifier.",
            false,
        ),
    ]);
    assert_eq!(calls[0].outcome, Ok);
    // an MCP server's own error that mentions denial is an error
    let (calls, _) = run(&[
        asked("a", "mcp__s__t", serde_json::json!({})),
        result(
            "a",
            "Error: access denied; the request is not allowed",
            true,
        ),
    ]);
    assert_eq!(calls[0].outcome, Error);
    // the words in the middle of a result are not at its start
    let (calls, _) = run(&[
        asked("a", "Bash", serde_json::json!({"command": "x"})),
        result(
            "a",
            "Exit code 1\nPermission for this action was denied by the proxy",
            true,
        ),
    ]);
    assert_eq!(calls[0].outcome, Error);
}

#[test]
fn a_refusal_is_declined_when_the_agent_goes_on_and_interrupted_when_the_notice_follows() {
    let go_on = asked("b", "Bash", serde_json::json!({"command": "ls"}));
    let notice = line(
        serde_json::json!([{"type": "text", "text": "[Request interrupted by user for tool use]"}]),
    );
    let typed = line(serde_json::json!("use rg instead"));
    let refused = |id: &str| result(id, REFUSED, true);
    let call = |id: &str| asked(id, "Bash", serde_json::json!({"command": "make"}));

    // the agent goes on
    let (calls, _) = run(&[call("a"), refused("a"), go_on.clone()]);
    assert_eq!(outcomes(&calls), vec![("Bash", Declined)]);
    // the notice follows (a snapshot line may sit between them: only messages count)
    let snapshot = serde_json::json!({"type": "file-history-snapshot", "messageId": "m"});
    let (calls, _) = run(&[call("a"), refused("a"), snapshot, notice.clone()]);
    assert_eq!(outcomes(&calls), vec![("Bash", Interrupted)]);
    // you typed something instead
    let (calls, _) = run(&[call("a"), refused("a"), typed]);
    assert_eq!(outcomes(&calls), vec![("Bash", Declined)]);
    // several calls refused at once, then one notice: all of them were stopped
    let (calls, _) = run(&[
        call("a"),
        call("b"),
        refused("a"),
        refused("b"),
        notice.clone(),
    ]);
    assert_eq!(
        outcomes(&calls),
        vec![("Bash", Interrupted), ("Bash", Interrupted)]
    );
    // the notice in the same line as the result
    let both = line(serde_json::json!([
        {"type": "tool_result", "tool_use_id": "a", "is_error": true, "content": REFUSED},
        {"type": "text", "text": "[Request interrupted by user for tool use]"}
    ]));
    let (calls, _) = run(&[call("a"), both]);
    assert_eq!(outcomes(&calls), vec![("Bash", Interrupted)]);
    // a comment typed beside the result
    let comment = line(serde_json::json!([
        {"type": "tool_result", "tool_use_id": "a", "is_error": true, "content": REFUSED},
        {"type": "text", "text": "use rg instead"}
    ]));
    let (calls, _) = run(&[call("a"), comment]);
    assert_eq!(outcomes(&calls), vec![("Bash", Declined)]);
}

#[test]
fn a_refusal_nothing_follows_waits_in_the_carry_and_is_settled_by_the_next_read() {
    let lines = [
        asked("a", "Bash", serde_json::json!({"command": "make"})),
        result("a", REFUSED, true),
    ];
    let (calls, carry) = run(&lines);
    // counted as declined for now, and carried
    assert_eq!(outcomes(&calls), vec![("Bash", Declined)]);
    assert!(calls[0].provisional);
    let carry = carry.unwrap();
    assert_eq!(carry["held"].as_array().unwrap().len(), 1);
    // the next read finds the notice, and reports the call again with its outcome
    let mut t = Tools::resume(Some(&carry), false);
    let notice = line(
        serde_json::json!([{"type": "text", "text": "[Request interrupted by user for tool use]"}]),
    );
    t.line(&notice, "user");
    let (calls, carry) = t.finish();
    assert_eq!(outcomes(&calls), vec![("Bash", Interrupted)]);
    assert!(!calls[0].provisional);
    assert!(carry.is_none());
}

#[test]
fn a_line_of_harness_text_does_not_answer_a_refusal() {
    let mut meta = line(serde_json::json!("<system-reminder>x</system-reminder>"));
    meta["isMeta"] = serde_json::json!(true);
    let (calls, carry) = run(&[
        asked("a", "Bash", serde_json::json!({"command": "make"})),
        result("a", REFUSED, true),
        meta,
    ]);
    // still the refusal the transcript ends on: provisional, and carried
    assert!(calls.iter().all(|c| c.provisional) && calls.len() == 1);
    assert!(carry.is_some());
}

#[test]
fn side_chain_lines_of_a_session_are_the_sub_agents_and_a_sub_agents_own_file_counts_them() {
    let mut call = asked("a", "Bash", serde_json::json!({"command": "ls"}));
    call["isSidechain"] = serde_json::json!(true);
    let mut done = result("a", "ok", false);
    done["isSidechain"] = serde_json::json!(true);
    let lines = [call, done];
    assert!(run(&lines).0.is_empty());
    let mut t = Tools::resume(None, true);
    for l in &lines {
        t.line(l, l["type"].as_str().unwrap());
    }
    assert_eq!(outcomes(&t.finish().0), vec![("Bash", Ok)]);
}

#[test]
fn a_session_with_more_waiting_calls_than_it_can_carry_drops_the_oldest() {
    let mut lines: Vec<Value> = (0..OPEN_CAP + 5)
        .map(|i| asked(&format!("c{i}"), "Read", serde_json::json!({})))
        .collect();
    let (_, carry) = run(&lines);
    let open = &carry.unwrap()["open"];
    assert_eq!(open.as_array().unwrap().len(), OPEN_CAP);
    assert_eq!(open[0][0], "c5");
    // the dropped call's result is left out; a kept one pairs
    lines.push(result("c0", "x", false));
    lines.push(result("c9", "x", false));
    assert_eq!(run(&lines).0.len(), 1);
}

#[test]
fn only_lines_that_can_matter_are_parsed_until_a_refusal_waits() {
    let t = Tools::resume(None, false);
    assert!(
        !t.wants(br#"{"type":"assistant","message":{"content":[{"type":"text","text":"hi"}]}}"#)
    );
    assert!(
        t.wants(br#"{"type":"assistant","message":{"content":[{"type":"tool_use","id":"a"}]}}"#)
    );
    assert!(t.wants(br#"{"type":"user","message":{"content":[{"type":"tool_result"}]}}"#));
    assert!(t.wants(b"[Request interrupted by user for tool use]"));
    let (_, carry) = run(&[
        asked("a", "Bash", serde_json::json!({"command": "x"})),
        result("a", REFUSED, true),
    ]);
    let waiting = Tools::resume(carry.as_ref(), false);
    assert!(waiting
        .wants(br#"{"type":"assistant","message":{"content":[{"type":"text","text":"hi"}]}}"#));
    assert!(!waiting.wants(br#"{"type":"file-history-snapshot","messageId":"m"}"#));
}

#[test]
fn the_whole_file_reader_matches_the_streaming_one() {
    let dir = tempfile::tempdir().unwrap();
    for (text, name, sub) in [
        (MAIN, "main.jsonl", false),
        (SUB, "subagents/a.jsonl", true),
    ] {
        let p = dir.path().join(name);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(&p, text).unwrap();
        assert_eq!(
            read_calls(&p).unwrap(),
            read_with(sub)(None, text).0,
            "{name}"
        );
    }
}

#[test]
fn a_whole_read_counts_a_refusal_the_file_ends_on_as_declined_and_the_scan_keeps_carrying_it() {
    // `p5_a_decline_at_the_end_of_the_file_is_never_counted` of the v0.6 review: you said no and
    // closed the session, so no message follows to tell declined from interrupted.
    let lines = [
        asked("a", "Bash", serde_json::json!({"command": "rm -rf build"})),
        result("a", REFUSED, true),
    ];
    let text: String = lines.iter().map(|l| format!("{l}\n")).collect();
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join("s1.jsonl");
    std::fs::write(&p, &text).unwrap();
    let calls = read_calls(&p).unwrap();
    assert_eq!(outcomes(&calls), vec![("Bash", Declined)]);
    assert!(calls[0].provisional, "the next message may still change it");
    assert_eq!(calls[0].programs, vec!["rm"]);
    // the scan that read to the same end reports it the same way, once, and keeps carrying it
    let (calls, carry) = read(&text);
    assert_eq!(outcomes(&calls), vec![("Bash", Declined)]);
    assert!(calls[0].provisional);
    let carry = carry.unwrap();
    assert_eq!(carry["held"].as_array().unwrap().len(), 1);
    let (again, _) = read_with(false)(Some(&carry), "");
    assert!(
        again.is_empty(),
        "a read that finds nothing new reports nothing: {again:?}"
    );
    // once the file goes on, a whole read gives the call its real outcome, and nothing is provisional
    let notice = line(
        serde_json::json!([{"type": "text", "text": "[Request interrupted by user for tool use]"}]),
    );
    std::fs::write(&p, format!("{text}{notice}\n")).unwrap();
    let calls = read_calls(&p).unwrap();
    assert_eq!(outcomes(&calls), vec![("Bash", Interrupted)]);
    assert!(!calls[0].provisional);
}

#[test]
fn a_refusal_the_text_ends_on_is_reported_ahead_once_whatever_the_split() {
    let snapshot = serde_json::json!({"type": "file-history-snapshot", "messageId": "m"});
    let notice = line(
        serde_json::json!([{"type": "text", "text": "[Request interrupted by user for tool use]"}]),
    );
    let before = [
        asked("a", "Read", serde_json::json!({})),
        result("a", "x", false),
        asked("b", "Bash", serde_json::json!({"command": "make"})),
        result("b", REFUSED, true),
        snapshot,
    ];
    let text = |lines: &[Value]| -> String { lines.iter().map(|l| format!("{l}\n")).collect() };
    let ends = text(&before);
    assert_every_split_matches_whole(&ends, read_with(false));
    let (whole, _) = read(&ends);
    assert_eq!(whole.iter().filter(|c| c.provisional).count(), 1);
    // the reads of every split report it once between them, never twice
    let lines: Vec<&str> = ends.lines().collect();
    for at in 1..lines.len() {
        let (a, b, _) = crate::tools::testing::read_in_two(&ends, at, read_with(false));
        let provisional = a.iter().chain(&b).filter(|c| c.provisional).count();
        assert_eq!(provisional, 1, "split after line {at}");
    }
    // the notice then settles it: Interrupted once, and nothing provisional is left in the carry
    let all = text(&[&before[..], &[notice]].concat());
    assert_every_split_matches_whole(&all, read_with(false));
    let (done, carry) = read(&all);
    assert_eq!(outcomes(&done), vec![("Read", Ok), ("Bash", Interrupted)]);
    assert!(carry.is_none());
    assert!(done.iter().all(|c| !c.provisional));
}

#[test]
fn a_carry_from_rc1_holds_its_refusal_as_already_reported_and_a_new_one_is_not() {
    // rc.1 wrote `held` calls without `reported`: a whole read counts them, so no read says it twice
    let carry = serde_json::json!({"open": [], "held": [
        {"ts": 1, "tool": "Bash", "programs": [], "starts": [], "out_bytes": 0}]});
    let (calls, _) = read_with(false)(Some(&carry), "");
    assert!(calls.is_empty(), "{calls:?}");
    // a call that waited for its result in an rc.1 carry, and is refused now, is reported
    let carry = serde_json::json!({"open": [["a",
        {"ts": 1, "tool": "Bash", "programs": [], "starts": [], "out_bytes": 0}]], "held": []});
    let text = format!("{}\n", result("a", REFUSED, true));
    let (calls, _) = read_with(false)(Some(&carry), &text);
    assert_eq!(outcomes(&calls), vec![("Bash", Declined)]);
    assert!(calls[0].provisional);
}

#[test]
fn only_a_refusal_the_file_ends_on_is_provisional() {
    let refused = |id: &str| result(id, REFUSED, true);
    let call = |id: &str| asked(id, "Bash", serde_json::json!({"command": "make"}));
    let read_whole = |lines: &[Value]| {
        let text: String = lines.iter().map(|l| format!("{l}\n")).collect();
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("s1.jsonl");
        std::fs::write(&p, text).unwrap();
        read_calls(&p).unwrap()
    };
    // several refused at once, the file ends: every one of them waits for the notice
    let calls = read_whole(&[call("a"), call("b"), refused("a"), refused("b")]);
    assert_eq!(
        calls.iter().map(|c| c.provisional).collect::<Vec<_>>(),
        [true, true]
    );
    // an agent that went on, a call that ran, a block: none is
    let go_on = asked("c", "Bash", serde_json::json!({"command": "ls"}));
    let calls = read_whole(&[
        call("a"),
        refused("a"),
        go_on,
        call("d"),
        result("d", "Permission for this action was denied by a rule", true),
    ]);
    assert_eq!(
        outcomes(&calls),
        vec![("Bash", Declined), ("Bash", Blocked)]
    );
    assert!(calls.iter().all(|c| !c.provisional));
}

#[test]
fn a_sub_agents_transcript_is_read_as_the_sub_agents_even_in_its_own_read() {
    let (calls, carry) = read_with(true)(None, SUB);
    assert_eq!(
        outcomes(&calls),
        vec![("Bash", Ok), ("Read", Ok), ("WebSearch", Error)]
    );
    assert_eq!(carry.unwrap()["open"][0][0], "s4");
    // read as a session's own transcript, none of it counts
    assert!(read(SUB).0.is_empty());
}

/// A sub-agent's file read as the scanner reads it: from the marker of the last read, which holds
/// the calls still waiting.
fn read_sub_in_two(at: usize) -> (Vec<ToolCall>, Vec<ToolCall>, String) {
    use crate::agents::{Agent, LastRead, Source, Stamp};
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join("agent-1.jsonl");
    let lines: Vec<&str> = SUB.lines().collect();
    let claude = super::super::Claude::new(dir.path().to_path_buf());
    std::fs::write(&p, lines[..at].join("\n") + "\n").unwrap();
    let first_stamp = Stamp::of_file(&p).unwrap();
    let first = claude
        .read_usage(
            &Source {
                path: p.clone(),
                stamp: first_stamp,
            },
            None,
            None,
        )
        .unwrap();
    assert!(first.replaces);
    std::fs::write(&p, SUB).unwrap();
    let second = claude
        .read_usage(
            &Source {
                path: p.clone(),
                stamp: Stamp::of_file(&p).unwrap(),
            },
            Some(LastRead {
                marker: &first.marker,
                stamp: first_stamp,
            }),
            first.last_id.clone(),
        )
        .unwrap();
    assert!(!second.replaces, "it went on from the marker");
    (first.tool_calls, second.tool_calls, second.marker)
}

#[test]
fn a_sub_agents_transcript_read_in_two_goes_pairs_a_call_across_the_marker() {
    let (whole, carry) = read_with(true)(None, SUB);
    let end = SUB.len();
    for at in 1..SUB.lines().count() {
        let (mut a, b, marker) = read_sub_in_two(at);
        a.extend(b);
        assert_eq!(a, whole, "split after line {at}");
        // the marker of the last read holds the offset and the call still waiting
        let (offset, rest) = marker.split_once(';').unwrap();
        assert_eq!(offset.parse::<usize>().unwrap(), end);
        assert_eq!(
            serde_json::from_str::<Value>(rest).unwrap(),
            carry.clone().unwrap()
        );
    }
}

#[test]
fn a_marker_from_before_calls_were_kept_is_a_plain_offset_and_still_reads_on() {
    use crate::agents::{Agent, LastRead, Source, Stamp};
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join("agent-1.jsonl");
    std::fs::write(&p, SUB).unwrap();
    let stamp = Stamp::of_file(&p).unwrap();
    let claude = super::super::Claude::new(dir.path().to_path_buf());
    let read = claude
        .read_usage(
            &Source {
                path: p.clone(),
                stamp,
            },
            Some(LastRead {
                marker: &SUB.len().to_string(),
                stamp,
            }),
            None,
        )
        .unwrap();
    assert!(!read.replaces && read.tool_calls.is_empty());
    // nothing waits, so the marker stays a plain offset
    assert_eq!(read.marker, SUB.len().to_string());
}
