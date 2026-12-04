use super::event::{argv_command, line_type, prompt_text};
use super::patch::patch_dirs;
use super::reader::{Carry, Parsed, Reader};
use super::*;
use crate::agents::ParseOpts;
use serde_json::{json, Value};
use std::collections::HashSet;

fn opts<'a>(job_tokens: &'a HashSet<String>) -> ParseOpts<'a> {
    ParseOpts {
        job_tokens,
        ignore_dirs: &[],
        since: None,
        carry: None,
        last_msg_id: None,
    }
}

fn read(lines: &[Value]) -> Parsed {
    let jt = HashSet::new();
    let o = opts(&jt);
    let mut r = Reader::new("s1", &o, false);
    for l in lines {
        r.line(l.to_string().as_bytes());
    }
    r.finish(0, 0)
}

fn ev(kind: &str, payload: Value) -> Value {
    json!({"timestamp": "2026-11-09T14:00:00.000Z", "type": kind, "payload": payload})
}

#[test]
fn a_prompt_is_only_what_the_user_typed() {
    assert_eq!(prompt_text("  fix it  ").as_deref(), Some("fix it"));
    assert_eq!(
        prompt_text("# Context from my IDE setup:\n\n## Open tabs: a.py\n\n## My request for Codex:\nfix it")
            .as_deref(),
        Some("fix it")
    );
    for injected in [
        "# AGENTS.md instructions for /x\n\n<INSTRUCTIONS>...",
        "<environment_context>\n  <cwd>/x</cwd>",
        "<user_shell_command>\nls",
        "<turn_aborted>\nThe user interrupted",
        "<subagent_notification>{}",
        "<skill>\n<name>x</name>",
        "<model_switch>\nnew model",
        "<current_time_reminder>2026",
        "<codex_internal_context version=1>",
        "   ",
        "# Context from my IDE setup:\n\n## My request for Codex:\n",
    ] {
        assert_eq!(prompt_text(injected), None, "{injected}");
    }
}

#[test]
fn both_dialects_give_the_same_events() {
    let legacy = decode(&ev(
        "event_msg",
        json!({"type": "user_message", "message": "hello", "kind": "plain"}),
    ));
    let paginated = decode(&ev(
        "event_msg",
        json!({"type": "item_completed", "turn_id": "t", "item": {"type": "UserMessage", "id": "u", "content": [{"type": "text", "text": "hello"}]}}),
    ));
    assert_eq!(legacy, Event::Prompt("hello".into()));
    assert_eq!(paginated, legacy);
    let legacy = decode(&ev(
        "event_msg",
        json!({"type": "agent_message", "message": "done"}),
    ));
    let paginated = decode(&ev(
        "event_msg",
        json!({"type": "item_completed", "item": {"type": "AgentMessage", "phase": "final_answer", "content": [{"type": "Text", "text": "done"}]}}),
    ));
    assert_eq!(legacy, Event::Reply("done".into()));
    assert_eq!(paginated, legacy);
    // the model's own copy of the conversation is not read for text
    for (role, kind) in [("user", "input_text"), ("assistant", "output_text")] {
        let e = decode(&ev(
            "response_item",
            json!({"type": "message", "role": role, "content": [{"type": kind, "text": "x"}]}),
        ));
        assert_eq!(e, Event::Other, "{role}");
    }
    // a prompt of images only is empty
    let e = decode(&ev(
        "event_msg",
        json!({"type": "user_message", "message": "", "images": ["data:image/png;base64,AAA"]}),
    ));
    assert_eq!(e, Event::Other);
}

