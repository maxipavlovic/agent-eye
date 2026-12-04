use super::super::test_support::*;
use crate::config::Config;
use crate::usage::day_of;
use crate::util::now_ms;
use axum::http::StatusCode;
use serde_json::{json, Value};

/// A config that counts sessions in `/tmp/demo`, where the helpers put them.
fn cfg() -> Config {
    Config::parse("[exclude]\ntemp = false\n").unwrap()
}

/// Today as the route counts it.
fn today() -> String {
    day_of(now_ms(), &crate::worked::summary::local_offset_ms)
}

/// One day of one tool of a session: `[calls, errors, blocked, declined, interrupted, unknown]`.
fn tool_day(e: &Env, sid: &str, tool: &str, sub: i64, n: [i64; 6]) {
    e.db.conn
        .execute(
            "INSERT INTO tool_day(session_id, day, agent, tool, sub, calls, errors, blocked, declined, interrupted, unknown, out_bytes)
             VALUES(?1,?2,'claude',?3,?4,?5,?6,?7,?8,?9,?10,?5*100)",
            rusqlite::params![sid, today(), tool, sub, n[0], n[1], n[2], n[3], n[4], n[5]],
        )
        .unwrap();
}

fn program_day(e: &Env, sid: &str, program: &str, lines: i64, starts: i64) {
    e.db.conn
        .execute(
            "INSERT INTO program_day(session_id, day, program, lines, starts) VALUES(?1,?2,?3,?4,?5)",
            rusqlite::params![sid, today(), program, lines, starts],
        )
        .unwrap();
}

/// Two sessions with a main thread and a sub-agent, an MCP tool, a name that never ran, a program
/// that starts commands and one that only filters.
fn seeded() -> Env {
    let e = env_cfg(cfg());
    add_session(&e.db, "a1", "one", None, 1, now_ms());
    add_session(&e.db, "a2", "two", None, 1, now_ms());
    // what the two sessions listed when they started: the Slack server and the instructions file
    for (sid, kind, name, items, chars) in [
        ("a1", "server", "claude_ai_Slack", 3, 4_400),
        ("a2", "server", "claude_ai_Slack", 3, 4_400),
        ("a1", "instructions", "CLAUDE.md", 1, 7_600),
    ] {
        e.db.conn
            .execute(
                "INSERT INTO context_seen(session_id, kind, name, items, chars) VALUES(?1,?2,?3,?4,?5)",
                rusqlite::params![sid, kind, name, items, chars],
            )
            .unwrap();
    }
    tool_day(&e, "a1", "Bash", 0, [10, 1, 1, 0, 0, 0]);
    tool_day(&e, "a1", "Bash", 1, [30, 2, 0, 1, 0, 0]);
    tool_day(
        &e,
        "a2",
        "mcp__claude_ai_Slack__slack_search_public",
        0,
        [4, 0, 0, 0, 0, 0],
    );
    tool_day(&e, "a2", "bash", 0, [3, 3, 0, 0, 0, 3]);
    program_day(&e, "a1", "git", 10, 10);
    program_day(&e, "a1", "head", 20, 2);
    e
}

async fn tools(e: &Env, query: &str) -> (StatusCode, Value) {
    call(e, req("GET", &format!("/api/tools{query}"), None)).await
}

#[tokio::test]
async fn an_empty_index_answers_with_a_whole_empty_report() {
    let e = env();
    let (s, v) = tools(&e, "").await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(v["days"], 30);
    for list in ["agents", "tools", "servers", "programs", "carried"] {
        assert_eq!(v[list], json!([]), "{list}");
    }
    assert_eq!(v["totals"]["calls"], 0);
    assert_eq!(v["filters"], json!({"programs": [], "text": ""}));
    assert_eq!(v["backfill_left"], 0);
}

