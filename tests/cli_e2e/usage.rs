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

/// One day of one tool of a session, as the eye under test (TZ=UTC) would have counted it.
fn tool_day(w: &World, sid: &str, days_ago: i64, tool: &str, sub: i64, n: [i64; 6]) {
    let day = day_of(now_ms() - days_ago * DAY_MS, &|_| 0);
    let db = w.db();
    db.conn
        .execute(
            "INSERT INTO tool_day(session_id, day, agent, tool, sub, calls, errors, blocked, declined, interrupted, unknown, out_bytes)
             VALUES(?1,?2,'claude',?3,?4,?5,?6,?7,?8,?9,?10,?5*2048)",
            params![sid, day, tool, sub, n[0], n[1], n[2], n[3], n[4], n[5]],
        )
        .unwrap();
    db.conn
        .execute(
            "INSERT OR IGNORE INTO tool_state(session_id) VALUES(?1)",
            [sid],
        )
        .unwrap();
}

/// Two sessions of the same project: one's own calls and its sub-agent's, a second one's.
fn tool_world() -> World {
    let w = World::new();
    let mut cfg = std::fs::read_to_string(w.paths().config_path()).unwrap();
    cfg += "\n[exclude]\ntemp = false\n";
    std::fs::write(w.paths().config_path(), cfg).unwrap();
    let a = w.session(1, "Add dark mode", &w.dir("web-shop"), None, 10);
    let b = w.session(2, "Port the engine", &w.dir("billing"), None, 20);
    tool_day(&w, &a, 0, "Bash", 0, [10, 1, 1, 0, 0, 0]);
    tool_day(&w, &a, 0, "Bash", 1, [30, 2, 0, 1, 0, 0]);
    tool_day(
        &w,
        &a,
        1,
        "mcp__claude_ai_Slack__slack_search_public",
        1,
        [4, 0, 0, 0, 0, 0],
    );
    tool_day(&w, &b, 2, "bash", 0, [3, 0, 0, 0, 0, 3]);
    tool_day(&w, &b, 40, "Read", 0, [900, 0, 0, 0, 0, 0]);
    w
}

#[test]
fn usage_by_tool_prints_calls_and_how_they_ended_with_the_sub_agent_share_in_the_header() {
    let w = tool_world();
    let out = w.ok(&["usage", "--by", "tool", "--days", "7"]);
    // a name the agent made up is said not to be a real tool
    assert!(
        out.contains("not a real tool: bash (the agent asked for a name that does not exist)"),
        "{out}"
    );
    // 47 calls, 34 of them inside sub-agents
    assert!(
        out.contains("Claude: 47 calls, 72% inside sub-agents. 6.4% failed, 1 blocked, 1 declined, 3 to tools that do not exist."),
        "{out}"
    );
    let row = |name: &str| -> Vec<String> {
        out.lines()
            .find(|l| l.starts_with(name))
            .unwrap_or_else(|| panic!("no row for {name}: {out}"))
            .split_whitespace()
            .map(String::from)
            .collect()
    };
    // calls, failed, blocked, declined, stopped, unknown, results
    assert_eq!(&row("Bash")[1..7], ["40", "3", "1", "1", "0", "0"]);
    assert_eq!(&row("bash")[1..7], ["3", "0", "0", "0", "0", "3"]);
    assert!(row("total").contains(&"47".to_string()));
    // the call from 40 days ago is outside the week
    assert!(!out.lines().any(|l| l.starts_with("Read")), "{out}");
    let month = w.json(&["usage", "--by", "tool", "--json", "--days", "60"]);
    assert_eq!(month["agents"][0]["calls"], 947);
}