#[test]
fn tools_are_read_by_what_they_do_not_by_one_name() {
    let call = |name: &str, args: Value| {
        decode(&ev(
            "response_item",
            json!({"type": "function_call", "name": name, "arguments": args.to_string(), "call_id": "c"}),
        ))
    };
    let shell = |cmd: &str| Event::Call {
        id: "c".into(),
        tool: Tool::Shell(cmd.into()),
    };
    assert_eq!(
        call("exec_command", json!({"cmd": "ls -la"})),
        shell("ls -la")
    );
    assert_eq!(call("shell_command", json!({"command": "ls"})), shell("ls"));
    assert_eq!(
        call("shell", json!({"command": ["bash", "-lc", "git status"]})),
        shell("git status")
    );
    assert_eq!(
        call("shell", json!({"command": ["ls", "-l"]})),
        shell("ls -l")
    );
    assert!(matches!(
        call("exec_command", json!({"cmd": "apply_patch <<'EOF'\n*** Begin Patch\n*** Add File: a\n*** End Patch\nEOF"})),
        Event::Call { tool: Tool::Patch(p), .. } if p.starts_with("*** Begin Patch")
    ));
    assert!(matches!(
        call(
            "apply_patch",
            json!({"input": "*** Begin Patch\n*** End Patch"})
        ),
        Event::Call {
            tool: Tool::Patch(_),
            ..
        }
    ));
    let mcp = decode(&ev(
        "response_item",
        json!({"type": "function_call", "name": "exec_command", "namespace": "mcp__x", "arguments": "{\"cmd\":\"ls\"}", "call_id": "c"}),
    ));
    assert_eq!(
        mcp,
        Event::Call {
            id: "c".into(),
            tool: Tool::Other
        }
    );
    let local = decode(&ev(
        "response_item",
        json!({"type": "local_shell_call", "call_id": "c", "status": "completed", "action": {"type": "exec", "command": ["bash", "-lc", "pwd"]}}),
    ));
    assert_eq!(local, shell("pwd"));
    let broken = decode(&ev(
        "response_item",
        json!({"type": "function_call", "name": "exec_command", "arguments": "{oops", "call_id": "c"}),
    ));
    assert_eq!(
        broken,
        Event::Call {
            id: "c".into(),
            tool: Tool::Other
        }
    );
}

/// A line of a paginated rollout: the envelope has an `ordinal`.
fn pg(kind: &str, payload: Value) -> Value {
    json!({"timestamp": "2026-11-10T07:00:00.000Z", "ordinal": 3, "type": kind, "payload": payload})
}

fn item(item: Value) -> Value {
    pg(
        "event_msg",
        json!({"type": "item_completed", "turn_id": "t", "item": item}),
    )
}

#[test]
fn tool_items_are_read_as_one_record_with_their_result() {
    let command = decode(&item(json!({
        "type": "CommandExecution", "command": ["/bin/zsh", "-lc", "sed -n '1,200p' calc.py"],
        "cwd": "file:///w/demo", "status": "completed", "aggregated_output": "def add(a, b):\n", "exit_code": 0
    })));
    assert_eq!(
        command,
        Event::Done {
            tool: Tool::Shell("sed -n '1,200p' calc.py".into()),
            output: "def add(a, b):\n".into(),
            exit: Some(0)
        }
    );
    let argv = decode(&item(
        json!({"type": "CommandExecution", "command": ["ls", "-l"]}),
    ));
    assert!(matches!(argv, Event::Done { tool: Tool::Shell(c), exit: None, .. } if c == "ls -l"));
    let files = decode(&item(json!({
        "type": "FileChange", "status": "completed",
        "changes": {"/w/a.py": {"type": "update", "unified_diff": "@@", "move_path": "/w/b.py"}, "/w/c.py": {"type": "add"}}
    })));
    assert_eq!(
        files,
        Event::Done {
            tool: Tool::Files(vec!["/w/a.py".into(), "/w/b.py".into(), "/w/c.py".into()]),
            output: String::new(),
            exit: None
        }
    );
    let declined = decode(&item(
        json!({"type": "FileChange", "status": "declined", "changes": {"/w/a.py": {"type": "add"}}}),
    ));
    assert!(matches!(declined, Event::Done { tool: Tool::Files(f), .. } if f.is_empty()));
    let named = |v: Value| match decode(&item(v)) {
        Event::Done {
            tool: Tool::Named(n),
            ..
        } => n,
        e => panic!("{e:?}"),
    };
    assert_eq!(
        named(
            json!({"type": "McpToolCall", "server": "jira", "tool": "get_issue", "arguments": {}})
        ),
        "mcp jira.get_issue"
    );
    assert_eq!(
        named(json!({"type": "WebSearch", "query": "rust flock", "action": {"type": "search"}})),
        "web search rust flock"
    );
    assert_eq!(
        decode(&item(json!({"type": "Reasoning", "summary": []}))),
        Event::Other
    );
    assert_eq!(
        decode(&item(json!({"type": "CommandExecution", "command": []}))),
        Event::Other
    );
}