#[tokio::test]
async fn calls_programs_and_the_servers_sentences_come_as_the_report_has_them() {
    let e = seeded();
    let (s, v) = tools(&e, "?days=7").await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(v["days"], 7);
    let a = &v["agents"][0];
    assert_eq!(a["agent"], "claude");
    assert_eq!(a["calls"], 47);
    assert_eq!(a["sub_calls"], 30);
    // the outcomes Claude Code's records show: all of them
    assert_eq!(
        a["outcomes"],
        json!([
            "ok",
            "error",
            "blocked",
            "declined",
            "interrupted",
            "unknown"
        ])
    );
    assert_eq!(
        a["text"],
        "47 calls, 64% inside sub-agents. 12.8% failed, 1 blocked, 1 declined, 3 to tools that do not exist."
    );
    let names: Vec<&str> = v["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["tool"].as_str().unwrap())
        .collect();
    assert_eq!(
        names,
        ["Bash", "mcp__claude_ai_Slack__slack_search_public", "bash"]
    );
    assert_eq!(v["tools"][1]["kind"], "mcp");
    assert_eq!(v["tools"][1]["server"], "Slack");
    assert_eq!(v["tools"][2]["kind"], "unknown");
    assert_eq!(
        v["programs"],
        json!([{"program": "git", "starts": 10, "lines": 10}])
    );
    assert_eq!(
        v["filters"]["programs"],
        json!([{"program": "head", "piped": 18}])
    );
    assert_eq!(
        v["filters"]["text"],
        "Used as filters after a pipe: head (18)."
    );
}

#[tokio::test]
async fn what_the_sessions_carried_comes_as_the_report_lists_it() {
    let e = seeded();
    let (_, v) = tools(&e, "?days=7").await;
    let carried = v["carried"].as_array().unwrap();
    let slack = carried
        .iter()
        .find(|r| r["name"] == "Slack")
        .expect("the Slack server is carried");
    assert_eq!(slack["agent"], "claude");
    assert_eq!(slack["kind"], "mcp");
    assert_eq!(slack["from"], "connector");
    // it was listed in both sessions and called in one of them
    assert_eq!(slack["sessions"], 2);
    assert_eq!(slack["used"], 1);
    assert_eq!(slack["tokens_known"], true);
    // the cells are the server's words, and the note says nothing the cells do not
    assert_eq!(slack["size_text"], "about 1.1k tokens");
    assert_eq!(slack["used_text"], "used in 1 of 2");
    assert_eq!(slack["note"], "");
    // the instructions file is carried, and eye cannot see whether it was used
    let file = carried.iter().find(|r| r["name"] == "CLAUDE.md").unwrap();
    assert_eq!(file["kind"], "instructions");
    assert_eq!(file["used"], Value::Null);
    assert_eq!(file["used_text"], "always loaded");
    assert_eq!(file["note"], "Loaded in 1 session.");
    assert!(v["carried_text"].as_str().unwrap().contains("Claude Code"));
}

#[tokio::test]
async fn an_mcp_server_comes_as_one_row_with_the_counts_of_its_tools_and_the_totals_as_a_sum() {
    let e = seeded();
    let (_, v) = tools(&e, "?days=7").await;
    assert_eq!(v["servers"].as_array().unwrap().len(), 1);
    let slack = &v["servers"][0];
    assert_eq!(
        (slack["agent"].as_str(), slack["server"].as_str()),
        (Some("claude"), Some("Slack"))
    );
    assert_eq!(
        (slack["tools"].as_i64(), slack["calls"].as_i64()),
        (Some(1), Some(4))
    );
    assert_eq!(slack["mark"], "MCP, 1 tool");
    assert_eq!(v["totals"]["calls"], 47);
    assert_eq!(v["totals"]["sub_calls"], 30);
}

#[tokio::test]
async fn a_hidden_session_and_a_bad_window_are_left_out_and_refused() {
    let e = seeded();
    e.db.conn
        .execute("UPDATE session SET hidden=1 WHERE id='a1'", [])
        .unwrap();
    let (_, v) = tools(&e, "?days=7").await;
    assert_eq!(v["agents"][0]["calls"], 7);
    assert_eq!(v["programs"], json!([]));
    for q in ["days=0", "days=367"] {
        let (s, v) = tools(&e, &format!("?{q}")).await;
        assert_eq!(s, StatusCode::BAD_REQUEST, "{q}");
        assert!(v["error"].is_string(), "{q}");
    }
    let (s, _) = tools(&e, "?days=week").await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn the_settings_in_the_file_count_at_once() {
    let e = seeded();
    let (_, v) = tools(&e, "?days=7").await;
    assert_eq!(v["agents"][0]["calls"], 47);
    // an agent switched off in the gear is left out without a restart
    let file = e._tmp.path().join("home").join("config.toml");
    std::fs::write(
        file,
        "[agents]\nenabled = [\"codex\"]\n[exclude]\ntemp = false\n",
    )
    .unwrap();
    let (_, v) = tools(&e, "?days=7").await;
    assert_eq!(v["agents"], json!([]));
}

/// Does `key` stand in `text` as a whole word?
fn has_word(text: &str, key: &str) -> bool {
    let is_word = |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric() || c == '_');
    text.match_indices(key).any(|(i, _)| {
        !is_word(text[..i].chars().next_back()) && !is_word(text[i + key.len()..].chars().next())
    })
}

#[tokio::test]
async fn every_key_of_the_answer_is_in_the_api_docs_and_the_types() {
    let api = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/docs/api.md"));
    let types = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/face/src/api/tools.ts"
    ));
    let row = api
        .lines()
        .find(|l| l.starts_with("| `GET /api/tools"))
        .expect("the route has a row in docs/api.md");
    let (_, v) = tools(&seeded(), "?days=7").await;
    let keys = |v: &Value| -> Vec<String> { v.as_object().unwrap().keys().cloned().collect() };
    let mut all = keys(&v);
    for part in [
        &v["agents"][0],
        &v["tools"][0],
        &v["servers"][0],
        &v["totals"],
        &v["programs"][0],
        &v["filters"],
        &v["filters"]["programs"][0],
        &v["carried"][0],
    ] {
        all.extend(keys(part));
    }
    for key in all {
        assert!(has_word(row, &key), "{key} is not in docs/api.md");
        assert!(has_word(types, &key), "{key} is not in api/tools.ts");
    }
}
