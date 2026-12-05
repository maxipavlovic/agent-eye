use super::*;
use crate::config::Config;

/// 2026-11-20 12:00 UTC, in the middle of the days the rows use.
const NOW: i64 = 1_795_176_000_000;

fn cfg() -> Config {
    Config::parse("[agents]\nenabled = [\"claude\"]\n[exclude]\ntemp = false\n").unwrap()
}

fn session(db: &Db, id: &str, agent: &str, cwd: &str) {
    db.conn
        .execute(
            "INSERT INTO session(id, agent, cwd, first_prompt, prompt_count) VALUES(?1,?2,?3,'build the thing',5)",
            params![id, agent, cwd],
        )
        .unwrap();
}

/// A day of one tool of a session: `[calls, errors, blocked, declined, interrupted, unknown]`.
fn day(db: &Db, sid: &str, day: &str, tool: &str, sub: i64, n: [i64; 6]) {
    let agent: String = db
        .conn
        .query_row("SELECT agent FROM session WHERE id=?1", [sid], |r| r.get(0))
        .unwrap_or_else(|_| "claude".into());
    db.conn
        .execute(
            "INSERT INTO tool_day(session_id, day, agent, tool, sub, calls, errors, blocked, declined, interrupted, unknown, out_bytes)
             VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?6*100)",
            params![sid, day, agent, tool, sub, n[0], n[1], n[2], n[3], n[4], n[5]],
        )
        .unwrap();
}

/// A day of one program of a session: the lines that used it, and those where it started a command.
fn program(db: &Db, sid: &str, day: &str, program: &str, lines: i64, starts: i64) {
    db.conn
        .execute(
            "INSERT INTO program_day(session_id, day, program, lines, starts) VALUES(?1,?2,?3,?4,?5)",
            params![sid, day, program, lines, starts],
        )
        .unwrap();
}

fn build(db: &Db, cfg: &Config, days: i64) -> Report {
    super::build(db, cfg, days, NOW, &|_| 0).unwrap()
}

/// Two sessions, a main thread and a sub-agent, an MCP tool, and a name that never ran.
fn world() -> Db {
    let db = Db::open_memory().unwrap();
    session(&db, "a", "claude", "/work/a");
    session(&db, "b", "claude", "/work/b");
    day(&db, "a", "2026-11-20", "Bash", 0, [10, 1, 1, 0, 0, 0]);
    day(&db, "a", "2026-11-20", "Bash", 1, [30, 2, 0, 1, 0, 0]);
    day(&db, "b", "2026-11-19", "Bash", 1, [60, 3, 0, 0, 1, 0]);
    day(&db, "b", "2026-11-19", "Read", 0, [5, 0, 0, 0, 0, 0]);
    day(
        &db,
        "b",
        "2026-11-19",
        "mcp__claude_ai_Slack__slack_search_public",
        0,
        [2, 0, 0, 0, 0, 0],
    );
    day(&db, "b", "2026-11-19", "bash", 0, [3, 3, 0, 0, 0, 3]);
    db
}

#[test]
fn the_report_adds_calls_per_tool_and_agent_and_counts_the_calls_inside_sub_agents() {
    let r = build(&world(), &cfg(), 7);
    assert_eq!(
        (r.from.as_str(), r.to.as_str()),
        ("2026-11-14", "2026-11-20")
    );
    assert_eq!(r.agents.len(), 1);
    let a = &r.agents[0];
    assert_eq!(
        (
            a.counts.calls,
            a.counts.errors,
            a.counts.blocked,
            a.counts.declined
        ),
        (110, 9, 1, 1)
    );
    assert_eq!(
        (a.counts.interrupted, a.counts.unknown, a.sub_calls),
        (1, 3, 90)
    );
    assert!((a.sub_share() - 90.0 / 110.0).abs() < 1e-9);
    // most calls first, ties by name
    let order: Vec<(&str, i64, i64)> = r
        .tools
        .iter()
        .map(|t| (t.tool.as_str(), t.counts.calls, t.sub_calls))
        .collect();
    assert_eq!(
        order,
        vec![
            ("Bash", 100, 90),
            ("Read", 5, 0),
            ("bash", 3, 0),
            ("mcp__claude_ai_Slack__slack_search_public", 2, 0),
        ]
    );
    assert_eq!(r.tools[0].counts.out_bytes, 10_000);
}