#[test]
fn usage_by_tool_json_is_the_report_and_names_each_tool_once() {
    let w = tool_world();
    let j = w.json(&["usage", "--by", "tool", "--json", "--days", "7"]);
    assert_eq!(j["days"], 7);
    assert_eq!(j["agents"][0]["calls"], 47);
    assert_eq!(j["agents"][0]["sub_calls"], 34);
    let tools = j["tools"].as_array().unwrap();
    let names: Vec<&str> = tools.iter().map(|t| t["tool"].as_str().unwrap()).collect();
    assert_eq!(
        names,
        ["Bash", "mcp__claude_ai_Slack__slack_search_public", "bash"]
    );
    assert_eq!(tools[1]["kind"], "mcp");
    assert_eq!(tools[1]["server"], "Slack");
    assert_eq!(tools[2]["kind"], "unknown");
    assert_eq!(tools[0]["out_bytes"], 40 * 2048);
}

#[test]
fn usage_by_tool_says_not_reported_for_an_outcome_the_agent_cannot_see_and_never_zero() {
    let w = tool_world();
    let mut cfg = std::fs::read_to_string(w.paths().config_path()).unwrap();
    cfg += "\n[agents]\nenabled = [\"claude\", \"codex\"]\n";
    std::fs::write(w.paths().config_path(), cfg).unwrap();
    // the second session is Codex's: its records show no `blocked`, as `docs/agents.md` says
    w.db()
        .conn
        .execute(
            "UPDATE session SET agent='codex' WHERE title='Port the engine'",
            [],
        )
        .unwrap();
    w.db()
        .conn
        .execute(
            "UPDATE tool_day SET agent='codex' WHERE session_id IN (SELECT id FROM session WHERE agent='codex')",
            [],
        )
        .unwrap();
    let out = w.ok(&["usage", "--by", "tool", "--days", "7"]);
    let cells = |name: &str| -> Vec<String> {
        out.lines()
            .find(|l| l.contains(name) && l.contains("KB"))
            .unwrap_or_else(|| panic!("no row for {name}: {out}"))
            .split_whitespace()
            .map(String::from)
            .collect()
    };
    // calls, failed, blocked, declined, stopped, unknown (a row of two agents has the agent in front)
    let codex = cells("codex bash");
    assert_eq!(&codex[2..8], ["3", "0", "-", "0", "0", "3"], "{out}");
    let claude = cells("claude Bash");
    assert_eq!(&claude[2..8], ["40", "3", "1", "1", "0", "0"], "{out}");
    // a total that some agent can show is a number
    assert_eq!(cells("total")[2], "3", "{out}");
    assert!(
        out.contains(
            "Codex: 3 calls. 3 to tools that do not exist. Not reported by the agent: blocked."
        ),
        "{out}"
    );
    assert!(
        out.contains("-: the agent's records do not show that outcome"),
        "{out}"
    );

    // the JSON says which outcomes each agent reports
    let j = w.json(&["usage", "--by", "tool", "--json", "--days", "7"]);
    let outcomes = |agent: &str| -> Vec<String> {
        j["agents"]
            .as_array()
            .unwrap()
            .iter()
            .find(|a| a["agent"] == agent)
            .unwrap_or_else(|| panic!("no agent {agent}: {j}"))["outcomes"]
            .as_array()
            .unwrap()
            .iter()
            .map(|o| o.as_str().unwrap().to_string())
            .collect()
    };
    assert_eq!(
        outcomes("claude"),
        [
            "ok",
            "error",
            "blocked",
            "declined",
            "interrupted",
            "unknown"
        ]
    );
    assert_eq!(
        outcomes("codex"),
        ["ok", "error", "declined", "interrupted", "unknown"]
    );
}

#[test]
fn usage_by_tool_leaves_out_hidden_sessions_and_says_so_when_there_is_nothing() {
    let w = tool_world();
    w.db()
        .conn
        .execute("UPDATE session SET hidden=1", [])
        .unwrap();
    let out = w.ok(&["usage", "--by", "tool"]);
    assert!(out.contains("no tool calls in this window"), "{out}");
    let j = w.json(&["usage", "--by", "tool", "--json"]);
    assert_eq!(j["tools"].as_array().unwrap().len(), 0);
    // the days are not split by tool
    assert!(w
        .err(&["usage", "--by", "tool", "--by-day"])
        .contains("--by-day splits the days by project or model, not by 'tool'"));
    assert!(w
        .err(&["usage", "--by", "nonsense"])
        .contains("project, folder, agent, model or session, or tool for tool calls"));
}

