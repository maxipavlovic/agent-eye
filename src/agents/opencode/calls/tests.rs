use super::*;
use crate::agents::opencode::{store, OpenCode};
use crate::agents::Agent;
use crate::tools::testing::{outcomes, NOT_BLOCKED};
use serde_json::json;
use ToolOutcome::*;

/// Both layouts of a session. The newer one copies the shape of the real OpenCode 2.3.2 export for
/// a completed shell call (`opencode-real/session-export.json`); the older layout, the error
/// object of the newer one and every status but `completed` follow OpenCode's schema, and no
/// session on the build machine holds one (there is no OpenCode data there at all).
const FIXTURE: &str = include_str!("../../../../tests/fixtures/opencode-tools.json");
const REAL_EXPORT: &str =
    include_str!("../../../../tests/fixtures/opencode-real/session-export.json");

/// The outcomes OpenCode can report. `interrupted` is not one: a stopped message is an abort of the
/// message, not a result of its tool part. `unknown` is not either: a call to a tool that does not
/// exist becomes a call to OpenCode's `invalid` tool, which is also what bad arguments become.
const REPORTED: [ToolOutcome; 4] = [Ok, Error, Blocked, Declined];

type V1 = (Vec<(String, i64, Value)>, HashMap<String, Vec<Value>>);
type V2 = (
    Vec<(String, String, i64, Value)>,
    HashMap<String, Vec<Value>>,
);

fn parts_of(v: &Value) -> HashMap<String, Vec<Value>> {
    v.as_object()
        .unwrap()
        .iter()
        .map(|(k, v)| (k.clone(), v.as_array().unwrap().clone()))
        .collect()
}

fn v1() -> V1 {
    let f: Value = serde_json::from_str(FIXTURE).unwrap();
    let msgs = f["v1"]["messages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| {
            (
                m[0].as_str().unwrap().to_string(),
                m[1].as_i64().unwrap(),
                m[2].clone(),
            )
        })
        .collect();
    (msgs, parts_of(&f["v1"]["parts"]))
}

fn v2() -> V2 {
    let f: Value = serde_json::from_str(FIXTURE).unwrap();
    let msgs = f["v2"]["messages"]
        .as_array()
        .unwrap()
        .iter()
        .map(|m| {
            (
                m[0].as_str().unwrap().to_string(),
                m[1].as_str().unwrap().to_string(),
                m[2].as_i64().unwrap(),
                m[3].clone(),
            )
        })
        .collect();
    (msgs, parts_of(&f["v2"]["parts"]))
}

fn calls_of(c: &[Call]) -> Vec<ToolCall> {
    to_tool_calls(c, &[])
}

const T0: i64 = 1_793_696_400_000;

#[test]
fn a_session_of_the_older_layout_reports_each_finished_part_once() {
    let (msgs, parts) = v1();
    let calls = from_v1(&msgs, &parts);
    assert_eq!(
        outcomes(&calls_of(&calls)),
        vec![
            ("bash", Ok),
            // `make` exited with 2 and OpenCode still says `completed`
            ("bash", Error),
            ("bash", Error),
            ("edit", Declined),
            ("write", Blocked),
            ("docs_search", Ok),
            ("read", Ok),
            // a tool that said it lacks permission is an error of the tool
            ("grep", Error),
        ]
    );
    // a call that is still `running` or `pending` is left out, and read again when it has finished
    assert_eq!(calls.len(), 8);
    assert_eq!(
        from_v1(&msgs, &parts),
        calls,
        "reading it again gives the same"
    );
}

#[test]
fn a_session_of_the_newer_layout_reports_the_content_of_a_message_inline_or_in_its_parts() {
    let (msgs, parts) = v2();
    let calls = from_v2(&msgs, &parts);
    assert_eq!(
        outcomes(&calls_of(&calls)),
        vec![
            ("shell", Ok),
            ("shell", Error),
            ("read", Error),
            ("edit", Declined),
            // the third message keeps its content in `session_part` rows
            ("task", Ok),
        ]
    );
}

#[test]
fn a_call_has_the_time_it_began_the_size_of_its_result_and_only_a_command_has_programs() {
    let (msgs, parts) = v1();
    let calls = from_v1(&msgs, &parts);
    assert_eq!(calls[0].ts, T0 + 6_000);
    assert_eq!(calls[0].out_bytes, "test result: ok".len() as i64);
    // a part with no time of its own is with its message
    let read = calls.iter().find(|c| c.tool == "read").unwrap();
    assert_eq!(read.ts, T0 + 5_000);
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
            // `tail` only filters a pipe
            ("bash", vec!["cargo", "tail"], vec!["cargo"]),
            ("bash", vec!["make"], vec!["make"]),
        ]
    );
    // the newer layout names its shell `shell`, and its result is a list of text blocks
    let (msgs, parts) = v2();
    let calls = from_v2(&msgs, &parts);
    assert_eq!(calls[0].programs, vec!["echo"]);
    assert_eq!(calls[1].programs, vec!["(script)", "cat"]);
    assert_eq!((calls[0].out_bytes, calls[1].out_bytes), (11, 3));
}