#[test]
fn the_window_counts_only_its_days() {
    let db = world();
    assert_eq!(build(&db, &cfg(), 1).agents[0].counts.calls, 40);
    assert_eq!(build(&db, &cfg(), 2).agents[0].counts.calls, 110);
    day(&db, "a", "2026-10-01", "Bash", 0, [1000, 0, 0, 0, 0, 0]);
    assert_eq!(build(&db, &cfg(), 30).agents[0].counts.calls, 110);
    assert_eq!(build(&db, &cfg(), 90).agents[0].counts.calls, 1110);
    assert!(build(&Db::open_memory().unwrap(), &cfg(), 7)
        .tools
        .is_empty());
}

#[test]
fn a_tool_is_builtin_mcp_or_a_name_that_never_ran() {
    let r = build(&world(), &cfg(), 7);
    let kind = |t: &str| {
        r.tools
            .iter()
            .find(|x| x.tool == t)
            .map(|x| (x.kind, x.server.clone()))
    };
    assert_eq!(kind("Bash"), Some(("builtin", None)));
    assert_eq!(kind("bash"), Some(("unknown", None)));
    assert_eq!(
        kind("mcp__claude_ai_Slack__slack_search_public"),
        Some(("mcp", Some("Slack".to_string())))
    );
}

#[test]
fn the_name_of_an_mcp_server_is_the_one_people_know() {
    for (tool, want) in [
        ("mcp__claude_ai_Slack__slack_send_message", Some("Slack")),
        ("mcp__claude_ai_Claude_Docs__batch", Some("Claude Docs")),
        ("mcp__plugin_slack_slack__slack_read", Some("slack")),
        (
            "mcp__plugin_cloudblue-company_devops-brain__ask",
            Some("devops-brain"),
        ),
        ("mcp__Zapier-MCP__authenticate", Some("Zapier-MCP")),
        ("mcp__docs__search", Some("docs")),
        ("Bash", None),
        ("mcp_nothing", None),
    ] {
        assert_eq!(mcp_server(tool).as_deref(), want, "{tool}");
    }
}

#[test]
fn sessions_the_lists_leave_out_are_in_no_number() {
    let db = world();
    let all = build(&db, &cfg(), 7).agents[0].counts.calls;
    let calls_after = |db: &Db, cfg: &Config| build(db, cfg, 7).agents[0].counts.calls;
    // hidden by hand
    db.conn
        .execute("UPDATE session SET hidden=1 WHERE id='a'", [])
        .unwrap();
    assert_eq!(calls_after(&db, &cfg()), all - 40);
    db.conn
        .execute("UPDATE session SET hidden=NULL WHERE id='a'", [])
        .unwrap();
    // a quiet origin counts only while `[board] quiet` lists it
    db.conn
        .execute("UPDATE session SET origin='headless' WHERE id='a'", [])
        .unwrap();
    assert_eq!(calls_after(&db, &cfg()), all);
    let quiet = Config::parse(
        "[agents]\nenabled = [\"claude\"]\n[exclude]\ntemp = false\n[board]\nquiet = [\"headless\"]\n",
    )
    .unwrap();
    assert_eq!(calls_after(&db, &quiet), all - 40);
    // a folder excluded since
    let mut excluded = cfg();
    excluded.exclude.paths = vec!["/work/b".into()];
    assert_eq!(calls_after(&db, &excluded), 40);
    // a session of an agent that is switched off
    session(&db, "c", "codex", "/work/c");
    day(
        &db,
        "c",
        "2026-11-20",
        "exec_command",
        0,
        [7, 0, 0, 0, 0, 0],
    );
    let r = build(&db, &cfg(), 7);
    assert_eq!(r.agents.len(), 1);
    assert_eq!(r.agents[0].agent, "claude");
    // a session an older eye forgot leaves its rows behind, and they are in no number
    db.conn
        .execute("DELETE FROM session WHERE id='b'", [])
        .unwrap();
    assert_eq!(calls_after(&db, &cfg()), 40);
}

