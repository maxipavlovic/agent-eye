use super::*;
use crate::agents::{Asked, AskedStatus, ContextItem, ContextKind};
use crate::tools::testing::settled;
use crate::tools::ToolOutcome;
use std::collections::{BTreeMap, HashSet};

#[test]
fn task_notifications_are_not_prompts() {
    assert_eq!(
        clean_prompt("<task-notification>\n<task-id>b1</task-id>\n<status>completed</status>"),
        None
    );
    assert_eq!(
        clean_prompt("fix the login bug").as_deref(),
        Some("fix the login bug")
    );
}
use std::io::Cursor;

fn parse(bytes: &[u8]) -> Delta {
    let tokens: HashSet<String> = ["beef0001".to_string()].into();
    parse_reader(
        Cursor::new(bytes.to_vec()),
        0,
        &ParseOpts {
            job_tokens: &tokens,
            ignore_dirs: &[],
            since: None,
            carry: None,
            last_msg_id: None,
        },
    )
    .unwrap()
}

#[test]
fn full_fixture() {
    let bytes = include_bytes!("../../../../tests/fixtures/full.jsonl");
    let d = parse(bytes);
    assert_eq!(
        d.session_id.as_deref(),
        Some("aaaaaaaa-0000-4000-8000-000000000001")
    );
    assert_eq!(d.cwd.as_deref(), Some("/tmp/demo"));
    assert_eq!(d.branch.as_deref(), Some("feature/x"));
    // meta + tool_result + reminder-only lines are not prompts; the slash command is
    assert_eq!(d.prompt_count, 2, "{:?}", d.prompts_text);
    assert!(d.prompts_text.contains("migrate the catalog"));
    assert!(!d.prompts_text.contains("system-reminder"));
    assert!(!d.prompts_text.contains("PROJ-11111"));
    assert!(d.prompts_text.contains("/rename foo"));
    assert_eq!(
        d.first_prompt.as_deref(),
        Some("Please migrate the catalog widget, see PROJ-12345")
    );
    assert_eq!(d.custom_title.as_deref(), Some("My custom"));
    assert_eq!(d.ai_title.as_deref(), Some("AI title"));
    assert_eq!(d.agent_title.as_deref(), Some("agent-x"));
    let r = d.recap.as_ref().unwrap();
    assert!(r.1.starts_with("Goal: migrate"));
    let kinds = |k: &str| -> Vec<String> {
        d.outputs
            .iter()
            .filter(|o| o.kind == k)
            .map(|o| o.value.clone())
            .collect()
    };
    assert_eq!(
        kinds("artifact"),
        vec!["https://claude.ai/artifact/abc12345-def"]
    );
    assert_eq!(
        d.outputs
            .iter()
            .find(|o| o.kind == "artifact")
            .unwrap()
            .title
            .as_deref(),
        Some("Catalog plan")
    );
    assert_eq!(kinds("commit"), vec!["1a2b3c4"]);
    let prs = kinds("pr");
    assert!(prs.contains(&"https://bitbucket.org/acme/repo/pull-requests/61".to_string()));
    assert!(prs.contains(&"https://github.com/acme/repo/pull/9".to_string()));
    assert!(
        prs.contains(&"https://github.com/acme/repo/pull/10".to_string()),
        "from tool result"
    );
    assert_eq!(
        prs.len(),
        3,
        "attachment lines must not produce outputs: {prs:?}"
    );
    let jira: Vec<String> = d.jira.iter().map(|(k, _)| k.clone()).collect();
    assert!(jira.contains(&"PROJ-12345".to_string()));
    assert!(jira.contains(&"ZED-77".to_string()), "from Bash command");
    assert!(!jira.contains(&"PROJ-11111".to_string()));
    assert!(!jira.contains(&"PROJ-99999".to_string()), "attachment line");
    assert!(d.jira_prompt_prefixes.contains("PROJ"));
    assert!(!jira
        .iter()
        .any(|j| j.starts_with("UTF") || j.starts_with("SHA")));
    assert_eq!(d.folders.get("/tmp/demo/src"), Some(&2));
    assert!(d.child_hits.contains("beef0001"));
    assert!(d.last_assistant_text.as_deref().unwrap().ends_with('?'));
    assert!(d.bg);
    assert!(d.reply_count >= 3);
}

