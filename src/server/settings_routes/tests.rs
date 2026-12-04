use crate::server::test_support::*;
use axum::http::StatusCode;
use serde_json::{json, Value};

fn config_path(e: &Env) -> std::path::PathBuf {
    e._tmp.path().join("home").join("config.toml")
}

async fn post(e: &Env, body: Value) -> (StatusCode, Value) {
    call(e, req("POST", "/api/settings", Some(body))).await
}

/// Does `key` stand in `text` as a whole word?
fn has_word(text: &str, key: &str) -> bool {
    let is_word = |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric() || c == '_');
    text.match_indices(key).any(|(i, _)| {
        !is_word(text[..i].chars().next_back()) && !is_word(text[i + key.len()..].chars().next())
    })
}

#[test]
fn every_setting_and_its_fields_are_in_the_api_docs_the_config_docs_and_the_types() {
    let api = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/docs/api.md"));
    let config = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/docs/config.md"));
    let types = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/face/src/api/settings.ts"
    ));
    // the route's own row of api.md, and the settings types of api/settings.ts
    let row = api
        .lines()
        .find(|l| l.starts_with("| `GET /api/settings`"))
        .unwrap();
    let from = types.find("One setting of GET /api/settings").unwrap();
    let typed = &types[from..types[from..].find("SettingsInput").unwrap() + from];
    let cfg = crate::config::Config::default();
    // a machine with a program's sessions, so `board.quiet` has a choice to describe
    let found = [crate::quiet::Found {
        origin: "app",
        sessions: 5,
        needs_you: 2,
    }];
    for key in super::KEYS {
        assert!(
            row.contains(&format!("`{key}`")),
            "{key} is not in docs/api.md"
        );
        assert!(
            typed.contains(&format!("'{key}'")),
            "{key} is not in api/settings.ts"
        );
        // config.md names a key under its table: `[clock]` and then `break_minutes`
        let (table, name) = key.split_once('.').unwrap();
        assert!(
            config.contains(&format!("[{table}]")) && config.contains(name),
            "{key} is not in docs/config.md"
        );
        let described = super::describe(&cfg, key, &found);
        let mut fields: Vec<&String> = described.as_object().unwrap().keys().collect();
        // and the fields of a choice that is an object (`agents.enabled`, `board.quiet`)
        if let Some(choice) = described["choices"].get(0).and_then(Value::as_object) {
            fields.extend(choice.keys());
        }
        for field in fields {
            assert!(has_word(row, field), "{key}: {field} is not in docs/api.md");
            assert!(
                has_word(typed, field),
                "{key}: {field} is not in api/settings.ts"
            );
        }
    }
}

#[tokio::test]
async fn the_model_names_the_summary_agent_its_default_and_the_names_it_takes() {
    let e = env();
    let (_, v) = call(&e, req("GET", "/api/settings", None)).await;
    let m = &v["settings"]["summary.model"];
    // Claude Code's three aliases, as `claude --help` gives them
    for (field, want) in [
        ("type", json!("text")),
        ("max", json!(64)),
        ("value", json!("")),
        ("restart", json!(true)),
        ("agent", json!("Claude Code")),
        ("default", json!("haiku")),
        ("choices", json!(["haiku", "sonnet", "opus"])),
    ] {
        assert_eq!(m[field], want, "{field}");
    }
    let known = crate::agents::known(&crate::config::Config::default());
    let default_of = |id: &str| known.get(id).unwrap().default_summary_model();
    // `[summary] agent` when the file names one, else the first enabled agent; an agent that
    // lists no more names offers only its default
    for (file, agent, default) in [
        (
            "[agents]\nenabled = [\"claude\", \"codex\"]\n\n[summary]\nagent = \"codex\"\n",
            "Codex CLI",
            default_of("codex"),
        ),
        (
            "[agents]\nenabled = [\"agy\", \"claude\"]\n",
            "Antigravity CLI",
            default_of("agy"),
        ),
        ("[agents]\nenabled = [\"opencode\"]\n", "OpenCode", "free"),
    ] {
        std::fs::write(config_path(&e), file).unwrap();
        let (_, v) = call(&e, req("GET", "/api/settings", None)).await;
        let m = &v["settings"]["summary.model"];
        assert_eq!(m["agent"], agent, "{file}");
        assert_eq!(m["default"], default, "{file}");
        assert_eq!(m["choices"], json!([default]), "{file}");
    }
    // no agent writes summaries: nothing to name or offer
    std::fs::write(config_path(&e), "[agents]\nenabled = []\n").unwrap();
    let (_, v) = call(&e, req("GET", "/api/settings", None)).await;
    let m = &v["settings"]["summary.model"];
    assert_eq!(
        (&m["agent"], &m["default"], &m["choices"], &m["options"]),
        (&Value::Null, &json!(""), &json!([]), &json!([]))
    );
}