#[test]
fn a_pull_request_an_mcp_server_opened_is_found_in_its_result() {
    let p = read(&[
        item(
            json!({"type": "McpToolCall", "server": "github", "tool": "create_pull_request",
            "status": "completed", "arguments": {"title": "see https://github.com/org/app/pull/1"},
            "result": {"content": [{"type": "text", "text": "created https://github.com/org/app/pull/7"}]}}),
        ),
        item(
            json!({"type": "McpToolCall", "server": "jira", "tool": "get_issue", "status": "completed",
            "result": {"content": [{"type": "text", "text": "https://acme.atlassian.net/browse/APP-9"}]}}),
        ),
        item(
            json!({"type": "DynamicToolCall", "tool": "open_pr", "status": "completed",
            "content_items": [{"type": "inputText", "text": "https://github.com/org/app/pull/8"}]}),
        ),
        item(
            json!({"type": "McpToolCall", "server": "github", "tool": "list_issues", "status": "failed",
            "error": {"message": "denied"}}),
        ),
    ]);
    let prs: Vec<&str> = p
        .delta
        .outputs
        .iter()
        .filter(|o| o.kind == "pr")
        .map(|o| o.value.as_str())
        .collect();
    assert_eq!(
        prs,
        [
            "https://github.com/org/app/pull/7",
            "https://github.com/org/app/pull/8"
        ],
        "the arguments are not read"
    );
    assert_eq!(
        p.delta.jira_hosts.get("APP").map(String::as_str),
        Some("acme.atlassian.net")
    );
}

#[test]
fn a_shell_wrapper_is_taken_off_only_for_a_shell() {
    let argv = |w: &[&str]| argv_command(&w.iter().map(|s| json!(s)).collect::<Vec<_>>());
    assert_eq!(argv(&["/bin/zsh", "-lc", "git status"]), "git status");
    assert_eq!(argv(&["bash", "-c", "ls", "arg0"]), "ls");
    assert_eq!(
        argv(&["python3", "-c", "print('git commit')"]),
        "python3 -c print('git commit')"
    );
    assert_eq!(argv(&["ls", "-la"]), "ls -la");
}

#[test]
fn a_paginated_tool_call_counts_once_though_the_file_records_it_twice() {
    // the raw call and its output (what the model saw) next to the item that says what ran
    let p = read(&[
        pg(
            "response_item",
            json!({"type": "function_call", "name": "exec_command", "call_id": "c",
                   "arguments": json!({"cmd": "git commit -m \"Add it\""}).to_string()}),
        ),
        pg(
            "response_item",
            json!({"type": "function_call_output", "call_id": "c", "output": "Process exited with code 0\nOutput:\n[main 1a2b3c4] Add it\n"}),
        ),
        item(
            json!({"type": "CommandExecution", "command": ["/bin/zsh", "-lc", "git commit -m \"Add it\""],
                    "status": "completed", "aggregated_output": "[main 1a2b3c4] Add it\n", "exit_code": 0}),
        ),
        pg(
            "response_item",
            json!({"type": "custom_tool_call", "name": "apply_patch", "call_id": "p",
                   "input": "*** Begin Patch\n*** Add File: src/a.rs\n*** End Patch"}),
        ),
        item(
            json!({"type": "FileChange", "status": "completed", "changes": {"/w/app/src/a.rs": {"type": "add"}}}),
        ),
    ]);
    let outs: Vec<(&str, &str)> = p
        .delta
        .outputs
        .iter()
        .map(|o| (o.kind, o.value.as_str()))
        .collect();
    assert_eq!(outs, [("commit", "1a2b3c4")]);
    assert_eq!(p.delta.folders.get("/w/app/src"), Some(&1));
    assert_eq!(p.delta.folders.len(), 1);
}

#[test]
fn what_a_paginated_command_printed_is_scanned_and_a_failed_commit_is_not_one() {
    let run = |cmd: &str, out: &str, exit: i64| {
        item(
            json!({"type": "CommandExecution", "command": ["/bin/zsh", "-lc", cmd],
                    "status": "completed", "aggregated_output": out, "exit_code": exit}),
        )
    };
    let p = read(&[
        run("git commit -m \"Nothing\"", "nothing to commit\n", 1),
        run("git commit -q -m \"Quiet\"", "", 0),
        run(
            "gh pr create --fill",
            "https://github.com/org/app/pull/42\n",
            0,
        ),
        run("git push && echo git commit", "Everything up-to-date\n", 0),
    ]);
    let got: Vec<(&str, &str)> = p
        .delta
        .outputs
        .iter()
        .map(|o| (o.kind, o.value.as_str()))
        .collect();
    assert_eq!(
        got,
        [
            ("commit", "Quiet"),
            ("pr", "https://github.com/org/app/pull/42")
        ]
    );
}