/// One day of one program of a session: the lines that used it, and those where it started a
/// command.
fn program_day(w: &World, sid: &str, days_ago: i64, program: &str, lines: i64, starts: i64) {
    let day = day_of(now_ms() - days_ago * DAY_MS, &|_| 0);
    w.db()
        .conn
        .execute(
            "INSERT INTO program_day(session_id, day, program, lines, starts) VALUES(?1,?2,?3,?4,?5)",
            params![sid, day, program, lines, starts],
        )
        .unwrap();
}

/// `tool_world` with the shell programs of its two sessions.
fn program_world() -> World {
    let w = tool_world();
    let (a, b) = (&sid(1), &sid(2));
    program_day(&w, a, 0, "git", 10, 10);
    program_day(&w, a, 0, "head", 20, 2);
    program_day(&w, a, 0, "grep", 12, 3);
    program_day(&w, b, 2, "git", 3, 3);
    program_day(&w, b, 2, "cargo", 5, 5);
    program_day(&w, b, 2, "tail", 9, 0);
    program_day(&w, b, 40, "old", 900, 900);
    w
}

#[test]
fn usage_by_program_ranks_by_starts_and_names_the_filters_in_one_line() {
    let w = program_world();
    let out = w.ok(&["usage", "--by", "program", "--days", "7"]);
    assert!(out.contains("by program"), "{out}");
    let row = |name: &str| -> Vec<String> {
        out.lines()
            .find(|l| l.starts_with(name))
            .unwrap_or_else(|| panic!("no row for {name}: {out}"))
            .split_whitespace()
            .map(String::from)
            .collect()
    };
    // starts, then lines
    assert_eq!(&row("git")[1..], ["13", "13"]);
    assert_eq!(&row("cargo")[1..], ["5", "5"]);
    let order: Vec<&str> = out
        .lines()
        .filter(|l| l.starts_with("git") || l.starts_with("cargo"))
        .collect();
    assert!(order[0].starts_with("git"), "{out}");
    // the filters are not ranked, a program outside the window is not listed
    for left_out in ["head", "grep", "tail", "old"] {
        assert!(!out.lines().any(|l| l.starts_with(left_out)), "{out}");
    }
    // the one line, after the list: the lines that used each only after a pipe
    let lines: Vec<&str> = out.lines().collect();
    let at = lines
        .iter()
        .position(|l| *l == "Used as filters after a pipe: head (18), grep (9), tail (9).")
        .unwrap_or_else(|| panic!("no filter line: {out}"));
    assert!(lines[at - 1].starts_with("cargo"), "{out}");
    assert!(out.contains("starts: lines where the program began a command"));
}

#[test]
fn usage_by_program_json_has_starts_lines_and_the_filters() {
    let w = program_world();
    let j = w.json(&["usage", "--by", "program", "--json", "--days", "7"]);
    assert_eq!(
        j["programs"],
        serde_json::json!([
            {"program": "git", "starts": 13, "lines": 13},
            {"program": "cargo", "starts": 5, "lines": 5},
        ])
    );
    assert_eq!(
        j["filters"]["programs"],
        serde_json::json!([
            {"program": "head", "piped": 18},
            {"program": "grep", "piped": 9},
            {"program": "tail", "piped": 9},
        ])
    );
    assert_eq!(
        j["filters"]["text"],
        "Used as filters after a pipe: head (18), grep (9), tail (9)."
    );
    // the month holds what the week does, and the program of 40 days ago is outside it too
    let month = w.json(&["usage", "--by", "program", "--json", "--days", "30"]);
    assert_eq!(month["programs"], j["programs"]);
    let all = w.json(&["usage", "--by", "program", "--json", "--days", "60"]);
    assert_eq!(all["programs"][0]["program"], "old");
}