/// `(program, starts, lines)` of the ranked programs.
fn ranked(r: &Report) -> Vec<(&str, i64, i64)> {
    r.programs
        .iter()
        .map(|p| (p.program.as_str(), p.starts, p.lines))
        .collect()
}

/// `(program, piped)` of the filters.
fn filtered(r: &Report) -> Vec<(&str, i64)> {
    r.filters
        .iter()
        .map(|f| (f.program.as_str(), f.piped))
        .collect()
}

#[test]
fn programs_add_up_across_sessions_and_rank_by_what_starts_a_command() {
    let db = world();
    program(&db, "a", "2026-11-20", "git", 5, 5);
    program(&db, "b", "2026-11-19", "git", 4, 3);
    program(&db, "b", "2026-11-19", "ls", 9, 9);
    program(&db, "b", "2026-11-19", "(script)", 9, 9);
    // more lines than git, but fewer starts
    program(&db, "b", "2026-11-19", "make", 12, 6);
    program(&db, "b", "2026-01-01", "old", 99, 99);
    let r = build(&db, &cfg(), 7);
    assert_eq!(
        ranked(&r),
        vec![
            ("(script)", 9, 9),
            ("ls", 9, 9),
            ("git", 8, 9),
            ("make", 6, 12)
        ]
    );
    assert!(r.filters.is_empty());
    // hidden sessions' programs are left out too
    db.conn
        .execute("UPDATE session SET hidden=1 WHERE id='b'", [])
        .unwrap();
    assert_eq!(ranked(&build(&db, &cfg(), 7)), vec![("git", 5, 5)]);
}

#[test]
fn a_program_used_mostly_after_a_pipe_is_a_filter_and_not_in_the_ranking() {
    let db = world();
    program(&db, "a", "2026-11-20", "git", 10, 10);
    program(&db, "a", "2026-11-20", "head", 10, 1);
    program(&db, "b", "2026-11-19", "head", 14, 2);
    program(&db, "b", "2026-11-19", "grep", 30, 12);
    program(&db, "b", "2026-11-19", "tail", 4, 0);
    // exactly half of its lines are after a pipe: the lines are not mostly there
    program(&db, "b", "2026-11-19", "sort", 6, 3);
    let r = build(&db, &cfg(), 7);
    assert_eq!(ranked(&r), vec![("git", 10, 10), ("sort", 3, 6)]);
    // the lines that used it only after a pipe, the most first
    assert_eq!(filtered(&r), vec![("head", 21), ("grep", 18), ("tail", 4)]);
}

#[test]
fn the_filters_are_judged_over_the_window_not_by_the_day() {
    let db = world();
    // piped on one day, started on the other: three of five lines are after a pipe over both
    program(&db, "a", "2026-11-19", "tr", 3, 0);
    program(&db, "a", "2026-11-20", "tr", 2, 2);
    let r = build(&db, &cfg(), 7);
    assert_eq!(filtered(&r), vec![("tr", 3)]);
    // the window of one day sees only the second
    let r = build(&db, &cfg(), 1);
    assert_eq!(ranked(&r), vec![("tr", 2, 2)]);
    assert!(r.filters.is_empty());
}

#[test]
fn the_sentence_names_the_top_filters_with_their_counts() {
    let db = world();
    assert_eq!(build(&db, &cfg(), 7).filters_text(), "");
    for (name, piped) in [
        ("head", 24_000),
        ("grep", 9_800),
        ("tail", 5_200),
        ("cut", 800),
        ("wc", 790),
    ] {
        program(&db, "a", "2026-11-20", name, piped, 0);
    }
    assert_eq!(
        build(&db, &cfg(), 7).filters_text(),
        "Used as filters after a pipe: head (24,000), grep (9,800), tail (5,200), cut (800)."
    );
    // a single filter reads the same way
    let db = world();
    program(&db, "a", "2026-11-20", "head", 1, 0);
    assert_eq!(
        build(&db, &cfg(), 7).filters_text(),
        "Used as filters after a pipe: head (1)."
    );
}

#[test]
fn the_programs_and_filters_listed_are_capped() {
    let db = world();
    for i in 0..MAX_PROGRAMS + 20 {
        program(&db, "a", "2026-11-20", &format!("p{i:03}"), 1, 1);
    }
    for i in 0..MAX_FILTERS + 5 {
        program(&db, "a", "2026-11-20", &format!("f{i:03}"), 1, 0);
    }
    let r = build(&db, &cfg(), 7);
    assert_eq!(r.programs.len(), MAX_PROGRAMS);
    assert_eq!(r.filters.len(), MAX_FILTERS);
}