#[test]
fn the_real_export_of_a_completed_shell_call_is_one_ok_call() {
    let native: Value = serde_json::from_str(REAL_EXPORT).unwrap();
    let calls = from_native(&native).unwrap();
    assert_eq!(calls.len(), 1);
    let c = &calls[0];
    assert_eq!((c.tool.as_str(), c.outcome), ("shell", Ok));
    assert_eq!(c.ts, 1_795_297_996_748);
    assert_eq!(
        (c.programs.clone(), c.out_bytes),
        (vec!["echo".to_string()], 11)
    );
}

#[test]
fn an_export_in_the_older_layout_gives_the_calls_of_the_session() {
    let (msgs, parts) = v1();
    let messages: Vec<Value> = msgs
        .iter()
        .map(|(id, _, data)| {
            let mut info = data.clone();
            info["id"] = id.clone().into();
            json!({"info": info, "parts": parts[id]})
        })
        .collect();
    let native = json!({"messages": messages});
    assert_eq!(from_native(&native), Some(from_v1(&msgs, &parts)));
    // neither layout, or both at once
    assert_eq!(from_native(&json!({"messages": []})), None);
    assert_eq!(from_native(&json!({"messages": [{"nope": 1}]})), None);
    assert_eq!(from_native(&json!({})), None);
    assert_eq!(
        from_native(
            &json!({"messages": [{"info": {"id": "a", "role": "user"}}, {"type": "user"}]})
        ),
        None
    );
}

fn part_with_error(error: Value) -> Vec<Call> {
    let parts = HashMap::from([(
        "m".to_string(),
        vec![
            json!({"type": "tool", "tool": "bash", "state": {"status": "error", "input": {"command": "make"}, "error": error}}),
        ],
    )]);
    let msgs = vec![(
        "m".to_string(),
        T0,
        json!({"role": "assistant", "time": {"created": T0}}),
    )];
    from_v1(&msgs, &parts)
}

#[test]
fn only_the_wording_of_a_permission_decision_is_a_refusal_not_an_error_that_mentions_permission() {
    for (said, want) in [
        (
            "The user rejected permission to use this specific tool call.",
            Declined,
        ),
        (
            "The user rejected permission to use this specific tool call. You may try again with the following guidance: use rg",
            Declined,
        ),
        (
            "The user has specified a rule which prevents you from using this specific tool call.",
            Blocked,
        ),
        ("exit 1", Error),
        (
            "Error: The user rejected permission is what a script printed",
            Error,
        ),
    ] {
        assert_eq!(part_with_error(json!(said))[0].outcome, want, "{said}");
        // the newer layout's error is an object with the same text
        assert_eq!(
            part_with_error(json!({"type": "unknown", "message": said}))[0].outcome,
            want,
            "{said}"
        );
    }
    for failed in NOT_BLOCKED {
        assert_eq!(part_with_error(json!(failed))[0].outcome, Error, "{failed}");
        assert_eq!(
            part_with_error(json!({"message": failed}))[0].outcome,
            Error,
            "{failed}"
        );
    }
    // an error with no text at all is still a failed call
    assert_eq!(part_with_error(Value::Null)[0].outcome, Error);
    assert_eq!(part_with_error(json!({"type": "x"}))[0].outcome, Error);
}

#[test]
fn an_outcome_opencode_cannot_see_is_never_reported() {
    let (m1, p1) = v1();
    let (m2, p2) = v2();
    let mut every: Vec<ToolOutcome> = from_v1(&m1, &p1)
        .iter()
        .chain(&from_v2(&m2, &p2))
        .map(|c| c.outcome)
        .collect();
    for text in NOT_BLOCKED.iter().chain(&[
        "Permission denied: bash",
        "aborted",
        "The user dismissed this question",
        "Model tried to call unavailable tool 'frobnicate'",
        "unknown tool",
    ]) {
        every.push(part_with_error(json!(text))[0].outcome);
    }
    assert!(every.iter().all(|o| REPORTED.contains(o)), "{every:?}");
    for o in REPORTED {
        assert!(every.contains(&o), "{o:?}");
    }
}