#[test]
fn the_entrypoint_of_the_first_line_that_has_one_is_the_origin() {
    let d = parse(
        br#"{"type":"user","sessionId":"s","timestamp":"2026-11-01T10:00:00.000Z","message":{"role":"user","content":"a"}}
{"type":"user","sessionId":"s","entrypoint":"sdk-ts","timestamp":"2026-11-01T10:00:01.000Z","message":{"role":"user","content":"b"}}
{"type":"user","sessionId":"s","entrypoint":"cli","timestamp":"2026-11-01T10:00:02.000Z","message":{"role":"user","content":"c"}}
"#,
    );
    assert_eq!(d.origin_raw.as_deref(), Some("sdk-ts"));
    assert_eq!(parse(b"").origin_raw, None);
}

#[test]
fn the_head_origin_reads_only_the_first_lines() {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join("s.jsonl");
    std::fs::write(
        &p,
        "{\"type\":\"user\",\"entrypoint\":\"claude-desktop\"}\n{\"type\":\"user\"}\n",
    )
    .unwrap();
    assert_eq!(head_origin(&p).as_deref(), Some("claude-desktop"));
    std::fs::write(&p, "{\"type\":\"user\"}\n").unwrap();
    assert_eq!(head_origin(&p), None);
    assert_eq!(head_origin(&dir.path().join("none.jsonl")), None);
}

#[test]
fn truncated_last_line_is_not_consumed() {
    let a = b"{\"type\":\"user\",\"timestamp\":\"2026-11-01T10:00:00.000Z\",\"message\":{\"content\":\"one\"}}\n";
    let mut bytes = a.to_vec();
    bytes.extend_from_slice(b"{\"type\":\"user\",\"message\":{\"content\":\"tw");
    let d = parse(&bytes);
    assert_eq!(d.prompt_count, 1);
    assert_eq!(d.marker, a.len().to_string());
    assert_eq!(d.bytes_read, a.len() as u64);
}

#[test]
fn garbage_and_unknown_types() {
    let d =
        parse(b"{not json\n\n\xff\xfe\n{\"type\":\"zzz\",\"x\":1}\n[1,2]\n{\"type\":\"user\"}\n");
    assert_eq!(d.prompt_count, 0);
    assert_eq!(d.lines, 6);
}

#[test]
fn branch_head_is_none() {
    let d = parse(b"{\"type\":\"user\",\"gitBranch\":\"HEAD\",\"message\":{\"content\":\"x\"}}\n");
    assert_eq!(d.branch, None);
}

#[test]
fn claude_docs_batch_is_an_artifact() {
    let call = |name: &str, input: &str, reply: &str| {
        format!(
            r#"{{"type":"assistant","timestamp":"2026-01-01T00:00:00Z","message":{{"content":[{{"type":"tool_use","id":"t1","name":"{name}","input":{input}}}]}}}}
{{"type":"user","timestamp":"2026-01-01T00:00:01Z","message":{{"content":[{{"type":"tool_result","tool_use_id":"t1","content":[{{"type":"text","text":{reply}}}]}}]}}}}
"#
        )
    };
    // The doc links another artifact before the reply names the doc itself.
    let reply = serde_json::to_string(
        r#"{"verdict":"allow","xml":"<doc><link href='https://claude.ai/artifact/Other1234'/></doc>","frame":{"slug":"88745825","url":"https://claude.ai/artifact/HrJLEp1r9uivtk52","artifactUrl":"https://claude.ai/artifact/HrJLEp1r9uivtk52"}}"#,
    )
    .unwrap();
    let create = r##"{"container":{"kind":"project","create":{"name":"Launch plan","doc":{"markdown":"# Launch plan"}}},"batch":[]}"##;
    let d = parse(call("mcp__claude_ai_Claude_Docs__batch", create, &reply).as_bytes());
    assert_eq!(d.outputs.len(), 1);
    assert_eq!(d.outputs[0].kind, "artifact");
    assert_eq!(
        d.outputs[0].value,
        "https://claude.ai/artifact/HrJLEp1r9uivtk52"
    );
    assert_eq!(d.outputs[0].title.as_deref(), Some("Launch plan"));
    // A batch on a doc made elsewhere is an output too, with no title.
    let edit = r#"{"container":{"kind":"project","id":"88745825"},"batch":[]}"#;
    let d = parse(call("mcp__claude_ai_Claude_Docs__batch", edit, &reply).as_bytes());
    assert_eq!(d.outputs.len(), 1);
    assert_eq!(d.outputs[0].title, None);
    // Reading a doc, or a batch tool of another server, makes nothing.
    for name in ["mcp__claude_ai_Claude_Docs__read", "mcp__acme__batch"] {
        assert!(
            parse(call(name, edit, &reply).as_bytes())
                .outputs
                .is_empty(),
            "{name}"
        );
    }
}