#[test]
fn a_code_mode_program_of_a_rollout_without_items_is_read_for_what_it_runs() {
    let exec = |id: &str, js: &str| {
        ev(
            "response_item",
            json!({"type": "custom_tool_call", "name": "exec", "call_id": id, "input": js}),
        )
    };
    let result = |id: &str, text: &str| {
        ev(
            "response_item",
            json!({"type": "custom_tool_call_output", "call_id": id, "output": [{"type": "input_text", "text": text}]}),
        )
    };
    let p = read(&[
        ev("turn_context", json!({"cwd": "/w/app"})),
        exec(
            "1",
            r#"const r = await tools.exec_command({cmd:"git commit -m \"Add it\""}); text(r.output);"#,
        ),
        result("1", "Script completed\nOutput:\n[main 1a2b3c4] Add it\n"),
        exec(
            "2",
            r#"text(await tools.apply_patch("*** Begin Patch\n*** Update File: src/a.rs\n*** End Patch"))"#,
        ),
        exec("3", "const cmd = pick(); await tools.exec_command({cmd});"),
    ]);
    let outs: Vec<(&str, &str)> = p
        .delta
        .outputs
        .iter()
        .map(|o| (o.kind, o.value.as_str()))
        .collect();
    assert_eq!(outs, [("commit", "1a2b3c4")]);
    assert_eq!(p.delta.folders.get("/w/app/src"), Some(&1));
    let unreadable = decode(&exec(
        "3",
        "const cmd = pick(); await tools.exec_command({cmd});",
    ));
    assert_eq!(
        unreadable,
        Event::Call {
            id: "3".into(),
            tool: Tool::Script(vec![])
        }
    );
}

#[test]
fn a_legacy_patch_writes_where_the_turn_was_and_an_item_writes_where_it_says() {
    let patch = "*** Begin Patch\n*** Update File: src/a.rs\n*** End Patch";
    let legacy = read(&[
        ev("turn_context", json!({"cwd": "/w/app"})),
        ev(
            "response_item",
            json!({"type": "custom_tool_call", "name": "apply_patch", "call_id": "p", "input": patch}),
        ),
    ]);
    assert_eq!(legacy.delta.folders.get("/w/app/src"), Some(&1));
    let paginated = read(&[
        pg("turn_context", json!({"cwd": "/w/app"})),
        item(json!({"type": "FileChange", "changes": {"/w/other/b.rs": {"type": "update"}}})),
    ]);
    assert_eq!(paginated.delta.folders.get("/w/other"), Some(&1));
    assert_eq!(paginated.delta.folders.len(), 1);
}