/// A home with Claude Code and Codex followed, on a Codex folder that holds the cache of a
/// real Codex, so the list of its models is the one the fixture has.
fn two_agents(e: &Env) {
    let codex = e._tmp.path().join("codex");
    std::fs::create_dir_all(&codex).unwrap();
    std::fs::write(
        codex.join("models_cache.json"),
        include_str!("../../../tests/fixtures/codex-models-cache.json"),
    )
    .unwrap();
    std::fs::write(
        config_path(e),
        format!(
            "[agents]\nenabled = [\"claude\", \"codex\"]\n[agents.codex]\ndir = \"{}\"\n",
            codex.display()
        ),
    )
    .unwrap();
}

#[tokio::test]
async fn the_gear_offers_each_agent_and_model_with_what_it_covers() {
    let e = env();
    two_agents(&e);
    let (_, v) = call(&e, req("GET", "/api/settings", None)).await;
    let m = &v["settings"]["summary.model"];
    let rows: Vec<(String, String, bool, bool, String)> = m["options"]
        .as_array()
        .unwrap()
        .iter()
        .map(|o| {
            (
                o["label"].as_str().unwrap().to_string(),
                o["value"].as_str().unwrap().to_string(),
                o["selected"].as_bool().unwrap(),
                o["decisions"].as_bool().unwrap(),
                o["covers"].as_str().unwrap().to_string(),
            )
        })
        .collect();
    let only = |why: &str| format!("summaries only: {why}");
    let want: Vec<(&str, &str, bool, bool, String)> = vec![
        (
            "Claude Code · haiku",
            "",
            true,
            false,
            only("decisions need a stronger model"),
        ),
        (
            "Claude Code · sonnet",
            "sonnet",
            false,
            true,
            "summaries and decisions".into(),
        ),
        (
            "Claude Code · opus",
            "opus",
            false,
            false,
            only("decisions not checked with this model yet"),
        ),
        (
            "Codex CLI · gpt-6-luna",
            "",
            false,
            false,
            only("decisions need a stronger model"),
        ),
        (
            "Codex CLI · gpt-5.6-luna",
            "gpt-5.6-luna",
            false,
            false,
            only("decisions not checked with this model yet"),
        ),
        (
            "Codex CLI · gpt-5.6-terra",
            "gpt-5.6-terra",
            false,
            true,
            "summaries and decisions".into(),
        ),
    ];
    let want: Vec<_> = want
        .into_iter()
        .map(|(a, b, c, d, f)| (a.to_string(), b.to_string(), c, d, f))
        .collect();
    assert_eq!(rows, want);
    assert_eq!(m["options"][0]["agent"], "claude");
    assert_eq!(m["options"][3]["agent_name"], "Codex CLI");
    assert_eq!(m["options"][3]["default"], true);
    // the pass is off with the defaults, and the gear says why
    assert_eq!(m["decisions"]["on"], false);
    assert!(m["decisions"]["text"]
        .as_str()
        .unwrap()
        .starts_with("Off: "));
}