/// A call of `name` and its reply, the reply's blocks as given.
fn call_and_reply(id: &str, name: &str, input: &str, blocks: &[String], error: bool) -> String {
    let content: Vec<Value> = blocks
        .iter()
        .map(|t| serde_json::json!({"type": "text", "text": t}))
        .collect();
    format!(
        r#"{{"type":"assistant","timestamp":"2026-01-01T00:00:00Z","message":{{"content":[{{"type":"tool_use","id":"{id}","name":"{name}","input":{input}}}]}}}}
{{"type":"user","timestamp":"2026-01-01T00:00:01Z","message":{{"content":[{{"type":"tool_result","tool_use_id":"{id}","is_error":{error},"content":{}}}]}}}}
"#,
        serde_json::to_string(&content).unwrap()
    )
}

/// A claude-artifacts reply as the server gives it: the artifact as JSON, then two notes.
fn artifacts_reply(title: &str) -> Vec<String> {
    vec![
        format!(
            r#"{{"contract":"0.0.0","favicon":"","folder_audience":"owner","history":["1797602368-1ec5"],"icon":"MapPin","minContract":"0.0.0","own_file_count":1,"preferredContract":"0.2.111","read":"owner","seq":1,"slug":"0d6f1c52-3b7e-4c1a-9f0e-2a5b8c7d9e10","title":"{title}","updated_at":"2026-12-18T13:59:29Z","url":"https://claude.ai/artifact/Kq3vT8wLm2Rx","version":"1797602368-1ec5","wake":{{"reason":"no_address","state":"not_armed"}}}}"#
        ),
        "When you tell the user, say you created or updated the artifact.".into(),
        "Once this session's watch on this artifact connects, comments reach you.".into(),
    ]
}

const ARTIFACT_URL: &str = "https://claude.ai/artifact/Kq3vT8wLm2Rx";
const CREATE: &str = r#"{"files":[{"as":"index.html","path":"/x/plan/index.html"},{"as":"js/app.js","path":"/x/plan/js/app.js"}],"icon":"MapPin","title":"Billing walk-through"}"#;
const REPUBLISH: &str = r#"{"slug":"0d6f1c52-3b7e-4c1a-9f0e-2a5b8c7d9e10","base_version":"1797602368-1ec5","files":[{"as":"js/app.js","path":"/x/plan/js/app.js"}],"label":"fix"}"#;
const EDIT: &str = r#"{"slug":"0d6f1c52-3b7e-4c1a-9f0e-2a5b8c7d9e10","base_version":"1797602368-1ec5","edits":[{"old_text":"a","new_text":"b"}],"label":"fix"}"#;

