use super::*;
use crate::agents::claude::Claude;
use std::io::Write;
use std::path::Path;

fn claude() -> Claude {
    Claude::new("/nonexistent/c".into())
}

#[test]
fn the_model_is_the_one_configured_else_the_default_of_the_agent_that_writes() {
    let mut cfg = Config::default();
    assert_eq!(summary_model(&cfg, &claude()), "haiku");
    assert_eq!(
        summary_model(&cfg, &crate::agents::codex::Codex::new("/x".into())),
        "gpt-6-luna"
    );
    cfg.summary.model = " opus ".into();
    assert_eq!(summary_model(&cfg, &claude()), "opus");
}

fn fixture_session(path: &Path) -> Session {
    Session {
        id: "s1".into(),
        title: Some("Demo".into()),
        cwd: Some("/tmp/demo".into()),
        kind: Some("interactive".into()),
        prompt_count: 3,
        first_prompt: Some("start".into()),
        transcript_path: Some(path.to_string_lossy().into()),
        transcript_state: Some("present".into()),
        ..Default::default()
    }
}

fn line(role: &str, content: Value) -> String {
    format!(
        "{}\n",
        json!({"message": {"content": content}, "type": role, "timestamp": "2026-11-01T10:00:00Z"})
    )
}

#[test]
fn excerpt_masks_and_skips_tool_results() {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join("t.jsonl");
    let mut f = std::fs::File::create(&p).unwrap();
    let w = |f: &mut std::fs::File, s: String| f.write_all(s.as_bytes()).unwrap();
    w(
        &mut f,
        "{\"type\":\"attachment\",\"x\":\"MEMORY\"}\n".into(),
    );
    w(&mut f, "garbage line\n".into());
    w(
        &mut f,
        line("user", json!("deploy it, token=supersecret123")),
    );
    w(
        &mut f,
        line(
            "assistant",
            json!([
                {"type":"text","text":"Running the build"},
                {"type":"tool_use","id":"t1","name":"Bash","input":{"command":"make build\nmore"}},
                {"type":"tool_use","id":"t2","name":"Read","input":{"file_path":"/x"}},
                {"type":"tool_use","id":"t3","name":"Edit","input":{"file_path":"/src/a.rs"}}
            ]),
        ),
    );
    w(
        &mut f,
        line(
            "user",
            json!([
                {"type":"tool_result","tool_use_id":"t1","content":"SECRET-BODY-OUTPUT"},
                {"type":"tool_result","tool_use_id":"t3","is_error":true,"content":"boom failed"}
            ]),
        ),
    );
    let db = Db::open_memory().unwrap();
    let ex = build_excerpt(&db, &claude(), &fixture_session(&p)).unwrap();
    assert!(ex.text.contains("token=[masked]"));
    assert!(!ex.text.contains("supersecret"));
    assert!(!ex.text.contains("SECRET-BODY-OUTPUT"));
    assert!(!ex.text.contains("MEMORY"));
    assert!(ex.text.contains("> Bash: make build more"));
    assert!(ex.text.contains("> Edit: /src/a.rs"));
    assert!(!ex.text.contains("Read:"));
    assert!(ex.text.contains("error: boom failed"));
    assert!(ex.text.contains("[assistant] Running the build"));
}

/// `docs/security.md` says it: a failed call adds `error:` and the first 160 characters of its
/// text, masked like the rest of the excerpt. A call that worked adds no output.
#[test]
fn a_failed_tool_call_puts_its_first_160_characters_in_the_excerpt_masked() {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join("t.jsonl");
    let said = format!("cat: .env: password=hunter2hunter2 {}", "z".repeat(300));
    assert_eq!(said.chars().take(160).filter(|c| *c == 'z').count(), 125);
    let text = [
        line("user", json!("show me the env")),
        line(
            "assistant",
            json!([{"type":"tool_use","id":"t1","name":"Bash","input":{"command":"cat .env"}}]),
        ),
        line(
            "user",
            json!([{"type":"tool_result","tool_use_id":"t1","is_error":true,"content":said}]),
        ),
    ]
    .concat();
    std::fs::write(&p, text).unwrap();
    let db = Db::open_memory().unwrap();
    let ex = build_excerpt(&db, &claude(), &fixture_session(&p)).unwrap();
    let failed = ex.text.lines().find(|l| l.contains("error:")).unwrap();
    assert!(failed.contains("password=[masked]"), "{failed}");
    assert_eq!(failed.matches('z').count(), 125, "{failed}");
}