#[test]
fn a_tool_named_after_a_set_up_server_is_an_mcp_tool_of_that_server() {
    let servers: Vec<String> = ["docs", "my", "my.server", "ci"]
        .iter()
        .map(|s| s.to_string())
        .collect();
    for (tool, want) in [
        ("docs_search", "mcp__docs__search"),
        // the longest server that fits: `my.server` is written `my_server`
        ("my_server_run_tests", "mcp__my.server__run_tests"),
        ("my_other", "mcp__my__other"),
        ("bash", "bash"),
        ("docs", "docs"),
        ("docsearch", "docsearch"),
        ("todowrite", "todowrite"),
    ] {
        assert_eq!(mcp_name(tool, &servers), want, "{tool}");
    }
    assert_eq!(mcp_name("docs_search", &[]), "docs_search");
}

#[test]
fn the_servers_set_up_are_those_of_the_one_reader_of_the_config_and_each_once() {
    let tmp = tempfile::tempdir().unwrap();
    let (a, b, c) = (
        tmp.path().join("a"),
        tmp.path().join("b"),
        tmp.path().join("c"),
    );
    for d in [&a, &b, &c] {
        std::fs::create_dir(d).unwrap();
    }
    std::fs::write(
        a.join("opencode.json"),
        r#"{"mcp": {"docs": {"type": "local", "command": ["run-the-server"], "environment": {"TOKEN": "x"}}, "ci": {"type": "remote", "url": "https://x"}, "off": {"enabled": false}}}"#,
    )
    .unwrap();
    // a second folder that names one again, in the shape `opencode debug config` prints
    std::fs::write(
        b.join("opencode.json"),
        r#"{"mcp": {"servers": {"docs": {}, "wiki": {}}}}"#,
    )
    .unwrap();
    // a file with comments is not read
    std::fs::write(c.join("opencode.jsonc"), "{\"mcp\": {\"x\": {}}}").unwrap();
    let missing = tmp.path().join("missing");
    assert_eq!(
        configured_servers(&[&a, &b, &c, &missing]),
        vec!["docs", "ci", "wiki"]
    );
    // the same names the carried table lists for the folder
    let carried: Vec<String> = crate::agents::opencode::carried::read(&a)
        .into_iter()
        .filter(|c| c.kind == crate::agents::CarriedKind::Mcp)
        .map(|c| c.name)
        .collect();
    assert_eq!(carried, configured_servers(&[&a]));
}

#[test]
fn an_archive_copy_from_before_eye_kept_calls_has_none_unless_its_native_export_does() {
    let tmp = tempfile::tempdir().unwrap();
    let agent = OpenCode::new(tmp.path().to_path_buf());
    let write = |name: &str, json: Value| {
        let p = tmp.path().join(name);
        std::fs::write(&p, json.to_string()).unwrap();
        p
    };
    let old = json!({"eye_export": 1, "id": "ses_a", "directory": "", "events": []});
    // nothing says what it made: not reported, which is not the same as no calls
    let err = agent
        .tool_calls(&write("old.json", old.clone()))
        .unwrap_err();
    assert!(
        err.to_string().contains("before eye kept tool calls"),
        "{err:#}"
    );
    // its native export does
    let mut with_native = old.clone();
    with_native["native"] = serde_json::from_str(REAL_EXPORT).unwrap();
    let calls = agent
        .tool_calls(&write("native.json", with_native))
        .unwrap();
    assert_eq!(outcomes(&calls), vec![("shell", Ok)]);
    // a copy made now keeps them itself, even none
    let mut new = old;
    new["calls"] = json!([]);
    assert!(agent
        .tool_calls(&write("new.json", new))
        .unwrap()
        .is_empty());
    let (msgs, parts) = v1();
    let kept = store::load(&write(
        "kept.json",
        json!({"eye_export": 1, "id": "s", "directory": "", "events": [],
            "calls": from_v1(&msgs, &parts)}),
    ))
    .unwrap();
    assert_eq!(kept.calls.map(|c| c.len()), Some(8));
}

#[test]
fn the_servers_of_the_config_name_the_mcp_calls_of_a_session() {
    let tmp = tempfile::tempdir().unwrap();
    let config = tmp.path().join("config");
    std::fs::create_dir(&config).unwrap();
    std::fs::write(config.join("opencode.json"), r#"{"mcp": {"docs": {}}}"#).unwrap();
    let agent = OpenCode::new(tmp.path().to_path_buf()).with_config_dir(config);
    let (msgs, parts) = v1();
    let export = tmp.path().join("s.json");
    std::fs::write(
        &export,
        json!({"eye_export": 1, "id": "s", "directory": "", "events": [],
            "calls": from_v1(&msgs, &parts)})
        .to_string(),
    )
    .unwrap();
    let names: Vec<String> = agent
        .tool_calls(&export)
        .unwrap()
        .into_iter()
        .map(|c| c.tool)
        .collect();
    assert!(
        names.contains(&"mcp__docs__search".to_string()),
        "{names:?}"
    );
    assert!(names.contains(&"bash".to_string()));
}