#[test]
fn a_line_of_a_session_is_ranked_and_filtered_as_the_splitter_read_it() {
    use crate::tools::programs::programs;
    use crate::tools::store::replace;
    use crate::tools::{ToolCall, ToolOutcome};
    let db = world();
    let ran = programs("cd x && git log | head && cargo test");
    let call = ToolCall {
        ts: NOW - 3_600_000,
        tool: "Bash".into(),
        outcome: ToolOutcome::Ok,
        programs: ran.all,
        starts: ran.starts,
        out_bytes: 0,
        provisional: false,
    };
    replace(&db.conn, "claude", "a", &[call], &[]).unwrap();
    let r = build(&db, &cfg(), 7);
    assert_eq!(ranked(&r), vec![("cargo", 1, 1), ("git", 1, 1)]);
    assert_eq!(filtered(&r), vec![("head", 1)]);
}

#[test]
fn the_patterns_of_a_case_arm_are_neither_ranked_nor_listed_as_filters() {
    // `NONE)` and `a|b)` were a program and a filter, each used once
    use crate::tools::programs::programs;
    use crate::tools::store::replace;
    use crate::tools::{ToolCall, ToolOutcome};
    let db = world();
    let ran = programs("case \"$1\" in\n  NONE) cat x | head ;;\n  a|b) ls ;;\nesac");
    let call = ToolCall {
        ts: NOW - 3_600_000,
        tool: "Bash".into(),
        outcome: ToolOutcome::Ok,
        programs: ran.all,
        starts: ran.starts,
        out_bytes: 0,
        provisional: false,
    };
    replace(&db.conn, "claude", "a", &[call], &[]).unwrap();
    let r = build(&db, &cfg(), 7);
    assert_eq!(ranked(&r), vec![("cat", 1, 1), ("ls", 1, 1)]);
    assert_eq!(filtered(&r), vec![("head", 1)]);
}

#[test]
fn the_sentence_says_what_matters_and_leaves_out_what_is_zero() {
    let row = |c: Counts, sub: i64| AgentRow {
        agent: "claude".into(),
        counts: c,
        sub_calls: sub,
        outcomes: ToolOutcome::ALL.to_vec(),
        caveat: None,
    };
    let c = |calls, errors, blocked, declined, interrupted, unknown| Counts {
        calls,
        errors,
        blocked,
        declined,
        interrupted,
        unknown,
        out_bytes: 0,
    };
    assert_eq!(
        row(c(70_456, 1_900, 51, 0, 0, 0), 52_137).text(),
        "70,456 calls, 74% inside sub-agents. 2.7% failed, 51 blocked."
    );
    assert_eq!(
        row(c(100, 0, 0, 3, 2, 1), 0).text(),
        "100 calls. 3 declined, 2 stopped by you, 1 to tools that do not exist."
    );
    assert_eq!(row(c(1, 0, 0, 0, 0, 0), 0).text(), "1 call.");
    assert_eq!(row(c(0, 0, 0, 0, 0, 0), 0).text(), "0 calls.");
    // one failure in a hundred thousand is still shown as a failure
    assert_eq!(
        row(c(100_000, 1, 0, 0, 0, 0), 0).text(),
        "100,000 calls. 0.1% failed."
    );
}

#[test]
fn numbers_and_sizes_read_as_people_write_them() {
    assert_eq!(commas(0), "0");
    assert_eq!(commas(999), "999");
    assert_eq!(commas(1_000), "1,000");
    assert_eq!(commas(70_456), "70,456");
    assert_eq!(commas(1_234_567_890), "1,234,567,890");
    assert_eq!(bytes_text(950), "950 B");
    assert_eq!(bytes_text(2_048), "2 KB");
    assert_eq!(bytes_text(5_452_595), "5.2 MB");
    assert_eq!(bytes_text(3 * 1024 * 1024 * 1024), "3.0 GB");
}