#[test]
fn excerpt_size_cap_and_message_limit() {
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join("t.jsonl");
    let mut f = std::fs::File::create(&p).unwrap();
    for i in 0..100 {
        let big = format!("{} m{i}", "x".repeat(5_000));
        f.write_all(line("user", json!(big)).as_bytes()).unwrap();
    }
    let db = Db::open_memory().unwrap();
    let ex = build_excerpt(&db, &claude(), &fixture_session(&p)).unwrap();
    assert!(ex.text.len() <= EXCERPT_CAP, "{}", ex.text.len());
    assert!(ex.text.contains("m99\n"));
    assert!(!ex.text.contains("m60\n"));
    // each message keeps at most 1.5 KB, from the end
    assert!(!ex.text.contains(&"x".repeat(1_600)));
}

#[test]
fn parses_recorded_result_and_stores() {
    let reply = |output: Value| HeadlessReply {
        output,
        duration_ms: 3210,
        usage: json!({"input_tokens": 10, "output_tokens": 5}),
        cost_usd: Some(0.0123),
    };
    let r = call_result(reply(json!({
        "status": "done", "state": "PR merged", "next": "ignored when done",
        "topics": [
            {"key": "pr", "title": "The PR", "status": "done", "next": ""},
            {"key": "", "title": "x", "status": "done", "next": ""}
        ]
    })))
    .unwrap();
    assert_eq!(r.summary.status, AiStatus::Done);
    assert_eq!(r.summary.next, "");
    assert_eq!(r.summary.topics.len(), 1);
    assert_eq!(r.duration_ms, 3210);
    assert!(call_result(reply(json!({"status": "bogus"}))).is_err());

    let db = Db::open_memory().unwrap();
    db.conn
        .execute("INSERT INTO session(id,title) VALUES('s1','T')", [])
        .unwrap();
    db.conn
        .execute(
            "INSERT INTO stream(session_id,kind,key,title) VALUES('s1','topic','old','Old')",
            [],
        )
        .unwrap();
    let s = db.session_by_id("s1").unwrap().unwrap();
    store(&db, &s, "h", &r, json!({"wall_ms": 5})).unwrap();
    let s = db.session_by_id("s1").unwrap().unwrap();
    assert_eq!(s.ai_status.as_deref(), Some("done"));
    assert_eq!(s.state_line.as_deref(), Some("PR merged"));
    assert_eq!(s.summary_input_hash.as_deref(), Some("h"));
    let topics: Vec<String> = db
        .streams_for("s1")
        .unwrap()
        .into_iter()
        .filter(|x| x.kind == "topic")
        .map(|x| x.key)
        .collect();
    assert_eq!(topics, vec!["pr"]);
    let payload: String = db
        .conn
        .query_row("SELECT payload FROM event WHERE kind='summary'", [], |r| {
            r.get(0)
        })
        .unwrap();
    assert!(payload.contains("0.0123") && payload.contains("output_tokens"));
}

#[test]
fn the_prompt_names_the_agent_and_not_the_user() {
    let p = system_prompt("Claude");
    assert!(p.contains("\"Claude\" for the agent") && p.contains("\"You\" for the user"));
    assert!(!p.contains("{agent}"));
    // the excerpt and its hash follow the agent's name
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("t.jsonl");
    std::fs::write(&path, line("user", json!("hello"))).unwrap();
    let db = Db::open_memory().unwrap();
    let ex = build_excerpt(&db, &claude(), &fixture_session(&path)).unwrap();
    assert!(ex.system.contains("Claude session"));
}

#[test]
fn skip_rules() {
    let mut cfg = Config::default();
    // the fixture's folder is a temp one, which eye leaves out by default
    cfg.exclude.temp = false;
    let mut s = fixture_session(Path::new("/x"));
    assert_eq!(skip_reason(&cfg, &s), None);
    s.prompt_count = 0;
    assert_eq!(skip_reason(&cfg, &s), Some("no prompts"));
    s.prompt_count = 2;
    s.archived = true;
    assert_eq!(skip_reason(&cfg, &s), Some("archived"));
    s.archived = false;
    s.kind = Some("history_only".into());
    assert!(skip_reason(&cfg, &s).is_some());
}