#[test]
fn usage_by_program_leaves_out_hidden_sessions_and_says_so_when_there_is_nothing() {
    let w = program_world();
    w.db()
        .conn
        .execute("UPDATE session SET hidden=1", [])
        .unwrap();
    let out = w.ok(&["usage", "--by", "program"]);
    assert!(out.contains("no shell commands in this window"), "{out}");
    assert!(!out.contains("Used as filters"), "{out}");
    let j = w.json(&["usage", "--by", "program", "--json"]);
    assert_eq!(j["programs"].as_array().unwrap().len(), 0);
    assert_eq!(j["filters"]["text"], "");
    assert!(w
        .err(&["usage", "--by", "program", "--by-day"])
        .contains("--by-day splits the days by project or model, not by 'program'"));
}

#[test]
fn usage_by_carried_says_so_when_nothing_is_reported_and_follows_the_other_by_values_flags() {
    let w = tool_world();
    let out = w.ok(&["usage", "--by", "carried", "--days", "30"]);
    assert!(out.contains("(30 days), carried"), "{out}");
    assert!(
        out.contains("nothing carried is reported for this window"),
        "{out}"
    );
    // the report is the same one `--by tool --json` prints, and `--days` is checked
    let j = w.json(&["usage", "--by", "carried", "--json", "--days", "7"]);
    assert_eq!(j["days"], 7);
    assert_eq!(j["agents"][0]["calls"], 47);
    assert_eq!(j["carried"], serde_json::json!([]));
    assert!(w
        .err(&["usage", "--by", "carried", "--days", "0"])
        .contains("from 1"));
    assert!(w
        .err(&["usage", "--by", "carried", "--by-day"])
        .contains("--by-day splits the days by project or model, not by 'carried'"));
    assert!(w
        .err(&["usage", "--by", "nonsense"])
        .contains("or carried for what each agent loads"));
}

#[test]
fn usage_by_carried_prints_each_row_and_its_note_as_the_report_has_them_and_where_to_switch_things_off(
) {
    let w = tool_world();
    // both sessions listed the Slack server and the first one the instructions file; the Slack
    // tool was called in the first (`tool_world`)
    for (n, kind, name, items, chars) in [
        (1u8, "server", "claude_ai_Slack", 3, 4_400),
        (2, "server", "claude_ai_Slack", 3, 4_400),
        (1, "instructions", "CLAUDE.md", 1, 7_600),
    ] {
        w.db()
            .conn
            .execute(
                "INSERT INTO context_seen(session_id, kind, name, items, chars) VALUES(?1,?2,?3,?4,?5)",
                params![sid(n), kind, name, items, chars],
            )
            .unwrap();
    }
    let out = w.ok(&["usage", "--by", "carried", "--days", "7"]);
    let row = |name: &str| -> String {
        out.lines()
            .find(|l| l.split_whitespace().nth(2) == Some(name))
            .unwrap_or_else(|| panic!("no row for {name}: {out}"))
            .to_string()
    };
    // the server's cells, word for word: the size and the use, and no note, as they say it all
    let slack = row("Slack");
    assert!(
        slack.ends_with("about 1.1k tokens  used in 1 of 2"),
        "{out}"
    );
    // instructions are loaded in every session; nothing counts their use
    let file = row("CLAUDE.md");
    assert!(
        file.contains("always loaded") && file.ends_with("  Loaded in 1 session."),
        "{out}"
    );
    // the sentence under the table is the server's too
    assert!(out.contains("/doctor"), "{out}");
    assert!(
        out.contains("Loaded and used are seen for Claude Code; the other agents say configured."),
        "{out}"
    );
    // the same rows, in the same order, as `--json`
    let j = w.json(&["usage", "--by", "carried", "--json", "--days", "7"]);
    let names: Vec<&str> = j["carried"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["name"].as_str().unwrap())
        .collect();
    let printed: Vec<&str> = out
        .lines()
        .skip(2)
        .take(names.len())
        .map(|l| l.split_whitespace().nth(2).unwrap())
        .collect();
    assert_eq!(printed, names, "{out}");
}