#[test]
fn the_json_has_the_documented_fields() {
    let j = build(&world(), &cfg(), 7).json();
    for k in [
        "days",
        "from",
        "to",
        "agents",
        "tools",
        "servers",
        "totals",
        "programs",
        "filters",
        "carried",
        "carried_text",
        "backfill_left",
    ] {
        assert!(j.get(k).is_some(), "{k}");
    }
    let a = &j["agents"][0];
    for k in [
        "agent",
        "calls",
        "errors",
        "blocked",
        "declined",
        "interrupted",
        "unknown",
        "out_bytes",
        "sub_calls",
        "sub_share",
        "text",
    ] {
        assert!(a.get(k).is_some(), "agents.{k}");
    }
    let t = &j["tools"][0];
    for k in [
        "agent",
        "tool",
        "kind",
        "server",
        "calls",
        "errors",
        "blocked",
        "declined",
        "interrupted",
        "unknown",
        "out_bytes",
        "sub_calls",
    ] {
        assert!(t.get(k).is_some(), "tools.{k}");
    }
    assert_eq!(j["agents"][0]["sub_share"], 0.818);
    assert_eq!(j["tools"][0]["server"], Value::Null);
}

#[test]
fn the_json_carries_starts_lines_and_the_filters_block() {
    let db = world();
    program(&db, "a", "2026-11-20", "git", 5, 4);
    program(&db, "a", "2026-11-20", "head", 7, 1);
    let j = build(&db, &cfg(), 7).json();
    assert_eq!(
        j["programs"],
        serde_json::json!([{"program": "git", "starts": 4, "lines": 5}])
    );
    assert_eq!(
        j["filters"],
        serde_json::json!({
            "programs": [{"program": "head", "piped": 6}],
            "text": "Used as filters after a pipe: head (6)."
        })
    );
    // no filter: the block is there, empty, with no sentence
    let j = build(&world(), &cfg(), 7).json();
    assert_eq!(
        j["filters"],
        serde_json::json!({"programs": [], "text": ""})
    );
}

#[test]
fn each_agent_carries_the_outcomes_its_records_show_and_the_sentence_names_the_rest() {
    let cfg = Config::parse(
        "[agents]\nenabled = [\"claude\", \"codex\", \"agy\", \"opencode\"]\n[exclude]\ntemp = false\n",
    )
    .unwrap();
    let db = Db::open_memory().unwrap();
    for (id, agent) in [
        ("a", "claude"),
        ("b", "codex"),
        ("c", "agy"),
        ("d", "opencode"),
    ] {
        session(&db, id, agent, "/work/x");
        day(&db, id, "2026-11-20", "Bash", 0, [4, 1, 0, 0, 0, 0]);
    }
    let r = build(&db, &cfg, 7);
    let outcomes = |agent: &str| -> Vec<&'static str> {
        let a = r.agents.iter().find(|a| a.agent == agent).unwrap();
        a.outcomes.iter().map(|o| o.as_str()).collect()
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
    assert_eq!(outcomes("agy"), ["ok", "error", "blocked", "declined"]);
    // OpenCode 2.x writes neither refusal in a form eye can tell from an error (`R3-1`)
    assert_eq!(outcomes("opencode"), ["ok", "error"]);

    // the JSON field of each agent is the same list, and the sentence says what is not reported
    let j = r.json();
    let of = |agent: &str| {
        j["agents"]
            .as_array()
            .unwrap()
            .iter()
            .find(|a| a["agent"] == agent)
            .unwrap()
            .clone()
    };
    assert_eq!(
        of("agy")["outcomes"],
        serde_json::json!(["ok", "error", "blocked", "declined"])
    );
    // agy adds what its failed count cannot say, from the adapter
    assert_eq!(
        of("agy")["text"],
        "4 calls. 25.0% failed. Not reported by the agent: stopped by you, tools that do not exist. Failed is a lower bound: agy records no exit code, so a command that fails reads as ok."
    );
    assert_eq!(
        of("opencode")["text"],
        "4 calls. 25.0% failed. Not reported by the agent: blocked, declined, stopped by you, tools that do not exist."
    );
    assert_eq!(
        of("codex")["text"],
        "4 calls. 25.0% failed. Not reported by the agent: blocked."
    );
    // an agent that reports everything says nothing of it
    assert_eq!(of("claude")["text"], "4 calls. 25.0% failed.");
}