#[test]
fn a_publish_through_the_claude_artifacts_server_is_an_artifact() {
    let publish = |id: &str, name: &str, input: &str, title: &str| {
        call_and_reply(id, name, input, &artifacts_reply(title), false)
    };
    // made here: the title it was given
    let made = publish(
        "t1",
        "mcp__claude-artifacts__publish_files",
        CREATE,
        "As the server says",
    );
    let d = parse(made.as_bytes());
    assert_eq!(d.outputs.len(), 1);
    assert_eq!(d.outputs[0].kind, "artifact");
    assert_eq!(d.outputs[0].value, ARTIFACT_URL);
    assert_eq!(d.outputs[0].url.as_deref(), Some(ARTIFACT_URL));
    assert_eq!(d.outputs[0].title.as_deref(), Some("Billing walk-through"));
    // later versions of it are the same output
    let again = made.clone()
        + &publish("t2", "mcp__claude-artifacts__edit_version", EDIT, "x")
        + &publish("t3", "mcp__claude-artifacts__publish_files", REPUBLISH, "x");
    assert_eq!(parse(again.as_bytes()).outputs.len(), 1);
    // a session that only made a new version of an artifact made elsewhere: the reply's title
    for (name, input) in [
        ("mcp__claude-artifacts__edit_version", EDIT),
        ("mcp__claude-artifacts__publish_files", REPUBLISH),
        ("mcp__claude-artifacts__publish_version", REPUBLISH),
    ] {
        let d = parse(publish("t1", name, input, "Renamed plan").as_bytes());
        assert_eq!(d.outputs.len(), 1, "{name}");
        assert_eq!(
            d.outputs[0].title.as_deref(),
            Some("Renamed plan"),
            "{name}"
        );
    }
    // reading, listing or a refused publish names an artifact but makes none, and neither does
    // another server's tool of the same name
    for (name, error) in [
        ("mcp__claude-artifacts__read_artifact", false),
        ("mcp__claude-artifacts__get_artifact", false),
        ("mcp__claude-artifacts__list_artifacts", false),
        ("mcp__claude-artifacts__edit_version", true),
        ("mcp__my-claude-artifacts__publish_files", false),
        ("mcp__claude_ai_CloudBlue_Artifacts__publish_version", false),
    ] {
        let line = call_and_reply("t1", name, EDIT, &artifacts_reply("x"), error);
        assert!(parse(line.as_bytes()).outputs.is_empty(), "{name}");
    }
}

#[test]
fn an_artifact_made_from_a_type_is_the_one_its_reply_names_not_a_link_in_the_type_s_text() {
    // the type's instructions come first in the reply and link other artifacts
    let reply = vec![
        r#"{"content":"Start from https://claude.ai/artifact/TypePage1234 and read it first.","files":[],"slug":"7c2e9a40-1d3b-4f5e-8a6c-9b0d1e2f3a4b","title":"Quarter plan","type":{"slug":"deck"},"url":"https://claude.ai/artifact/NewDeck56789","version":"1"}"#.to_string(),
        "When you tell the user, say you created the artifact.".into(),
    ];
    let input = r#"{"slug":"5a1b2c3d-4e5f-4a6b-8c7d-9e0f1a2b3c4d","title":"Quarter plan"}"#;
    let d = parse(
        call_and_reply(
            "t1",
            "mcp__claude-artifacts__create_from_type",
            input,
            &reply,
            false,
        )
        .as_bytes(),
    );
    assert_eq!(d.outputs.len(), 1);
    assert_eq!(
        d.outputs[0].value,
        "https://claude.ai/artifact/NewDeck56789"
    );
    assert_eq!(d.outputs[0].title.as_deref(), Some("Quarter plan"));
}