#[tokio::test]
async fn a_pick_sets_the_agent_and_the_model_in_one_post_and_turns_the_pass_on() {
    let e = env();
    two_agents(&e);
    let (st, v) = post(
        &e,
        json!({"summary.agent": "codex", "summary.model": "gpt-5.6-terra"}),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{v}");
    let s = &v["settings"];
    assert_eq!(s["summary.agent"]["value"], "codex");
    assert_eq!(s["summary.model"]["value"], "gpt-5.6-terra");
    let selected: Vec<&str> = s["summary.model"]["options"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|o| o["selected"] == true)
        .map(|o| o["label"].as_str().unwrap())
        .collect();
    assert_eq!(selected, ["Codex CLI · gpt-5.6-terra"]);
    assert_eq!(s["summary.model"]["decisions"]["on"], true);
    assert!(s["summary.model"]["decisions"]["text"]
        .as_str()
        .unwrap()
        .starts_with("On: "));
    let text = std::fs::read_to_string(config_path(&e)).unwrap();
    assert!(
        text.contains("agent = \"codex\"") && text.contains("model = \"gpt-5.6-terra\""),
        "{text}"
    );
    // the agent's own default is an empty model; an empty agent is the first one followed
    let (st, v) = post(&e, json!({"summary.agent": "", "summary.model": ""})).await;
    assert_eq!(st, StatusCode::OK, "{v}");
    assert_eq!(v["settings"]["summary.model"]["decisions"]["on"], false);
    // an agent eye does not know, or something that is not an id, is refused and nothing is written
    let before = std::fs::read_to_string(config_path(&e)).unwrap();
    for bad in [json!("nobody"), json!(3), json!(null)] {
        let (st, v) = post(&e, json!({"summary.agent": bad, "summary.model": "sonnet"})).await;
        assert_eq!(st, StatusCode::BAD_REQUEST, "{v}");
    }
    assert_eq!(std::fs::read_to_string(config_path(&e)).unwrap(), before);
}

#[tokio::test]
async fn every_pair_the_board_offers_is_one_a_post_takes() {
    let e = env();
    two_agents(&e);
    let (_, v) = call(&e, req("GET", "/api/settings", None)).await;
    let options = v["settings"]["summary.model"]["options"]
        .as_array()
        .unwrap()
        .clone();
    assert!(options.len() >= 6);
    for o in options {
        let (agent, model) = (o["agent"].as_str().unwrap(), o["value"].as_str().unwrap());
        let (st, v) = post(&e, json!({"summary.agent": agent, "summary.model": model})).await;
        assert_eq!(st, StatusCode::OK, "{agent}: {model}: {v}");
        assert_eq!(v["settings"]["summary.model"]["value"], model);
        assert_eq!(v["settings"]["summary.agent"]["value"], agent);
    }
    // the names every agent takes, enabled or not
    for agent in crate::agents::known(&crate::config::Config::default()).iter() {
        for model in crate::agents::summary_choices(agent.as_ref()) {
            let (st, v) = post(&e, json!({"summary.model": model})).await;
            assert_eq!(st, StatusCode::OK, "{}: {model}: {v}", agent.id());
        }
    }
}

#[tokio::test]
async fn the_defaults_come_with_their_types_and_allowed_values() {
    let e = env();
    let (st, v) = call(&e, req("GET", "/api/settings", None)).await;
    assert_eq!(st, StatusCode::OK);
    let s = &v["settings"];
    assert_eq!(s.as_object().unwrap().len(), 15);
    assert_eq!(
        s["board.quiet"],
        json!({"type": "origins", "choices": [], "value": []})
    );
    assert_eq!(
        s["summary.enabled"],
        json!({"type": "bool", "value": true, "restart": true})
    );
    assert_eq!(
        s["summary.agent"],
        json!({"type": "text", "max": 64, "value": "", "restart": true})
    );
    assert_eq!(
        s["night.window"],
        json!({"type": "window", "value": "01:00-07:00"})
    );
    assert_eq!(s["night.parallel"]["max"], 8);
    assert_eq!(s["night.isolation"]["choices"], json!(["worktree", "copy"]));
    assert_eq!(s["remind.notify"]["value"], false);
    assert_eq!(s["agents.enabled"]["value"], json!(["claude"]));
    assert_eq!(s["clock.enabled"]["value"], true);
    assert_eq!(s["clock.hints"]["value"], false);
    assert_eq!(s["clock.idle"]["value"], false);
    assert!(s["clock.idle"]["available"].is_boolean());
    assert_eq!(
        s["clock.break_minutes"],
        json!({"type": "int", "min": 10, "max": 240, "value": 45})
    );
    let ids: Vec<&str> = s["agents.enabled"]["choices"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["id"].as_str().unwrap())
        .collect();
    assert_eq!(ids, ["claude", "codex", "agy", "opencode"]);
}

#[tokio::test]
async fn a_post_changes_several_keys_at_once_and_keeps_the_config() {
    let e = env();
    std::fs::write(
        config_path(&e),
        "[board]\nport = 7500 # mine\n\n[summary]\nmodel = \"haiku\" # cheap\nsomething_new = 1\n",
    )
    .unwrap();
    let (st, v) = post(
        &e,
        json!({
            "summary.model": "sonnet",
            "summary.enabled": false,
            "night.window": "23:00-5:00",
            "night.parallel": 3,
            "night.isolation": "copy",
            "remind.notify": true,
            "agents.enabled": ["codex", "claude"],
        }),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{v}");
    let s = &v["settings"];
    assert_eq!(s["summary.model"]["value"], "sonnet");
    assert_eq!(s["summary.enabled"]["value"], false);
    assert_eq!(s["night.window"]["value"], "23:00-05:00");
    assert_eq!(s["night.parallel"]["value"], 3);
    assert_eq!(s["night.isolation"]["value"], "copy");
    assert_eq!(s["remind.notify"]["value"], true);
    assert_eq!(s["agents.enabled"]["value"], json!(["codex", "claude"]));
    let text = std::fs::read_to_string(config_path(&e)).unwrap();
    assert!(text.contains("port = 7500 # mine"), "{text}");
    assert!(text.contains("model = \"sonnet\"    # cheap"), "{text}");
    assert!(text.contains("something_new = 1"), "{text}");
    let (_, again) = call(&e, req("GET", "/api/settings", None)).await;
    assert_eq!(again, v);
}

#[tokio::test]
async fn the_clock_keys_are_written_and_llm_follows_summary_until_set() {
    let e = env();
    let (_, v) = call(&e, req("GET", "/api/settings", None)).await;
    assert_eq!(v["settings"]["clock.llm"]["value"], true);
    let (st, v) = post(&e, json!({"summary.enabled": false})).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(v["settings"]["clock.llm"]["value"], false);
    let (st, v) = post(
        &e,
        json!({"clock.llm": true, "clock.hints": true, "clock.break_minutes": 30, "clock.idle": true, "clock.enabled": false}),
    )
    .await;
    assert_eq!(st, StatusCode::OK, "{v}");
    let s = &v["settings"];
    assert_eq!(s["clock.llm"]["value"], true);
    assert_eq!(s["clock.hints"]["value"], true);
    assert_eq!(s["clock.break_minutes"]["value"], 30);
    assert_eq!(s["clock.idle"]["value"], true);
    assert_eq!(s["clock.enabled"]["value"], false);
    for bad in [
        json!({"clock.break_minutes": 5}),
        json!({"clock.break_minutes": 241}),
        json!({"clock.hints": "on"}),
    ] {
        let (st, _) = post(&e, bad).await;
        assert_eq!(st, StatusCode::BAD_REQUEST);
    }
}

#[tokio::test]
async fn the_remind_route_and_this_one_agree() {
    let e = env();
    post(&e, json!({"remind.notify": true})).await;
    let (_, v) = call(&e, req("GET", "/api/remind/settings", None)).await;
    assert_eq!(v["notify"], true);
}

#[tokio::test]
async fn an_unknown_key_or_a_bad_value_is_a_400_and_writes_nothing() {
    let e = env();
    let bad = [
        json!({"board.port": 1}),
        json!({"night.allow_unsandboxed": true}),
        json!({"summary.enabled": "yes"}),
        json!({"summary.model": "a b"}),
        json!({"summary.model": "x".repeat(65)}),
        json!({"night.window": "7am"}),
        json!({"night.window": "01:00-01:00"}),
        json!({"night.parallel": 0}),
        json!({"night.parallel": 9}),
        json!({"night.parallel": "2"}),
        json!({"night.isolation": "none"}),
        json!({"agents.enabled": ["nobody"]}),
        json!({"agents.enabled": ["claude", "claude"]}),
        json!({"agents.enabled": "claude"}),
        json!({"board.quiet": ["terminal"]}),
        json!({"board.quiet": ["app", "app"]}),
        json!({"board.quiet": ["app", "App"]}),
        json!({"board.quiet": "app"}),
        json!({"board.quiet": [1]}),
        json!({}),
        json!([1]),
        // one good key does not save a request that has a bad one
        json!({"remind.notify": true, "night.parallel": 99}),
    ];
    for body in bad {
        let (st, v) = post(&e, body.clone()).await;
        assert_eq!(st, StatusCode::BAD_REQUEST, "{body}: {v}");
        assert!(v["error"].is_string());
    }
    assert!(!config_path(&e).exists(), "nothing was written");
}

#[tokio::test]
async fn quiet_offers_the_program_origins_found_here_and_the_board_follows_it_at_once() {
    let e = env();
    let now = crate::util::now_ms();
    for (id, origin, ai) in [
        ("app1", "app", "needs_you"),
        ("app2", "app", "paused"),
        ("term", "terminal", "needs_you"),
    ] {
        add_session(&e.db, id, id, Some(ai), 3, now - 60_000);
        // a folder that is there, so the session can be resumed
        let cwd = e._tmp.path().to_string_lossy().to_string();
        e.db.conn
            .execute(
                "UPDATE session SET origin=?2, cwd=?3 WHERE id=?1",
                rusqlite::params![id, origin, cwd],
            )
            .unwrap();
    }
    let app = json!({
        "id": "app", "name": "App", "about": "started by an app through an agent's SDK",
        "sessions": 2, "needs_you": 1,
    });
    let (_, v) = call(&e, req("GET", "/api/settings", None)).await;
    assert_eq!(
        v["settings"]["board.quiet"],
        json!({"type": "origins", "choices": [app], "value": []})
    );
    let needs_you = |b: &Value| card_ids(b, "needs_you");
    let (_, b) = call(&e, req("GET", "/api/board", None)).await;
    assert!(needs_you(&b).contains(&"app1".to_string()));

    // the word the board shows works too, and the file gets the origin
    let (st, v) = post(&e, json!({"board.quiet": ["App"]})).await;
    assert_eq!(st, StatusCode::OK, "{v}");
    // the count still says what it clears
    assert_eq!(
        v["settings"]["board.quiet"],
        json!({"type": "origins", "choices": [app], "value": ["app"]})
    );
    let text = std::fs::read_to_string(config_path(&e)).unwrap();
    assert!(text.contains("quiet = [\"app\"]"), "{text}");
    // the board and a card follow the file without a restart
    let (_, b) = call(&e, req("GET", "/api/board", None)).await;
    assert_eq!(needs_you(&b), ["term"]);
    assert!(!card_ids(&b, "paused").contains(&"app1".to_string()));
    let (_, c) = call(&e, req("GET", "/api/cards/app1", None)).await;
    assert_eq!(c["column"], "archive");
    // still listed and resumable, with its origin shown
    assert_eq!(
        (&c["resumable"], &c["origin"]),
        (&json!(true), &json!("app"))
    );

    // an origin set to quiet with no sessions keeps its switch
    let (_, v) = post(&e, json!({"board.quiet": ["app", "headless"]})).await;
    let ids: Vec<&str> = v["settings"]["board.quiet"]["choices"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["id"].as_str().unwrap())
        .collect();
    assert_eq!(ids, ["app", "headless"]);
    assert_eq!(v["settings"]["board.quiet"]["choices"][1]["sessions"], 0);
    post(&e, json!({"board.quiet": []})).await;
    let (_, b) = call(&e, req("GET", "/api/board", None)).await;
    assert!(needs_you(&b).contains(&"app1".to_string()));
}

#[tokio::test]
async fn an_empty_agent_list_is_allowed_as_in_the_config_file() {
    let e = env();
    let (st, v) = post(&e, json!({"agents.enabled": []})).await;
    assert_eq!(st, StatusCode::OK);
    assert_eq!(v["settings"]["agents.enabled"]["value"], json!([]));
}

#[tokio::test]
async fn a_post_with_a_config_that_does_not_parse_is_a_400_and_writes_nothing() {
    let e = env();
    let path = config_path(&e);
    std::fs::write(&path, "[remind\nnotify = false\n").unwrap();
    let (st, v) = post(&e, json!({"remind.notify": true})).await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    assert!(v["error"].as_str().unwrap().contains("does not parse"));
    assert_eq!(
        std::fs::read_to_string(&path).unwrap(),
        "[remind\nnotify = false\n"
    );
}

#[tokio::test]
async fn a_file_that_cannot_be_written_is_a_500_not_a_400() {
    let e = env();
    std::fs::create_dir(config_path(&e)).unwrap();
    let (st, v) = post(&e, json!({"remind.notify": true})).await;
    assert_eq!(st, StatusCode::INTERNAL_SERVER_ERROR, "{v}");
    assert!(v["error"].as_str().unwrap().contains("saving settings"));
}

#[tokio::test]
async fn the_ranges_come_from_the_rules_the_config_and_the_cli_use() {
    let e = env();
    let (_, v) = call(&e, req("GET", "/api/settings", None)).await;
    let s = &v["settings"];
    assert_eq!(
        s["night.parallel"]["min"],
        *crate::config::PARALLEL_RANGE.start()
    );
    assert_eq!(
        s["night.parallel"]["max"],
        *crate::config::PARALLEL_RANGE.end()
    );
    assert_eq!(
        s["clock.break_minutes"]["min"],
        *crate::config_clock::BREAK_RANGE.start()
    );
    assert_eq!(
        s["clock.break_minutes"]["max"],
        *crate::config_clock::BREAK_RANGE.end()
    );
    let (st, v) = post(&e, json!({"clock.break_minutes": 241})).await;
    assert_eq!(st, StatusCode::BAD_REQUEST);
    assert!(v["error"].as_str().unwrap().contains("from 10 to 240"));
}

#[tokio::test]
async fn the_route_keeps_the_token_host_and_origin_rules() {
    let e = env();
    let mut r = req("GET", "/api/settings", None);
    r.headers_mut().remove("x-eye-token");
    assert_eq!(call(&e, r).await.0, StatusCode::UNAUTHORIZED);
    let mut r = req("GET", "/api/settings", None);
    r.headers_mut()
        .insert("host", "evil.example:7420".parse().unwrap());
    assert_eq!(call(&e, r).await.0, StatusCode::FORBIDDEN);
    let mut r = req(
        "POST",
        "/api/settings",
        Some(json!({"remind.notify": true})),
    );
    r.headers_mut()
        .insert("origin", "http://evil.example".parse().unwrap());
    assert_eq!(call(&e, r).await.0, StatusCode::FORBIDDEN);
    assert!(!config_path(&e).exists());
}