#[test]
fn an_agent_that_is_not_set_up_any_more_is_taken_to_show_every_outcome() {
    let db = Db::open_memory().unwrap();
    session(&db, "a", "claude", "/work/a");
    day(&db, "a", "2026-11-20", "Bash", 0, [1, 0, 0, 0, 0, 0]);
    db.conn
        .execute("UPDATE tool_day SET agent='gone'", [])
        .unwrap();
    let r = build(&db, &cfg(), 7);
    assert_eq!(r.agents[0].outcomes, ToolOutcome::ALL.to_vec());
}

/// Two MCP servers, one of them in two sessions and in a sub-agent, a built-in tool and a name that
/// only ever failed to run (it looks like a server's tool and is not one).
fn with_servers() -> Db {
    let db = Db::open_memory().unwrap();
    session(&db, "a", "claude", "/work/a");
    session(&db, "b", "claude", "/work/b");
    for (sid, tool, sub, n) in [
        (
            "a",
            "mcp__claude_ai_Slack__slack_search_public",
            0,
            [4, 1, 0, 0, 0, 0],
        ),
        (
            "a",
            "mcp__claude_ai_Slack__slack_send_message",
            0,
            [2, 0, 1, 0, 0, 0],
        ),
        (
            "b",
            "mcp__claude_ai_Slack__slack_search_public",
            1,
            [3, 0, 0, 1, 0, 0],
        ),
        ("b", "mcp__docs__lookup", 0, [5, 0, 0, 0, 0, 0]),
        ("b", "Bash", 0, [20, 0, 0, 0, 0, 0]),
        (
            "b",
            "mcp__claude_ai_Gmail-get_thread",
            0,
            [1, 0, 0, 0, 0, 1],
        ),
    ] {
        day(&db, sid, "2026-11-20", tool, sub, n);
    }
    db
}

#[test]
fn an_mcp_server_has_a_row_with_the_counts_of_its_tools_added_up_by_the_server() {
    // `R2 #1`: the board and the CLI show these rows and add nothing up themselves
    let r = build(&with_servers(), &cfg(), 7);
    let servers: Vec<(&str, i64, i64, [i64; 6], i64)> = r
        .servers
        .iter()
        .map(|s| {
            let c = &s.counts;
            (
                s.server.as_str(),
                s.tools,
                c.calls,
                [
                    c.errors,
                    c.blocked,
                    c.declined,
                    c.interrupted,
                    c.unknown,
                    c.out_bytes / 100,
                ],
                s.sub_calls,
            )
        })
        .collect();
    assert_eq!(
        servers,
        vec![
            ("Slack", 2, 9, [1, 1, 1, 0, 0, 9], 3),
            ("docs", 1, 5, [0, 0, 0, 0, 0, 5], 0),
        ]
    );
    assert_eq!(r.servers[0].mark(), "MCP, 2 tools");
    assert_eq!(r.servers[1].mark(), "MCP, 1 tool");
    // a name that never ran is no server's tool, whatever it looks like
    assert!(r.servers.iter().all(|s| s.server != "Gmail-get_thread"));
    let j = r.json();
    assert_eq!(j["servers"][0]["server"], "Slack");
    assert_eq!(j["servers"][0]["calls"], 9);
    assert_eq!(j["servers"][0]["mark"], "MCP, 2 tools");
    assert_eq!(j["servers"][0]["agent"], "claude");
}

#[test]
fn the_totals_are_every_agents_calls_added_up_by_the_server() {
    let r = build(&with_servers(), &cfg(), 7);
    assert_eq!(r.totals.counts.calls, 35);
    assert_eq!(r.totals.counts.errors, 1);
    assert_eq!(r.totals.counts.blocked, 1);
    assert_eq!(r.totals.counts.unknown, 1);
    assert_eq!(r.totals.sub_calls, 3);
    assert_eq!(
        r.totals.counts.calls,
        r.tools.iter().map(|t| t.counts.calls).sum::<i64>()
    );
    let j = r.json();
    assert_eq!(
        (
            j["totals"]["calls"].as_i64(),
            j["totals"]["sub_calls"].as_i64()
        ),
        (Some(35), Some(3))
    );
}