#[test]
fn a_command_result_carries_its_exit_code_in_either_form() {
    assert_eq!(
        exit_code("Chunk ID: a\nWall time: 0.1 seconds\nProcess exited with code 2\nOutput:\nboom"),
        Some(2)
    );
    assert_eq!(
        exit_code(r#"{"output":"x","metadata":{"exit_code":1,"duration_seconds":0.1}}"#),
        Some(1)
    );
    assert_eq!(
        exit_code(
            "Chunk ID: a\nProcess running with session ID 7\nOutput:\nProcess exited with code 9"
        ),
        None,
        "the words in the output are not the exit code"
    );
    assert_eq!(exit_code("plain text"), None);
}

#[test]
fn the_total_is_the_last_one_and_never_a_sum() {
    let u = |i, c, o| json!({"input_tokens": i, "cached_input_tokens": c, "cache_write_input_tokens": 0, "output_tokens": o, "reasoning_output_tokens": 0, "total_tokens": i + o});
    let count = |total: Value| {
        ev(
            "event_msg",
            json!({"type": "token_count", "info": {"total_token_usage": total, "last_token_usage": u(1, 0, 1), "model_context_window": 1}}),
        )
    };
    let p = read(&[
        ev("event_msg", json!({"type": "token_count", "info": null})),
        count(u(100, 40, 10)),
        count(u(300, 200, 30)),
        ev("event_msg", json!({"type": "token_count", "info": null})),
    ]);
    let t = p.delta.usage;
    assert_eq!((t.input, t.cache_read, t.output), (100, 200, 30));
    assert!(!p.restart);
}

#[test]
fn a_token_total_that_went_down_asks_for_a_fresh_read() {
    let carry = serde_json::to_value(Carry {
        cwd: Some("/x".into()),
        total: Some(Usage {
            input: 500,
            cached: 0,
            cache_write: 0,
            output: 50,
        }),
        model: None,
        commits: vec![],
        background: None,
        turns: None,
        tools: None,
    })
    .unwrap();
    let jt = HashSet::new();
    let mut o = opts(&jt);
    o.carry = Some(&carry);
    let mut r = Reader::new("s1", &o, true);
    r.line(
        ev(
            "event_msg",
            json!({"type": "token_count", "info": {"total_token_usage": {"input_tokens": 10, "cached_input_tokens": 0, "cache_write_input_tokens": 0, "output_tokens": 1, "reasoning_output_tokens": 0, "total_tokens": 11}}}),
        )
        .to_string()
        .as_bytes(),
    );
    assert!(r.finish(0, 0).restart);
}

#[test]
fn only_a_commit_that_succeeded_is_an_output() {
    let call = |id: &str, cmd: &str| {
        ev(
            "response_item",
            json!({"type": "function_call", "name": "exec_command", "arguments": json!({"cmd": cmd}).to_string(), "call_id": id}),
        )
    };
    let out = |id: &str, text: &str| {
        ev(
            "response_item",
            json!({"type": "function_call_output", "call_id": id, "output": text}),
        )
    };
    let p = read(&[
        call("1", "git commit -m \"Add it\""),
        out(
            "1",
            "Process exited with code 0\nOutput:\n[main 1a2b3c4] Add it\n",
        ),
        call("2", "git commit -m \"Nothing\""),
        out(
            "2",
            "Process exited with code 1\nOutput:\nnothing to commit\n",
        ),
        call("3", "git commit -q -m \"Quiet\""),
        out("3", "Process exited with code 0\nOutput:\n"),
        call("4", "echo git commit"),
        out("4", "Process exited with code 0\nOutput:\ngit commit\n"),
    ]);
    let got: Vec<(&str, &str)> = p
        .delta
        .outputs
        .iter()
        .map(|o| (o.kind, o.value.as_str()))
        .collect();
    assert_eq!(got, [("commit", "1a2b3c4"), ("commit", "Quiet")]);
}

#[test]
fn a_patch_writes_in_the_folders_of_its_files() {
    let patch = "*** Begin Patch\n*** Update File: src/a.rs\n@@\n-x\n+y\n*** Add File: src/b.rs\n+z\n*** Delete File: docs/c.md\n*** Update File: /abs/d.rs\n*** Move to: ../other/e.rs\n*** End Patch";
    assert_eq!(
        patch_dirs(patch, Some("/w/app")),
        ["/w/app/src", "/w/app/docs", "/abs", "/w/other"]
    );
    assert_eq!(patch_dirs(patch, None), ["/abs"]);
    assert!(patch_dirs("no files here", Some("/w")).is_empty());
}

#[test]
fn a_forks_inherited_meta_does_not_give_the_folder() {
    let meta = |id: &str, cwd: &str| {
        ev(
            "session_meta",
            json!({"id": id, "cwd": cwd, "git": {"branch": "PROJ-5-x"}}),
        )
    };
    let p = read(&[meta("PARENT", "/parent"), meta("S1", "/mine")]);
    assert_eq!(p.delta.cwd.as_deref(), Some("/mine"));
    assert_eq!(p.delta.branch.as_deref(), Some("PROJ-5-x"));
    assert!(p.delta.jira_branch_prefixes.contains("PROJ"));
    let head = read(&[ev(
        "session_meta",
        json!({"id": "S1", "cwd": "/w", "git": {"branch": "HEAD"}}),
    )]);
    assert_eq!(head.delta.branch, None);
}

#[test]
fn lines_of_kinds_eye_does_not_read_are_skipped_before_parsing() {
    assert_eq!(
        line_type(br#"{"timestamp":"2026-11-09T14:00:00.000Z","ordinal":7,"type":"world_state","payload":{}}"#),
        Some("world_state")
    );
    assert_eq!(line_type(b"not a line"), None);
    // if a later version puts the payload first, the type inside it is not the line's
    assert_eq!(
        line_type(br#"{"timestamp":"t","payload":{"type":"message","role":"user"},"type":"response_item"}"#),
        None
    );
    let swapped =
        br#"{"payload":{"type":"user_message","message":"hi"},"type":"event_msg","timestamp":"t"}"#;
    assert_eq!(
        read_line(swapped).map(|(_, e)| e),
        Some(Event::Prompt("hi".into()))
    );
    assert!(
        read_line(br#"{"timestamp":"t","type":"world_state","payload":{"type":"event_msg"}}"#)
            .is_none()
    );
    assert!(read_line(
        br#"{"timestamp":"t","type":"event_msg","payload":{"type":"user_message","message":"hi"}}"#
    )
    .is_some());
    let p = read(&[json!({"type": "world_state", "payload": {"x": 1}})]);
    assert_eq!(p.delta.lines, 1);
}
