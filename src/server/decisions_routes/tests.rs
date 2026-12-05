use super::super::test_support::*;
use crate::config::Config;
use crate::decisions::items::{put, Item, Kind, Status};
use crate::decisions::{self, Options};
use crate::util::{now_ms, DAY_MS};
use axum::http::StatusCode;
use serde_json::Value;

/// A session in `cwd`, titled `title`, last active now.
fn session(e: &Env, id: &str, cwd: &str, title: &str) {
    e.db.conn
        .execute(
            "INSERT INTO session(id, agent, cwd, repo_root, title, origin, last_activity_at, archived)
             VALUES(?1,'claude',?2,NULL,?3,'terminal',?4,0)",
            rusqlite::params![id, cwd, title, now_ms()],
        )
        .unwrap();
}

fn found(e: &Env, id: &str, items: &[(Kind, &str, &str, Status, &str, i64)]) {
    let items: Vec<Item> = items
        .iter()
        .map(|&(kind, key, text, status, quote, days)| Item {
            kind,
            key: key.into(),
            text: text.into(),
            quote: quote.into(),
            status,
            at: now_ms() - days * DAY_MS,
        })
        .collect();
    put(&e.db.conn, id, &items).unwrap();
}

/// Three projects: alpha has two decisions and an open question, beta a decision and a question,
/// gamma one decision.
fn seeded() -> Env {
    let e = env_cfg(Config::parse("").unwrap());
    session(&e, "aaaaaaaa-1111", "/work/alpha", "login rework");
    session(&e, "bbbbbbbb-2222", "/work/beta", "billing spike");
    session(&e, "cccccccc-3333", "/work/gamma", "queue library");
    found(
        &e,
        "aaaaaaaa-1111",
        &[
            (
                Kind::Decision,
                "d1",
                "No password fallback",
                Status::Accepted,
                "drop the fallback",
                1,
            ),
            (
                Kind::Decision,
                "d2",
                "Single sign-on for teams",
                Status::Deferred,
                "later, after launch",
                4,
            ),
            (
                Kind::Question,
                "q1",
                "Who rotates the signing key?",
                Status::Open,
                "who rotates it",
                1,
            ),
        ],
    );
    found(
        &e,
        "bbbbbbbb-2222",
        &[
            (
                Kind::Decision,
                "d1",
                "Count cached tokens as input",
                Status::Accepted,
                "cached",
                9,
            ),
            (
                Kind::Question,
                "q1",
                "Which currency does billing round in?",
                Status::Open,
                "which currency",
                2,
            ),
        ],
    );
    found(
        &e,
        "cccccccc-3333",
        &[(
            Kind::Decision,
            "d1",
            "Use the queue crate",
            Status::Rejected,
            "no, too heavy",
            3,
        )],
    );
    e
}

async fn get_json(e: &Env, uri: &str) -> (StatusCode, Value) {
    call(e, req("GET", uri, None)).await
}

