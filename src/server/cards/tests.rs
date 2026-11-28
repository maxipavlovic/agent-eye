use super::*;
use crate::ideas;
use crate::server::test_support::*;
use axum::http::StatusCode;

#[tokio::test]
async fn column_move_and_auto() {
    let e = env();
    let now = now_ms();
    add_session(&e.db, "aaaaaaaa-1", "T", Some("done"), 4, now - 10_000);
    let (st, c) = call(
        &e,
        req(
            "POST",
            "/api/cards/aaaaaaaa-1/column",
            Some(json!({"column": "needs_you"})),
        ),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(c["column"], "needs_you");
    assert_eq!(c["auto_column"], "done");
    assert_eq!(c["manual"], true);
    let (_, c) = call(
        &e,
        req(
            "POST",
            "/api/cards/aaaaaaaa/column",
            Some(json!({"column": "auto"})),
        ),
    )
    .await;
    assert_eq!(c["column"], "done");
    assert_eq!(c["manual"], false);
    let (st, _) = call(
        &e,
        req(
            "POST",
            "/api/cards/aaaaaaaa-1/column",
            Some(json!({"column": "nope"})),
        ),
    )
    .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    let (_, c) = call(
        &e,
        req(
            "POST",
            "/api/cards/aaaaaaaa-1/column",
            Some(json!({"column": "archive"})),
        ),
    )
    .await;
    assert_eq!(c["column"], "archive");
}

#[tokio::test]
async fn sessions_cannot_be_moved_to_ideas() {
    let e = env();
    add_session(&e.db, "aaaaaaaa-1", "Older", Some("paused"), 4, now_ms());
    let (st, c) = call(
        &e,
        req(
            "POST",
            "/api/cards/aaaaaaaa-1/column",
            Some(json!({"column": "ideas"})),
        ),
    )
    .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    assert_eq!(c["error"], "sessions cannot be moved to Ideas");
}

#[tokio::test]
async fn forget_endpoint_needs_a_confirm_and_refuses_an_open_session() {
    let e = env();
    add_session(&e.db, "aaaaaaaa-1", "t", None, 5, now_ms());
    add_session(&e.db, "bbbbbbbb-2", "u", None, 5, now_ms());
    let uri = "/api/sessions/aaaaaaaa-1/forget";
    let here = |id: &str| e.db.session_by_id(id).unwrap().is_some();
    for body in [json!({}), json!({"confirm": false, "transcript": true})] {
        let (st, v) = call(&e, req("POST", uri, Some(body))).await;
        assert_eq!(st, StatusCode::BAD_REQUEST);
        assert!(v["error"].as_str().unwrap().contains("confirm"));
        assert!(here("aaaaaaaa-1"), "nothing goes without the confirm");
    }
    e.db.conn
        .execute(
            "UPDATE session SET live_status='idle' WHERE id='aaaaaaaa-1'",
            [],
        )
        .unwrap();
    let (st, v) = call(&e, req("POST", uri, Some(json!({"confirm": true})))).await;
    assert_eq!(st, StatusCode::CONFLICT);
    assert_eq!(v["code"], "open_now");
    assert!(here("aaaaaaaa-1"));
    let (st, _) = call(
        &e,
        req(
            "POST",
            "/api/sessions/idea:1/forget",
            Some(json!({"confirm": true})),
        ),
    )
    .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    let mut r = req(
        "POST",
        "/api/sessions/bbbbbbbb-2/forget",
        Some(json!({"confirm": true})),
    );
    r.headers_mut().remove("x-eye-token");
    assert_eq!(call(&e, r).await.0, StatusCode::UNAUTHORIZED);
    assert!(here("bbbbbbbb-2"));
    let (st, v) = call(
        &e,
        req(
            "POST",
            "/api/sessions/bbbbbbbb-2/forget",
            Some(json!({"confirm": true, "transcript": true})),
        ),
    )
    .await;
    assert_eq!((st, v["ok"].as_bool()), (StatusCode::OK, Some(true)));
    assert!(!here("bbbbbbbb-2") && here("aaaaaaaa-1"));
}

#[tokio::test]
async fn hidden_endpoint_hides_and_unhides() {
    let e = env();
    add_session(&e.db, "aaaaaaaa-1", "t", None, 5, now_ms());
    let count = |v: &Value| -> usize {
        v["columns"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| c["cards"].as_array().unwrap().len())
            .sum()
    };
    let uri = "/api/cards/aaaaaaaa-1/hidden";
    let (_, b) = call(&e, req("GET", "/api/board", None)).await;
    assert_eq!(count(&b), 1);
    let (st, v) = call(&e, req("POST", uri, Some(json!({"hidden": true})))).await;
    assert_eq!((st, v["id"].as_str()), (StatusCode::OK, Some("aaaaaaaa-1")));
    let (_, b) = call(&e, req("GET", "/api/board", None)).await;
    assert_eq!(count(&b), 0);
    let (_, b) = call(&e, req("GET", "/api/board?all=1", None)).await;
    assert_eq!(count(&b), 1);
    let (st, _) = call(&e, req("POST", uri, Some(json!({"hidden": false})))).await;
    assert_eq!(st, StatusCode::OK);
    let (_, b) = call(&e, req("GET", "/api/board", None)).await;
    assert_eq!(count(&b), 1);
    // errors: bad body, unknown session, idea, no token, foreign origin
    let (st, _) = call(&e, req("POST", uri, Some(json!({"hidden": "yes"})))).await;
    assert!(st.is_client_error());
    let (st, v) = call(
        &e,
        req(
            "POST",
            "/api/cards/zzzzzzzz/hidden",
            Some(json!({"hidden": true})),
        ),
    )
    .await;
    assert_eq!(st, StatusCode::NOT_FOUND);
    assert!(v["error"].is_string());
    let (st, _) = call(
        &e,
        req(
            "POST",
            "/api/cards/idea:1/hidden",
            Some(json!({"hidden": true})),
        ),
    )
    .await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    let mut r = req("POST", uri, Some(json!({"hidden": true})));
    r.headers_mut().remove("x-eye-token");
    assert_eq!(call(&e, r).await.0, StatusCode::UNAUTHORIZED);
    let mut r = req("POST", uri, Some(json!({"hidden": true})));
    r.headers_mut().remove("origin");
    assert_eq!(call(&e, r).await.0, StatusCode::FORBIDDEN);
}

#[tokio::test]
async fn conversation_pages_back_from_the_newest() {
    let e = env();
    add_session(&e.db, "aaaaaaaa-1", "t", None, 1, now_ms());
    write_transcript(&e, "aaaaaaaa-1", 30);
    let (st, v) = call(&e, req("GET", "/api/cards/aaaaaaaa/conversation", None)).await;
    assert_eq!(st, StatusCode::OK);
    let m = v["messages"].as_array().unwrap();
    assert_eq!(m.len(), 10);
    assert_eq!(
        (m[0]["role"].as_str(), m[0]["text"].as_str()),
        (Some("user"), Some("question 25"))
    );
    assert_eq!(m[9]["text"], "answer 29");
    assert_eq!(m[9]["role"], "assistant");
    assert_eq!(
        (&m[9]["tools"], &m[9]["truncated"]),
        (&json!(0), &json!(false))
    );
    assert!(m[9]["ts"].is_i64());
    assert_eq!((&v["more"], &v["next_before"]), (&json!(true), &json!(50)));
    let (_, v) = call(
        &e,
        req(
            "GET",
            "/api/cards/aaaaaaaa-1/conversation?limit=5&before=50",
            None,
        ),
    )
    .await;
    let m = v["messages"].as_array().unwrap();
    assert_eq!(m.len(), 5);
    assert_eq!(m[0]["text"], "answer 22");
    assert_eq!(m[4]["text"], "answer 24");
    assert_eq!(v["next_before"], 45);
    // the first page of the history: nothing older
    let (_, v) = call(
        &e,
        req(
            "GET",
            "/api/cards/aaaaaaaa-1/conversation?limit=500&before=3",
            None,
        ),
    )
    .await;
    assert_eq!(v["messages"].as_array().unwrap().len(), 3);
    assert_eq!(
        (&v["more"], &v["next_before"]),
        (&json!(false), &Value::Null)
    );
    // limit is capped at 50
    let (_, v) = call(
        &e,
        req("GET", "/api/cards/aaaaaaaa-1/conversation?limit=500", None),
    )
    .await;
    assert_eq!(v["messages"].as_array().unwrap().len(), 50);
}

#[tokio::test]
async fn conversation_errors() {
    let e = env();
    add_session(&e.db, "aaaaaaaa-1", "t", None, 1, now_ms());
    ideas::add(
        &e.db,
        &ideas::NewIdea {
            title: "i",
            notes: Some("n"),
            folder: Some("/tmp"),
            ..Default::default()
        },
    )
    .unwrap();
    let get = |u: &str| req("GET", u, None);
    assert_eq!(
        call(&e, get("/api/cards/zzzzzzzz/conversation")).await.0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        call(&e, get("/api/cards/idea:1/conversation")).await.0,
        StatusCode::BAD_REQUEST
    );
    // known session, no transcript and no archive copy
    let (st, v) = call(&e, get("/api/cards/aaaaaaaa-1/conversation")).await;
    assert_eq!(st, StatusCode::NOT_FOUND);
    assert_eq!(
        v["error"],
        "the conversation of this session cannot be read"
    );
    let mut r = get("/api/cards/aaaaaaaa-1/conversation");
    r.headers_mut().remove("x-eye-token");
    assert_eq!(call(&e, r).await.0, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn a_conversation_that_cannot_be_read_does_not_name_the_transcripts_path() {
    let e = env();
    add_session(&e.db, "aaaaaaaa-1", "t", None, 1, now_ms());
    // a transcript that is there and cannot be opened: the open error names its path
    write_transcript(&e, "aaaaaaaa-1", 1);
    let path: String =
        e.db.conn
            .query_row(
                "SELECT transcript_path FROM session WHERE id='aaaaaaaa-1'",
                [],
                |r| r.get(0),
            )
            .unwrap();
    std::fs::set_permissions(&path, std::os::unix::fs::PermissionsExt::from_mode(0o000)).unwrap();
    // a process that may read anything (root in a container) is not refused: nothing to test
    if std::fs::File::open(&path).is_ok() {
        return;
    }
    let (st, v) = call(&e, req("GET", "/api/cards/aaaaaaaa-1/conversation", None)).await;
    assert_eq!(st, StatusCode::NOT_FOUND);
    assert!(!v.to_string().contains(&path), "{v}");
    // the log has the path and the cause
    let log = std::fs::read_to_string(e._tmp.path().join("home/logs/daemon.log")).unwrap();
    assert!(
        log.contains("GET /api/cards/aaaaaaaa-1/conversation: 404") && log.contains(&path),
        "{log}"
    );
}

#[tokio::test]
async fn export_downloads_one_page_even_when_the_agent_deleted_the_transcript() {
    use crate::paths::Paths;
    use crate::server::test_support::raw;
    let e = env();
    add_session(&e.db, "aaaaaaaa-1", "Fix the thing", None, 1, now_ms());
    let secret = "ghp_AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA";
    // where the agent keeps it: archiving copies only the agent's own transcripts
    let t = e
        ._tmp
        .path()
        .join("claude/projects/-tmp-demo/aaaaaaaa-1.jsonl");
    std::fs::create_dir_all(t.parent().unwrap()).unwrap();
    std::fs::write(
        &t,
        format!("{{\"type\":\"user\",\"timestamp\":\"2026-11-08T10:00:00.000Z\",\"message\":{{\"content\":\"token {secret} please\"}}}}\n{{\"type\":\"assistant\",\"timestamp\":\"2026-11-08T10:00:05.000Z\",\"message\":{{\"content\":[{{\"type\":\"text\",\"text\":\"all done\"}}]}}}}\n"),
    )
    .unwrap();
    e.db.conn
        .execute(
            "UPDATE session SET transcript_path=?1, project_dir='-tmp-demo' WHERE id='aaaaaaaa-1'",
            [t.to_string_lossy()],
        )
        .unwrap();
    // archived, then deleted by the agent: the page is made from the archive copy
    let paths = Paths {
        home: e._tmp.path().join("home"),
    };
    let cfg = crate::config::Config::with_claude_dir(&e._tmp.path().join("claude"));
    crate::archive::archive_session(&e.db, &paths, &crate::agents::enabled(&cfg), "aaaaaaaa-1")
        .unwrap();
    std::fs::remove_file(&t).unwrap();
    let (st, h, body) = raw(
        &e,
        req("GET", "/api/sessions/aaaaaaaa/export?format=html", None),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{body}");
    assert!(h["content-type"].to_str().unwrap().starts_with("text/html"));
    let cd = h["content-disposition"].to_str().unwrap();
    assert!(
        cd.starts_with("attachment; filename=\"eye-aaaaaaaa-fix-the-thing.html"),
        "{cd}"
    );
    assert!(
        body.contains("all done") && body.contains("[masked]"),
        "{body}"
    );
    assert!(!body.contains(secret));
    let (st, h, body) = raw(
        &e,
        req("GET", "/api/sessions/aaaaaaaa-1/export?format=md", None),
    )
    .await;
    assert_eq!(st, StatusCode::OK);
    assert!(h["content-type"]
        .to_str()
        .unwrap()
        .starts_with("text/markdown"));
    assert!(body.starts_with("# Fix the thing"));
    // errors: unknown session, idea, bad format, no token
    let get = |u: &str| req("GET", u, None);
    assert_eq!(
        call(&e, get("/api/sessions/zzzzzzzz/export")).await.0,
        StatusCode::NOT_FOUND
    );
    assert_eq!(
        call(&e, get("/api/sessions/idea:1/export")).await.0,
        StatusCode::BAD_REQUEST
    );
    assert_eq!(
        call(&e, get("/api/sessions/aaaaaaaa-1/export?format=pdf"))
            .await
            .0,
        StatusCode::BAD_REQUEST
    );
    let mut r = get("/api/sessions/aaaaaaaa-1/export");
    r.headers_mut().remove("x-eye-token");
    assert_eq!(call(&e, r).await.0, StatusCode::UNAUTHORIZED);
}

#[tokio::test]
async fn resume_refuses_a_folder_with_control_characters_and_says_why() {
    let e = env();
    add_session(&e.db, "aaaaaaaa-1", "t", None, 1, now_ms());
    e.db.conn
        .execute(
            "UPDATE session SET cwd='/tmp/x\u{1b}[2Jrm' WHERE id='aaaaaaaa-1'",
            [],
        )
        .unwrap();
    let uri = "/api/cards/aaaaaaaa-1/resume";
    for body in [json!({"dry_run": true}), json!({"fork": true})] {
        let (st, r) = call(&e, req("POST", uri, Some(body))).await;
        assert_eq!(st, StatusCode::BAD_REQUEST);
        assert!(
            r["error"].as_str().unwrap().contains("control characters"),
            "{r}"
        );
    }
    let (_, c) = call(&e, req("GET", "/api/cards/aaaaaaaa-1", None)).await;
    assert!(c["resume_cmd"].is_null() && c["resumable"] == false, "{c}");
}

#[tokio::test]
async fn the_card_and_the_plan_say_what_resume_will_do() {
    let cfg = |setting: &str| {
        crate::config::Config::parse(&format!("[board]\nresume = \"{setting}\"")).unwrap()
    };
    let e = env_cfg(cfg("copy"));
    add_session(&e.db, "aaaaaaaa-1", "t", None, 1, now_ms());
    let (_, c) = call(&e, req("GET", "/api/cards/aaaaaaaa-1", None)).await;
    assert_eq!(c["resume_mode"], "copy");
    assert!(c["resume_terminal"].is_null(), "{c}");
    let uri = "/api/cards/aaaaaaaa-1/resume";
    let (_, r) = call(&e, req("POST", uri, None)).await;
    assert_eq!(r["mode"], "copy");
    assert!(r["terminal"].is_null() && r["applescript"].is_null(), "{r}");
    // the detail and the plan come from the same answer
    let e = env_cfg(cfg("auto"));
    add_session(&e.db, "aaaaaaaa-1", "t", None, 1, now_ms());
    let (_, c) = call(&e, req("GET", "/api/cards/aaaaaaaa-1", None)).await;
    let (_, r) = call(&e, req("POST", uri, None)).await;
    assert_eq!(c["resume_mode"], r["mode"]);
    assert_eq!(c["resume_terminal"], r["terminal"]);
    // a command line of an idea that has no session yet
    let (_, i) = call(
        &e,
        req(
            "POST",
            "/api/ideas",
            Some(json!({"title": "x", "folder": "/tmp/x"})),
        ),
    )
    .await;
    let (_, c) = call(
        &e,
        req(
            "GET",
            &format!("/api/cards/{}", i["id"].as_str().unwrap()),
            None,
        ),
    )
    .await;
    assert!(
        ["iterm", "terminal", "copy"].contains(&c["resume_mode"].as_str().unwrap()),
        "{c}"
    );
}

#[tokio::test]
async fn resume_can_fork() {
    let e = env();
    add_session(&e.db, "aaaaaaaa-1", "t", None, 1, now_ms());
    let uri = "/api/cards/aaaaaaaa-1/resume";
    let (_, r) = call(&e, req("POST", uri, Some(json!({"fork": true})))).await;
    assert_eq!(r["dry_run"], true);
    assert_eq!(
        r["command"],
        "cd '/tmp/demo' && claude --resume aaaaaaaa-1 --fork-session"
    );
    // `auto` comes to what this machine can do: an iTerm2 tab carries its AppleScript, the
    // other modes have none, and only a Linux terminal has a name
    let mode = r["mode"].as_str().unwrap();
    assert!(["iterm", "terminal", "copy"].contains(&mode), "{r}");
    assert_eq!(r["applescript"].is_string(), mode == "iterm", "{r}");
    if mode == "iterm" {
        assert!(r["applescript"]
            .as_str()
            .unwrap()
            .contains("--fork-session"));
    }
    assert!(r["terminal"].is_null() || mode == "terminal", "{r}");
    let (_, r) = call(
        &e,
        req("POST", uri, Some(json!({"fork": false, "dry_run": true}))),
    )
    .await;
    assert_eq!(r["command"], "cd '/tmp/demo' && claude --resume aaaaaaaa-1");
}
