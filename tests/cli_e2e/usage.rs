use super::*;

/// Two sessions of two agents, two models, three days.
fn usage_world() -> World {
    let w = World::new();
    let a = w.session(1, "Add dark mode", &w.dir("web-shop"), None, 10);
    let b = w.session(2, "Port the engine", &w.dir("billing"), None, 20);
    w.db()
        .conn
        .execute("UPDATE session SET agent='codex' WHERE id=?1", [&b])
        .unwrap();
    w.usage(&a, 0, "claude-opus-5-5", [1_000_000, 100_000, 0, 5_000_000]);
    w.usage(&a, 2, "claude-sonnet-5-5", [2_000_000, 200_000, 0, 0]);
    w.usage(&b, 1, "gpt-6-luna", [3_000_000, 300_000, 0, 0]);
    w.usage(&b, 40, "gpt-6-luna", [9_000_000, 0, 0, 0]);
    w
}

#[test]
fn usage_with_nothing_counted_says_so_and_json_is_empty() {
    let w = World::new();
    let out = w.ok(&["usage"]);
    assert!(out.contains("no usage in this window"), "{out}");
    assert!(out.contains("not your bill"), "{out}");
    let j = w.json(&["usage", "--json"]);
    assert_eq!(j["rows"].as_array().unwrap().len(), 0);
    assert_eq!(j["totals"]["total"], 0);
    assert_eq!(j["days"], 7);
}

#[test]
fn usage_by_day_lists_every_day_of_the_window_and_json_gets_the_series() {
    let w = usage_world();
    let out = w.ok(&["usage", "--by-day", "--days", "3"]);
    assert!(out.contains("day") && out.contains("total"), "{out}");
    let day_rows = out
        .lines()
        .filter(|l| l.starts_with("20") && !l.contains(" to "))
        .count();
    assert_eq!(day_rows, 3, "{out}");
    let j = w.json(&["usage", "--json", "--by-day", "--days", "3"]);
    assert_eq!(j["series"]["days"].as_array().unwrap().len(), 3);
    assert_eq!(w.json(&["usage", "--json"]).get("series"), None);
}

#[test]
fn usage_by_day_follows_by_for_project_and_model_and_refuses_the_rest() {
    let w = usage_world();
    let j = w.json(&[
        "usage", "--json", "--by-day", "--by", "model", "--days", "3",
    ]);
    assert_eq!(j["series"]["by"], "model");
    assert!(w
        .err(&["usage", "--by-day", "--by", "agent"])
        .contains("--by-day splits the days by project or model"));
}

#[test]
fn usage_groups_by_project_agent_model_and_session() {
    let w = usage_world();
    let by = |what: &str| w.ok(&["usage", "--by", what]);
    let project = by("project");
    assert!(
        project.contains("est. cost") && project.contains("total"),
        "{project}"
    );
    // the folders are long temporary paths, so the names are read from the JSON
    let names = |by: &str| -> Vec<String> {
        w.json(&["usage", "--json", "--by", by])["rows"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| r["name"].as_str().unwrap().to_string())
            .collect()
    };
    // by folder: one row per folder, as it was
    let folders = names("folder");
    assert!(
        folders.iter().any(|n| n.ends_with("web-shop"))
            && folders.iter().any(|n| n.ends_with("billing")),
        "{folders:?}"
    );
    // by project: folders under the temp dir are not projects, so they fold into one row
    assert_eq!(names("project"), vec!["other (2)".to_string()]);
    let agent = by("agent");
    assert!(
        agent.contains("claude") && agent.contains("codex"),
        "{agent}"
    );
    let model = by("model");
    for m in ["claude-opus-5-5", "claude-sonnet-5-5", "gpt-6-luna"] {
        assert!(model.contains(m), "{model}");
    }
    let session = by("session");
    assert!(session.contains("c1e0000"), "{session}");
    assert!(
        session.contains("Add dark mode") && session.contains("Port the engine"),
        "{session}"
    );
}

#[test]
fn usage_windows_count_only_their_days_and_the_40_day_old_use_stays_out_of_a_week() {
    let w = usage_world();
    let tokens = |args: &[&str]| w.json(args)["totals"]["input"].as_i64().unwrap();
    assert_eq!(tokens(&["usage", "--json", "--days", "1"]), 1_000_000);
    assert_eq!(tokens(&["usage", "--json"]), 6_000_000);
    assert_eq!(tokens(&["usage", "--json", "--week"]), 6_000_000);
    assert_eq!(tokens(&["usage", "--json", "--month"]), 6_000_000);
    assert_eq!(tokens(&["usage", "--json", "--days", "60"]), 15_000_000);
    let j = w.json(&["usage", "--json", "--by", "model"]);
    assert_eq!(j["by"], "model");
    assert_eq!(j["rows"].as_array().unwrap().len(), 3);
    assert_eq!(j["top_sessions"].as_array().unwrap().len(), 2);
}

#[test]
fn usage_prints_the_plan_limits_it_has_seen() {
    let w = usage_world();
    limits::record(
        &w.db().conn,
        "claude",
        &PlanLimits {
            seen_at: now_ms() - 5 * MIN,
            plan: Some("Max".into()),
            windows: vec![LimitWindow {
                name: "five_hour".into(),
                used_percent: 62.0,
                window_minutes: Some(300),
                resets_at: Some(now_ms() + 2 * 3_600_000),
            }],
        },
    )
    .unwrap();
    let out = w.ok(&["usage"]);
    assert!(out.contains("62% of the 5-hour limit"), "{out}");
    let j = w.json(&["usage", "--json"]);
    assert_eq!(j["limits"][0]["agent"], "claude");
}

#[test]
fn usage_refuses_a_bad_group_a_bad_day_count_and_clashing_flags() {
    let w = World::new();
    assert!(w
        .err(&["usage", "--by", "colour"])
        .contains("project, folder, agent, model or session"));
    assert!(w.err(&["usage", "--days", "0"]).contains("from 1"));
    assert!(w
        .err(&["usage", "--week", "--month"])
        .contains("cannot be used"));
    assert!(w
        .err(&["usage", "--days", "3", "--month"])
        .contains("cannot be used"));
}