fn texts(v: &Value) -> Vec<&str> {
    v["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["text"].as_str().unwrap())
        .collect()
}

#[tokio::test]
async fn it_is_the_log_the_command_prints_as_json_for_every_project() {
    let e = seeded();
    let (s, v) = get_json(&e, "/api/decisions?limit=100").await;
    assert_eq!(s, StatusCode::OK);
    // the server runs in no project's folder: no words still means every project
    assert_eq!(v["header"], "all projects · 4 decisions, 2 open questions");
    assert_eq!(v["project"], Value::Null);
    let same = decisions::build(
        &e.db,
        &Config::parse("").unwrap(),
        &Options {
            everywhere: true,
            limit: 100,
            ..Options::default()
        },
        None,
        now_ms(),
    )
    .unwrap();
    assert_eq!(v, same.to_json());
    // decisions newest first, then the open questions newest first; each item says its project
    assert_eq!(
        texts(&v),
        [
            "No password fallback",
            "Use the queue crate",
            "Single sign-on for teams",
            "Count cached tokens as input",
            "Who rotates the signing key?",
            "Which currency does billing round in?",
        ]
    );
    let projects: Vec<&str> = v["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["session"]["project"].as_str().unwrap())
        .collect();
    assert_eq!(
        projects,
        ["alpha", "gamma", "alpha", "beta", "alpha", "beta"]
    );
    assert_eq!(v["items"][0]["session"]["id"], "aaaaaaaa-1111");
    // the day is the server's text
    let first = &v["items"][0];
    assert_eq!(
        first["date"],
        crate::util::fmt_day(first["at"].as_i64().unwrap(), now_ms())
    );
}

#[tokio::test]
async fn words_open_and_project_narrow_it_and_the_counts_say_how_many_matched() {
    let e = seeded();
    let (_, v) = get_json(&e, "/api/decisions?q=billing&limit=100").await;
    assert_eq!(texts(&v), ["Which currency does billing round in?"]);
    assert_eq!(
        (v["decisions"].clone(), v["open"].clone()),
        (0.into(), 1.into())
    );
    let (_, v) = get_json(&e, "/api/decisions?open=1&limit=100").await;
    assert_eq!(v["items"].as_array().unwrap().len(), 2);
    assert_eq!(v["decisions"], 0);
    let (_, v) = get_json(&e, "/api/decisions?project=ALPHA&limit=100").await;
    assert_eq!(v["header"], "ALPHA · 2 decisions, 1 open question");
    // words from the quote count too, and several words are searched as `eye find` does
    let (_, v) = get_json(&e, "/api/decisions?q=drop%20fallback&limit=100").await;
    assert_eq!(texts(&v), ["No password fallback"]);
    // an empty project name is no project
    let (_, v) = get_json(&e, "/api/decisions?project=&limit=100").await;
    assert_eq!(v["items"].as_array().unwrap().len(), 6);
}

#[tokio::test]
async fn a_limit_cuts_the_items_and_the_counts_stay_whole() {
    let e = seeded();
    let (_, v) = get_json(&e, "/api/decisions?limit=2").await;
    assert_eq!(v["items"].as_array().unwrap().len(), 2);
    assert_eq!(
        (v["decisions"].clone(), v["open"].clone(), v["more"].clone()),
        (4.into(), 2.into(), 4.into())
    );
    // with no limit it is the command's 30
    let (_, v) = get_json(&e, "/api/decisions").await;
    assert_eq!(v["items"].as_array().unwrap().len(), 6);
    for bad in ["0", "5001", "-1", "many"] {
        let (s, _) = get_json(&e, &format!("/api/decisions?limit={bad}")).await;
        assert_eq!(s, StatusCode::BAD_REQUEST, "limit={bad}");
    }
    let (s, v) = get_json(&e, "/api/decisions?limit=0").await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    assert!(
        v["error"].as_str().unwrap().contains("from 1 to 5000"),
        "{v}"
    );
}

#[tokio::test]
async fn hidden_and_archived_sessions_are_left_out_until_all_asks_for_them() {
    let e = seeded();
    e.db.conn
        .execute("UPDATE session SET hidden=1 WHERE id='bbbbbbbb-2222'", [])
        .unwrap();
    e.db.conn
        .execute("UPDATE session SET archived=1 WHERE id='cccccccc-3333'", [])
        .unwrap();
    let (_, v) = get_json(&e, "/api/decisions?limit=100").await;
    assert_eq!(v["header"], "all projects · 2 decisions, 1 open question");
    assert!(v["items"]
        .as_array()
        .unwrap()
        .iter()
        .all(|i| i["session"]["project"] == "alpha"));
    let (_, v) = get_json(&e, "/api/decisions?all=1&limit=100").await;
    assert_eq!(v["header"], "all projects · 4 decisions, 2 open questions");
    let (_, v) = get_json(&e, "/api/decisions?all=true&limit=100").await;
    assert_eq!(v["items"].as_array().unwrap().len(), 6);
    // only `1` and `true` turn it on
    let (_, v) = get_json(&e, "/api/decisions?all=0&limit=100").await;
    assert_eq!(v["items"].as_array().unwrap().len(), 3);
}

#[tokio::test]
async fn a_session_a_program_started_is_not_listed() {
    let e = seeded();
    e.db.conn
        .execute(
            "UPDATE session SET origin='headless' WHERE id='aaaaaaaa-1111'",
            [],
        )
        .unwrap();
    let (_, v) = get_json(&e, "/api/decisions?all=1&limit=100").await;
    assert!(v["items"]
        .as_array()
        .unwrap()
        .iter()
        .all(|i| i["session"]["project"] != "alpha"));
}

#[tokio::test]
async fn words_with_nothing_to_search_for_are_a_bad_request_and_an_empty_log_says_so() {
    let e = seeded();
    let (s, v) = get_json(&e, "/api/decisions?q=..%20%3F").await;
    assert_eq!(s, StatusCode::BAD_REQUEST);
    assert_eq!(v["error"], "nothing to search for in those words");
    let (_, v) = get_json(&e, "/api/decisions?q=zzzzzz").await;
    assert_eq!(v["items"].as_array().unwrap().len(), 0);
    let blank = env();
    let (s, v) = get_json(&blank, "/api/decisions").await;
    assert_eq!(s, StatusCode::OK);
    assert_eq!(v["items"].as_array().unwrap().len(), 0);
    assert_eq!(
        (v["decisions"].clone(), v["open"].clone()),
        (0.into(), 0.into())
    );
}

/// Every key of an object, at any depth.
fn keys(v: &Value, out: &mut Vec<String>) {
    match v {
        Value::Object(o) => {
            for (k, v) in o {
                out.push(k.clone());
                keys(v, out);
            }
        }
        Value::Array(a) => a.iter().for_each(|v| keys(v, out)),
        _ => {}
    }
}

/// Does `key` stand in `text` as a whole word?
fn has_word(text: &str, key: &str) -> bool {
    let is_word = |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric() || c == '_');
    text.match_indices(key).any(|(i, _)| {
        !is_word(text[..i].chars().next_back()) && !is_word(text[i + key.len()..].chars().next())
    })
}

#[tokio::test]
async fn every_key_of_the_answer_is_in_the_api_docs_and_the_face_types() {
    let api = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/docs/api.md"));
    let types = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/face/src/api/decisions.ts"
    ));
    let row = api
        .lines()
        .find(|l| l.starts_with("| `GET /api/decisions"))
        .expect("the route has a row in docs/api.md");
    let e = seeded();
    let (_, v) = get_json(&e, "/api/decisions?limit=100").await;
    let mut all = vec![];
    keys(&v, &mut all);
    for key in all {
        assert!(has_word(row, &key), "{key} is not in docs/api.md");
        assert!(has_word(types, &key), "{key} is not in api/decisions.ts");
    }
    // the parameters are in the docs too
    for param in ["q", "open", "project", "all", "limit"] {
        assert!(has_word(row, param), "{param} is not in docs/api.md");
    }
}