#[test]
fn a_claude_artifacts_reply_that_is_not_the_artifact_s_json_is_searched_for_its_link() {
    let reply = |text: &str| {
        call_and_reply(
            "t1",
            "mcp__claude-artifacts__publish_files",
            CREATE,
            &[text.to_string()],
            false,
        )
    };
    let d = parse(reply("Published: https://claude.ai/artifact/Plain1234abc").as_bytes());
    assert_eq!(d.outputs.len(), 1);
    assert_eq!(
        d.outputs[0].value,
        "https://claude.ai/artifact/Plain1234abc"
    );
    assert_eq!(d.outputs[0].title.as_deref(), Some("Billing walk-through"));
    // JSON with no link of its own is no artifact, whatever its text links
    let d = parse(reply(r#"{"note":"see https://claude.ai/artifact/Other1234"}"#).as_bytes());
    assert!(d.outputs.is_empty());
}

#[test]
fn a_claude_artifacts_publish_whose_reply_comes_in_the_next_read_is_still_an_artifact() {
    let both = call_and_reply(
        "t1",
        "mcp__claude-artifacts__publish_files",
        CREATE,
        &artifacts_reply("x"),
        false,
    );
    // the call is written, the reply comes after the read
    let call = &both[..both.find('\n').unwrap() + 1];
    let first = read_on(call, None);
    assert!(first.outputs.is_empty());
    let second = read_on(&both, Some(&first));
    assert_eq!(second.outputs.len(), 1);
    assert_eq!(second.outputs[0].value, ARTIFACT_URL);
    assert_eq!(
        second.outputs[0].title.as_deref(),
        Some("Billing walk-through")
    );
}

#[test]
fn artifact_title_from_path() {
    assert_eq!(
        path_title("/a/b/proposal/index.html").as_deref(),
        Some("proposal")
    );
    assert_eq!(
        path_title("/a/b/Catalog plan.html").as_deref(),
        Some("Catalog plan")
    );
    assert_eq!(path_title("/a/Report.html").as_deref(), Some("a"));
    assert_eq!(path_title("index.html").as_deref(), Some("index"));
}

#[test]
fn artifact_title_prefers_input_title() {
    let line = |input: &str| {
        format!(
            r#"{{"type":"assistant","timestamp":"2026-01-01T00:00:00Z","message":{{"content":[{{"type":"tool_use","id":"t1","name":"Artifact","input":{input}}}]}}}}
{{"type":"user","timestamp":"2026-01-01T00:00:01Z","message":{{"content":[{{"type":"tool_result","tool_use_id":"t1","content":"https://claude.ai/artifact/abc12345-def"}}]}}}}
"#
        )
    };
    let t = |input: &str| parse(line(input).as_bytes()).outputs[0].title.clone();
    assert_eq!(
        t(r#"{"title":"Plan","file_path":"/x/y/index.html"}"#).as_deref(),
        Some("Plan")
    );
    assert_eq!(
        t(r#"{"file_path":"/x/y/index.html"}"#).as_deref(),
        Some("y")
    );
    assert_eq!(
        t(r#"{"url":"https://claude.ai/artifact/abc12345-def"}"#),
        None
    );
    let n = |input: &str| parse(line(input).as_bytes()).outputs.len();
    assert_eq!(n(r#"{"action":"publish","file_path":"/x/a.html"}"#), 1);
    for other in ["quickstart", "read", "list", "open"] {
        assert_eq!(
            n(&format!(r#"{{"action":"{other}","intent":"other"}}"#)),
            0,
            "{other}"
        );
    }
}

fn assistant(id: &str, model: &str, ts: &str, side: bool) -> String {
    format!(
        r#"{{"type":"assistant","isSidechain":{side},"timestamp":"{ts}","message":{{"id":"{id}","model":"{model}","content":[],"usage":{{"input_tokens":10,"output_tokens":2,"cache_creation_input_tokens":3,"cache_read_input_tokens":100}}}}}}
"#
    )
}

#[test]
fn a_message_is_one_usage_entry_with_its_time_and_model() {
    let text = assistant("m1", "claude-opus-5-5", "2026-11-01T10:00:00Z", false)
        + &assistant("m1", "claude-opus-5-5", "2026-11-01T10:00:01Z", false)
        + &assistant("m2", "claude-sonnet-5-5", "2026-11-02T10:00:00Z", false)
        + &assistant("m3", "claude-haiku-5-5", "2026-11-02T11:00:00Z", true);
    let d = parse(text.as_bytes());
    // the main transcript leaves a side chain out, like its token columns
    assert_eq!(d.usage_msgs.len(), 2);
    assert_eq!(d.usage_msgs[0].model, "claude-opus-5-5");
    assert_eq!(
        d.usage_msgs[0].ts,
        iso_to_ms("2026-11-01T10:00:00Z").unwrap()
    );
    assert_eq!(
        (
            d.usage_msgs[1].input,
            d.usage_msgs[1].output,
            d.usage_msgs[1].cache_write,
            d.usage_msgs[1].cache_read
        ),
        (10, 2, 3, 100)
    );
    let sum: i64 = d
        .usage_msgs
        .iter()
        .map(|m| m.input + m.output + m.cache_write + m.cache_read)
        .sum();
    assert_eq!(sum, d.usage.main_total());
}

#[test]
fn a_sub_agent_file_counts_its_side_chain_lines() {
    let dir = tempfile::tempdir().unwrap();
    let sub = dir.path().join("sid/subagents");
    std::fs::create_dir_all(&sub).unwrap();
    let text = assistant("s1", "claude-haiku-5-5", "2026-11-02T11:00:00Z", true)
        + "not json\n"
        + &assistant("s2", "claude-haiku-5-5", "2026-11-02T11:01:00Z", true);
    std::fs::write(sub.join("agent.jsonl"), &text).unwrap();
    std::fs::write(dir.path().join("main.jsonl"), &text).unwrap();
    assert_eq!(usage_msgs(&sub.join("agent.jsonl")).unwrap().len(), 2);
    assert_eq!(usage_msgs(&dir.path().join("main.jsonl")).unwrap().len(), 0);
}

/// A transcript in which the tool-call reader and the question reader are both busy: the questions
/// of `claude-asked.jsonl` come while the agent call of `claude-tools.jsonl` still waits for its
/// answer, so some reads end with a call waiting in each of the two carries. A question is a tool
/// call too, and both readers see it. The end of the file leaves a call waiting in each as well.
/// It also holds what a session lists (instruction files, tools, a server's instructions, skills, a
/// later tool, a skill listed again) and a skill run by a slash command and by a call, so the
/// reader of `context_seen` is read at every split point too. It keeps nothing in the carry: each
/// record stands alone and the core merges the reads (`ContextItem::merge`).
const BOTH: &str = include_str!("../../../../tests/fixtures/claude-tools-asked.jsonl");

/// The read of `text` that goes on from `prev` (None: a first read), as the scanner does it.
fn read_on(text: &str, prev: Option<&Delta>) -> Delta {
    let tokens = HashSet::new();
    parse_reader(
        Cursor::new(text.as_bytes().to_vec()),
        prev.map_or(0, |d| d.marker.parse().unwrap()),
        &ParseOpts {
            job_tokens: &tokens,
            ignore_dirs: &[],
            since: None,
            carry: prev.and_then(|d| d.carry.as_ref()),
            last_msg_id: prev.and_then(|d| d.last_msg_id.as_deref()),
        },
    )
    .unwrap()
}

/// What the store keeps of the questions of several reads: a settled question replaces what was
/// there, and an open one only comes when nothing was.
fn questions(reads: &[&Delta]) -> BTreeMap<String, Asked> {
    let mut out = BTreeMap::new();
    for a in reads.iter().flat_map(|d| &d.asked) {
        if a.status != AskedStatus::Open || !out.contains_key(&a.key) {
            out.insert(a.key.clone(), a.clone());
        }
    }
    out
}

/// What the store keeps of what several reads found a session listed and ran.
fn context(reads: &[&Delta]) -> Vec<ContextItem> {
    let mut by: BTreeMap<(ContextKind, String), ContextItem> = BTreeMap::new();
    for i in reads.iter().flat_map(|d| &d.context) {
        match by.get_mut(&(i.kind, i.name.clone())) {
            Some(old) => old.merge(i),
            None => {
                by.insert((i.kind, i.name.clone()), i.clone());
            }
        }
    }
    by.into_values().collect()
}

/// The keys the carry of a read may have: one object for every reader that waits on something.
const CARRY_KEYS: [&str; 5] = ["pending", "signals", "turn", "tools", "asked"];

/// Does the carry of this read hold a waiting call of each reader?
fn waits_in_both(d: &Delta) -> bool {
    d.carry
        .as_ref()
        .is_some_and(|c| !c["tools"].is_null() && !c["asked"].is_null())
}

#[test]
fn a_whole_read_gives_the_calls_and_the_questions_and_carries_both() {
    let whole = read_on(BOTH, None);
    let ask_outcomes: Vec<_> = whole
        .tool_calls
        .iter()
        .filter(|c| c.tool == "AskUserQuestion")
        .map(|c| c.outcome)
        .collect();
    assert_eq!(ask_outcomes, [ToolOutcome::Ok, ToolOutcome::Declined]);
    // 16 calls of the tools and the questions, and the skill the agent ran
    assert_eq!(whole.tool_calls.len(), 17);
    assert_eq!(whole.asked.len(), 7);
    assert!(waits_in_both(&whole), "{:?}", whole.carry);
    // the unanswered question is waiting in both: the first reader also holds the date call
    let carry = whole.carry.as_ref().unwrap();
    assert_eq!(carry["tools"]["open"][0][0], "toolu_ask3");
    assert_eq!(carry["tools"]["open"][1][0], "t14");
    assert_eq!(carry["asked"][0][0], "toolu_ask3");
    // one carry for every reader, and nothing of the context reader's in it
    let keys: Vec<&str> = carry
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    assert!(keys.iter().all(|k| CARRY_KEYS.contains(k)), "{keys:?}");
    for k in CARRY_KEYS {
        assert!(keys.contains(&k), "{k} in {keys:?}");
    }
}

#[test]
fn a_whole_read_gives_what_the_session_listed_and_the_skills_it_ran() {
    let whole = read_on(BOTH, None);
    let items = context(&[&whole]);
    let find = |kind, name: &str| items.iter().find(|i| i.kind == kind && i.name == name);
    assert_eq!(
        find(ContextKind::Server, "claude_ai_Slack").unwrap().items,
        2
    );
    assert_eq!(find(ContextKind::Server, "late").unwrap().items, 1);
    assert_eq!(find(ContextKind::Skill, "alpha").unwrap().items, 1);
    assert_eq!(
        find(ContextKind::Instructions, "CLAUDE.md (project)")
            .unwrap()
            .chars,
        300
    );
    // by a call, and by a slash command
    assert_eq!(find(ContextKind::SkillUsed, "alpha").unwrap().items, 1);
    assert_eq!(find(ContextKind::SkillUsed, "demo:beta").unwrap().items, 1);
}

#[test]
fn every_split_point_gives_the_calls_the_questions_and_the_context_of_a_whole_read_with_the_carry_shared(
) {
    let whole = read_on(BOTH, None);
    let want = questions(&[&whole]);
    let lines: Vec<&str> = BOTH.lines().collect();
    let mut both_waited = 0;
    for at in 1..lines.len() {
        let head = format!("{}\n", lines[..at].join("\n"));
        let first = read_on(&head, None);
        let second = read_on(&BOTH[head.len()..], Some(&first));
        both_waited += usize::from(waits_in_both(&first));
        // a refusal a read ends on is reported again by the read that settles it
        let calls = settled([first.tool_calls.clone(), second.tool_calls.clone()].concat());
        assert_eq!(calls, whole.tool_calls, "tool calls, split after line {at}");
        assert_eq!(
            questions(&[&first, &second]),
            want,
            "questions, split after line {at}"
        );
        let (carry, end) = (
            second.carry.as_ref().unwrap(),
            whole.carry.as_ref().unwrap(),
        );
        assert_eq!(
            carry["tools"], end["tools"],
            "tools carry, split after line {at}"
        );
        assert_eq!(
            carry["asked"], end["asked"],
            "asked carry, split after line {at}"
        );
        assert_eq!(
            context(&[&first, &second]),
            context(&[&whole]),
            "context, split after line {at}"
        );
        for d in [&first, &second] {
            if let Some(c) = d.carry.as_ref() {
                assert!(
                    c.as_object()
                        .unwrap()
                        .keys()
                        .all(|k| CARRY_KEYS.contains(&k.as_str())),
                    "carry keys, split after line {at}: {c}"
                );
            }
        }
    }
    // the splits did leave a call waiting in each reader, so this is the carry they share
    assert!(both_waited > 5, "{both_waited}");

    // and one line at a time
    let mut calls = vec![];
    let mut reads: Vec<Delta> = vec![];
    for line in &lines {
        let d = read_on(&format!("{line}\n"), reads.last());
        calls.extend(d.tool_calls.clone());
        reads.push(d);
    }
    assert_eq!(
        settled(calls),
        whole.tool_calls,
        "tool calls, one line at a time"
    );
    assert_eq!(
        context(&reads.iter().collect::<Vec<_>>()),
        context(&[&whole]),
        "context, one line at a time"
    );
    assert_eq!(
        questions(&reads.iter().collect::<Vec<_>>()),
        want,
        "questions, one line at a time"
    );
    let end = reads.last().unwrap().carry.as_ref().unwrap();
    assert_eq!(end["tools"], whole.carry.as_ref().unwrap()["tools"]);
    assert_eq!(end["asked"], whole.carry.as_ref().unwrap()["asked"]);
}
