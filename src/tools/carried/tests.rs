use super::*;
use crate::config::Config;
use crate::gates::{self, Purpose};
use crate::util::DAY_MS;
use rusqlite::params;
use std::fs;
use std::path::Path;

/// 2026-11-20 12:00 UTC.
const NOW: i64 = 1_795_176_000_000;

fn offset(_: i64) -> i64 {
    0
}

/// Config for `claude` (and `codex`) reading the folders `dirs` instead of the user's own.
fn cfg(dirs: &[(&str, &Path)]) -> Config {
    let ids: Vec<String> = dirs.iter().map(|(id, _)| format!("\"{id}\"")).collect();
    let mut c = Config::parse(&format!(
        "[agents]\nenabled = [{}]\n[exclude]\ntemp = false\n",
        ids.join(",")
    ))
    .unwrap();
    for (id, dir) in dirs {
        c.override_agent_dir(id, dir.to_path_buf());
    }
    c
}

fn session(db: &Db, id: &str, agent: &str, cwd: &str, days_ago: i64) {
    db.conn
        .execute(
            "INSERT INTO session(id, agent, cwd, first_prompt, prompt_count, last_activity_at)
             VALUES(?1,?2,?3,'build it',5,?4)",
            params![id, agent, cwd, NOW - days_ago * DAY_MS],
        )
        .unwrap();
}

fn seen(db: &Db, sid: &str, kind: &str, name: &str, chars: i64) {
    db.conn
        .execute(
            "INSERT INTO context_seen(session_id, kind, name, items, chars) VALUES(?1,?2,?3,1,?4)",
            params![sid, kind, name, chars],
        )
        .unwrap();
}

fn call(db: &Db, sid: &str, tool: &str, sub: i64) {
    let agent: String = db
        .conn
        .query_row("SELECT agent FROM session WHERE id=?1", [sid], |r| r.get(0))
        .unwrap();
    db.conn
        .execute(
            "INSERT INTO tool_day(session_id, day, agent, tool, sub, calls) VALUES(?1,'2026-11-19',?2,?3,?4,2)",
            params![sid, agent, tool, sub],
        )
        .unwrap();
}

fn rows(db: &Db, cfg: &Config, days: i64) -> Vec<Row> {
    let left_out = gates::left_out(db, cfg, Purpose::Counts).unwrap();
    let from = day_of(NOW - (days - 1) * DAY_MS, &offset);
    let to = day_of(NOW, &offset);
    let agents = crate::agents::enabled(cfg);
    build(db, &agents, days, (&from, &to), NOW, &offset, &left_out).unwrap()
}

fn row<'a>(rows: &'a [Row], agent: &str, kind: &str, name: &str) -> &'a Row {
    rows.iter()
        .find(|r| r.agent == agent && r.kind == kind && r.name == name)
        .unwrap_or_else(|| panic!("no {agent} {kind} {name} in {rows:#?}"))
}

fn empty_home() -> tempfile::TempDir {
    tempfile::tempdir().unwrap()
}

/// Four Claude sessions that listed HiBob (a connector) and G2: HiBob was used in two of them, once
/// by a call of the session and once only by a sub-agent's, and G2 in none.
fn servers() -> (Db, tempfile::TempDir) {
    let db = Db::open_memory().unwrap();
    for (i, id) in ["a", "b", "c", "d"].iter().enumerate() {
        session(&db, id, "claude", "/work/x", i as i64);
        // its tool names and its instructions are two records of one server
        seen(&db, id, "server", "claude_ai_HiBob", 6_000);
        seen(&db, id, "server_notes", "claude_ai_HiBob", 1_000);
        seen(&db, id, "server", "claude_ai_G2", 2_000);
    }
    call(&db, "a", "mcp__claude_ai_HiBob__commons_searchEmployees", 0);
    call(&db, "b", "mcp__claude_ai_HiBob__goals_getMyGoals", 1);
    call(&db, "a", "Bash", 0);
    (db, empty_home())
}

#[test]
fn a_server_is_loaded_in_the_sessions_that_listed_it_and_used_in_those_that_called_it() {
    let (db, home) = servers();
    let r = rows(&db, &cfg(&[("claude", home.path())]), 30);
    let hibob = row(&r, "claude", "mcp", "HiBob");
    assert_eq!(hibob.from, "connector");
    assert_eq!((hibob.used, hibob.sessions), (Some(2), 4));
    // the names and the instructions add up: 7,000 characters, a quarter of them
    assert_eq!(hibob.tokens, Some(1_750));
    // the cells say it all: where it was loaded is the 4 of "used in 2 of 4"
    assert_eq!(
        (
            hibob.size_text().as_str(),
            hibob.used_text.as_str(),
            hibob.note.as_str()
        ),
        ("about 1.8k tokens", "used in 2 of 4", "")
    );
}

#[test]
fn a_call_made_inside_a_sub_agent_is_a_use_of_the_session_that_started_it() {
    let (db, home) = servers();
    // b has only a sub-agent's call (sub = 1)
    let r = rows(&db, &cfg(&[("claude", home.path())]), 30);
    assert_eq!(row(&r, "claude", "mcp", "HiBob").used, Some(2));
}

#[test]
fn a_server_never_called_says_so_and_comes_first() {
    let (db, home) = servers();
    let r = rows(&db, &cfg(&[("claude", home.path())]), 30);
    let g2 = row(&r, "claude", "mcp", "G2");
    assert_eq!((g2.used, g2.tokens), (Some(0), Some(500)));
    assert_eq!(
        (g2.used_text.as_str(), g2.note.as_str()),
        ("used in 0 of 4", "")
    );
    // carried but unused first, whatever the others weigh
    assert_eq!(r[0].name, "G2");
}

#[test]
fn a_session_that_listed_nothing_is_not_counted_and_not_called_unused() {
    let (db, home) = servers();
    // an older session: no listing, but it called the server
    session(&db, "old", "claude", "/work/x", 2);
    call(&db, "old", "mcp__claude_ai_HiBob__goals_getMyGoals", 0);
    let r = rows(&db, &cfg(&[("claude", home.path())]), 30);
    let hibob = row(&r, "claude", "mcp", "HiBob");
    assert_eq!((hibob.sessions, hibob.used), (4, Some(2)));
}

#[test]
fn a_plugin_and_a_server_of_your_own_say_where_to_turn_them_off() {
    let db = Db::open_memory().unwrap();
    session(&db, "a", "claude", "/work/x", 0);
    seen(&db, "a", "server", "plugin_slack_slack", 100);
    seen(&db, "a", "server", "tradewind", 100);
    call(&db, "a", "Bash", 0);
    let home = empty_home();
    let r = rows(&db, &cfg(&[("claude", home.path())]), 30);
    assert_eq!(row(&r, "claude", "mcp", "slack").from, "plugin");
    assert_eq!(row(&r, "claude", "mcp", "tradewind").from, "config");
}

#[test]
fn a_skill_is_used_when_a_session_ran_it_by_a_call_or_a_slash_command_and_unused_when_not() {
    let db = Db::open_memory().unwrap();
    let home = empty_home();
    fs::create_dir_all(home.path().join("skills/eye")).unwrap();
    fs::write(
        home.path().join("skills/eye/SKILL.md"),
        "---\nname: eye\ndescription: Find sessions\n---\n",
    )
    .unwrap();
    for id in ["a", "b", "c"] {
        session(&db, id, "claude", "/work/x", 1);
        seen(&db, id, "skill", "eye", 100);
        seen(&db, id, "skill", "demo:beta", 80);
        seen(&db, id, "skill", "git-commit", 60);
    }
    seen(&db, "a", "skill_used", "eye", 0);
    seen(&db, "b", "skill_used", "eye", 0);
    seen(&db, "c", "skill_used", "effort", 0);
    let r = rows(&db, &cfg(&[("claude", home.path())]), 30);
    let eye = row(&r, "claude", "skill", "eye");
    assert_eq!(
        (eye.used, eye.sessions, eye.from.as_str()),
        (Some(2), 3, "global")
    );
    assert_eq!(
        (eye.used_text.as_str(), eye.note.as_str()),
        ("used in 2 of 3", "")
    );
    let beta = row(&r, "claude", "skill", "demo:beta");
    assert_eq!((beta.used, beta.from.as_str()), (Some(0), "plugin"));
    assert_eq!(
        (beta.used_text.as_str(), beta.note.as_str()),
        ("used in 0 of 3", "")
    );
    // not a global skill, not a plugin's: a project's or one that ships with the agent
    assert_eq!(row(&r, "claude", "skill", "git-commit").from, "other");
    // a slash command that is no skill is no row
    assert!(r.iter().all(|x| x.name != "effort"));
    // eye is the size of what is on disk now: its listing line
    assert_eq!(
        eye.tokens,
        Some(("- eye: Find sessions\n".len() as i64 + 2) / 4)
    );
}

#[test]
fn a_skill_that_ran_in_a_session_that_did_not_list_it_is_not_counted_for_it() {
    let db = Db::open_memory().unwrap();
    session(&db, "a", "claude", "/work/x", 1);
    session(&db, "b", "claude", "/work/x", 1);
    seen(&db, "a", "skill", "eye", 100);
    seen(&db, "b", "skill", "other", 100);
    seen(&db, "b", "skill_used", "eye", 0);
    let home = empty_home();
    let r = rows(&db, &cfg(&[("claude", home.path())]), 30);
    assert_eq!(row(&r, "claude", "skill", "eye").used, Some(0));
}

#[test]
fn instructions_are_loaded_by_every_session_and_a_projects_file_is_the_projects() {
    let db = Db::open_memory().unwrap();
    let home = empty_home();
    fs::write(home.path().join("CLAUDE.md"), "@RTK.md\n").unwrap();
    fs::write(home.path().join("RTK.md"), "x".repeat(400)).unwrap();
    for id in ["a", "b"] {
        session(&db, id, "claude", "/work/x", 0);
        seen(&db, id, "instructions", "CLAUDE.md", 8);
        seen(&db, id, "instructions", "RTK.md", 400);
        seen(&db, id, "instructions", "CLAUDE.md (project)", 2_000);
    }
    let r = rows(&db, &cfg(&[("claude", home.path())]), 30);
    let rtk = row(&r, "claude", "instructions", "RTK.md");
    assert_eq!((rtk.tokens, rtk.used, rtk.sessions), (Some(100), None, 2));
    assert_eq!(
        (rtk.used_text.as_str(), rtk.note.as_str()),
        ("always loaded", "Loaded in 2 sessions.")
    );
    let global = r
        .iter()
        .find(|x| x.name == "CLAUDE.md" && x.from == "global")
        .unwrap();
    // the size on disk now, not the size the sessions saw
    assert_eq!((global.tokens, global.sessions), (Some(2), 2));
    let project = r
        .iter()
        .find(|x| x.name == "CLAUDE.md" && x.from == "project")
        .unwrap();
    assert_eq!((project.tokens, project.sessions), (Some(500), 2));
}

#[test]
fn something_configured_but_in_no_listing_of_an_agent_that_lists_says_so() {
    let db = Db::open_memory().unwrap();
    let home = empty_home();
    fs::create_dir_all(home.path().join("skills/new")).unwrap();
    fs::write(
        home.path().join("skills/new/SKILL.md"),
        "---\nname: new\ndescription: Just added\n---\n",
    )
    .unwrap();
    session(&db, "a", "claude", "/work/x", 0);
    seen(&db, "a", "skill", "eye", 100);
    let r = rows(&db, &cfg(&[("claude", home.path())]), 7);
    let new = row(&r, "claude", "skill", "new");
    assert_eq!((new.used, new.sessions), (None, 0));
    assert_eq!(new.used_text, "not loaded");
    assert_eq!(
        new.note,
        "Configured, but no session in the last 7 days listed it."
    );
}

/// An agent whose sessions list nothing: what its files configure, its sessions as the count, and
/// use only where its tool calls are in the window.
#[test]
fn a_configured_server_is_unused_used_or_not_reported_by_whether_the_agents_calls_are_seen() {
    let db = Db::open_memory().unwrap();
    let claude = empty_home();
    let codex = empty_home();
    fs::write(
        codex.path().join("config.toml"),
        "[mcp_servers.docs]\ncommand = \"npx\"\n[mcp_servers.search]\nurl = \"https://example.test\"\n",
    )
    .unwrap();
    session(&db, "x", "codex", "/work/x", 1);
    session(&db, "y", "codex", "/work/x", 2);
    let c = cfg(&[("claude", claude.path()), ("codex", codex.path())]);

    // no tool call of Codex is in the window: use is not reported, not zero
    let r = rows(&db, &c, 30);
    let docs = row(&r, "codex", "mcp", "docs");
    assert_eq!((docs.used, docs.tokens, docs.sessions), (None, None, 2));
    assert_eq!(docs.used_text, "not reported");
    assert_eq!(
        docs.note,
        "Configured. No tool call of Codex was counted in the last 30 days."
    );
    assert_eq!(docs.from, "config");

    // its calls are there, and one of them is the docs server's
    call(&db, "x", "mcp__docs__lookup", 0);
    let r = rows(&db, &c, 30);
    let docs = row(&r, "codex", "mcp", "docs");
    assert_eq!(docs.used, Some(1));
    assert_eq!(
        (docs.used_text.as_str(), docs.note.as_str()),
        ("used in 1 of 2", "Configured.")
    );
    let search = row(&r, "codex", "mcp", "search");
    assert_eq!(search.used, Some(0));
    assert_eq!(
        (search.used_text.as_str(), search.note.as_str()),
        ("used in 0 of 2", "Configured.")
    );
    // the unused one is first
    assert_eq!(r[0].name, "search");
}

#[test]
fn an_agents_skills_and_instructions_are_configured_and_their_use_is_not_reported() {
    let db = Db::open_memory().unwrap();
    let codex = empty_home();
    fs::write(codex.path().join("AGENTS.md"), "a".repeat(40)).unwrap();
    fs::create_dir_all(codex.path().join("skills/eye")).unwrap();
    fs::write(
        codex.path().join("skills/eye/SKILL.md"),
        "---\nname: eye\ndescription: Find sessions\n---\n",
    )
    .unwrap();
    session(&db, "x", "codex", "/work/x", 1);
    call(&db, "x", "shell", 0);
    let r = rows(&db, &cfg(&[("codex", codex.path())]), 30);
    let agents = row(&r, "codex", "instructions", "AGENTS.md");
    assert_eq!((agents.tokens, agents.used), (Some(10), None));
    assert_eq!(
        (agents.used_text.as_str(), agents.note.as_str()),
        ("always loaded", "Configured.")
    );
    let eye = row(&r, "codex", "skill", "eye");
    assert_eq!(eye.used, None);
    assert_eq!(eye.used_text, "not reported");
    assert_eq!(
        eye.note,
        "Configured. Codex does not report which skills ran."
    );
}

#[test]
fn sessions_your_lists_leave_out_are_in_no_row() {
    let (db, home) = servers();
    // a: hidden, b: in a folder `[exclude]` leaves out, c: older than the window
    db.conn
        .execute("UPDATE session SET hidden=1 WHERE id='a'", [])
        .unwrap();
    db.conn
        .execute("UPDATE session SET cwd='/secret' WHERE id='b'", [])
        .unwrap();
    db.conn
        .execute(
            "UPDATE session SET last_activity_at=?1 WHERE id='c'",
            [NOW - 40 * DAY_MS],
        )
        .unwrap();
    // the session that is left made a call of its own, so the agent's calls are in the window
    call(&db, "d", "Bash", 0);
    let mut c = cfg(&[("claude", home.path())]);
    c.exclude.paths = vec!["/secret".into()];
    let r = rows(&db, &c, 7);
    let hibob = row(&r, "claude", "mcp", "HiBob");
    // only d is left, and d did not call it
    assert_eq!((hibob.sessions, hibob.used), (1, Some(0)));
}

#[test]
fn a_window_without_sessions_has_no_rows_for_what_sessions_listed() {
    let (db, home) = servers();
    db.conn
        .execute(
            "UPDATE session SET last_activity_at=?1",
            [NOW - 90 * DAY_MS],
        )
        .unwrap();
    assert!(rows(&db, &cfg(&[("claude", home.path())]), 30).is_empty());
}

#[test]
fn the_json_has_the_documented_fields_and_a_size_eye_cannot_see_is_null_and_not_known() {
    let db = Db::open_memory().unwrap();
    let codex = empty_home();
    fs::write(
        codex.path().join("config.toml"),
        "[mcp_servers.docs]\ncommand = \"x\"\n",
    )
    .unwrap();
    session(&db, "x", "codex", "/work/x", 0);
    let r = rows(&db, &cfg(&[("codex", codex.path())]), 30);
    let v = r[0].json();
    let keys: Vec<&str> = v.as_object().unwrap().keys().map(String::as_str).collect();
    for k in [
        "agent",
        "kind",
        "name",
        "from",
        "tokens",
        "tokens_known",
        "size_text",
        "used",
        "used_text",
        "sessions",
        "note",
    ] {
        assert!(keys.contains(&k), "{k}");
    }
    assert_eq!(v["tokens"], Value::Null);
    assert_eq!(v["tokens_known"], false);
    assert_eq!(v["size_text"], "unknown");
    assert_eq!(v["used"], Value::Null);
    assert_eq!(v["used_text"], "not reported");
}

#[test]
fn the_rows_are_sorted_unused_first_then_by_what_they_took_over_the_window() {
    let mut r: Vec<Row> = [
        ("small-used", Some(1), Some(10), 4),
        ("big-used", Some(3), Some(900), 4),
        ("small-unused", Some(0), Some(20), 4),
        ("big-unused", Some(0), Some(500), 4),
        // small, but in many sessions: it took the most
        ("everywhere-unused", Some(0), Some(100), 80),
        ("once-unused", Some(0), Some(900), 1),
        ("unknown-unused", Some(0), None, 4),
        ("not-reported", None, Some(5_000), 4),
    ]
    .into_iter()
    .map(|(name, used, tokens, sessions)| Row {
        agent: "claude".into(),
        kind: "mcp",
        name: name.into(),
        from: "config".into(),
        tokens,
        used,
        used_text: String::new(),
        sessions,
        note: String::new(),
    })
    .collect();
    sort(&mut r);
    assert_eq!(
        r.iter().map(|x| x.name.as_str()).collect::<Vec<_>>(),
        [
            "everywhere-unused",
            "big-unused",
            "once-unused",
            "small-unused",
            "unknown-unused",
            "not-reported",
            "big-used",
            "small-used"
        ]
    );
}

// ---- the memory rows

/// A Claude folder whose settings name a memory folder with `n` made-up notes.
fn claude_with_memory(n: usize) -> (tempfile::TempDir, std::path::PathBuf) {
    let t = tempfile::tempdir().unwrap();
    let mem = t.path().join("memory");
    fs::create_dir_all(&mem).unwrap();
    let notes: Vec<(String, &str)> = (0..n).map(|i| (format!("n{i:02}.md"), "project")).collect();
    let refs: Vec<(&str, &str)> = notes.iter().map(|(f, k)| (f.as_str(), *k)).collect();
    crate::memory::testing::write_store(&mem, &[("Notes", &refs)]);
    fs::write(
        t.path().join("settings.json"),
        serde_json::json!({"autoMemoryDirectory": mem}).to_string(),
    )
    .unwrap();
    (t, mem)
}

fn session_in(db: &Db, id: &str, project_dir: &str, days_ago: i64) {
    session(db, id, "claude", "/work/app", days_ago);
    db.conn
        .execute(
            "UPDATE session SET project_dir=?2 WHERE id=?1",
            params![id, project_dir],
        )
        .unwrap();
}

#[test]
fn a_memory_store_is_a_row_with_its_note_and_the_sessions_that_loaded_it() {
    let db = Db::open_memory().unwrap();
    let (claude, _) = claude_with_memory(12);
    for (id, ago) in [("a", 1), ("b", 3), ("old", 40)] {
        session_in(&db, id, "-work-app", ago);
    }
    let rows = rows(&db, &cfg(&[("claude", claude.path())]), 30);
    let r = row(&rows, "claude", "memory", "memory index");
    assert_eq!((r.from.as_str(), r.sessions, r.used), ("global", 2, None));
    assert!(r.tokens.is_some_and(|t| t > 0));
    // 14 lines of 200 and a few hundred bytes of 25,000
    assert!(
        r.note.starts_with("7% of its limit") || r.note.starts_with("6% of its limit"),
        "{}",
        r.note
    );
    // use was not read, and the row does not say "never opened" for what nobody looked at
    assert!(!r.note.contains("never opened"), "{}", r.note);
}

#[test]
fn a_memory_no_session_of_the_window_loaded_has_no_row() {
    let db = Db::open_memory().unwrap();
    let (claude, _) = claude_with_memory(3);
    session_in(&db, "old", "-work-app", 90);
    let rows = rows(&db, &cfg(&[("claude", claude.path())]), 30);
    assert!(rows.iter().all(|r| r.kind != "memory"));
}

#[test]
fn a_project_store_counts_the_sessions_of_its_own_project_only() {
    let db = Db::open_memory().unwrap();
    let claude = tempfile::tempdir().unwrap();
    fs::write(claude.path().join("settings.json"), "{}").unwrap();
    for folder in ["-srv-app", "-srv-lib"] {
        let m = claude.path().join("projects").join(folder).join("memory");
        fs::create_dir_all(&m).unwrap();
        fs::write(m.join("MEMORY.md"), "- [A](a.md)\n").unwrap();
        fs::write(m.join("a.md"), "x").unwrap();
    }
    session_in(&db, "a", "-srv-app", 1);
    session_in(&db, "b", "-srv-app", 2);
    session_in(&db, "c", "-srv-other", 2);
    let rows = rows(&db, &cfg(&[("claude", claude.path())]), 30);
    let memory: Vec<(&str, i64, &str)> = rows
        .iter()
        .filter(|r| r.kind == "memory")
        .map(|r| (r.name.as_str(), r.sessions, r.from.as_str()))
        .collect();
    assert_eq!(memory, [("memory of srv-app", 2, "project")]);
}

#[test]
fn an_unused_server_comes_before_the_memory_rows() {
    let (db, _home) = servers();
    let (claude, _) = claude_with_memory(3);
    session_in(&db, "mem", "-work-app", 1);
    let rows = rows(&db, &cfg(&[("claude", claude.path())]), 30);
    let order: Vec<&str> = rows.iter().map(|r| r.kind).collect();
    let first_memory = order.iter().position(|k| *k == "memory").unwrap();
    let unused = rows.iter().position(|r| r.used == Some(0)).unwrap();
    assert!(unused < first_memory, "{order:?}");
}

// ---- who can see use

/// agy's folder and the `~/.gemini` beside it, with one MCP server set up.
fn agy_home() -> (tempfile::TempDir, std::path::PathBuf) {
    let gemini = tempfile::tempdir().unwrap();
    fs::create_dir_all(gemini.path().join("config")).unwrap();
    fs::write(
        gemini.path().join("config/mcp_config.json"),
        r#"{"mcpServers":{"docs":{"command":"x"}}}"#,
    )
    .unwrap();
    let dir = gemini.path().join("antigravity-cli");
    fs::create_dir_all(&dir).unwrap();
    (gemini, dir)
}

#[test]
fn an_agent_whose_reader_never_names_mcp_calls_says_not_reported_and_never_never_used() {
    // `R3-2` of the v0.6 review: agy has tool calls in the window, none of them can name a server
    let (_keep, dir) = agy_home();
    let db = Db::open_memory().unwrap();
    session(&db, "x", "agy", "/work/x", 1);
    call(&db, "x", "run_command", 0);
    let r = rows(&db, &cfg(&[("agy", &dir)]), 30);
    let docs = row(&r, "agy", "mcp", "docs");
    assert_eq!((docs.used, docs.used_text.as_str()), (None, "not reported"));
    assert_eq!(
        docs.note,
        format!(
            "Configured. {} does not name MCP calls, so use cannot be seen.",
            crate::agents::agy::SHORT
        )
    );
}

#[test]
fn help_says_which_agents_list_what_a_session_loaded() {
    let claude = empty_home();
    let codex = empty_home();
    let both = crate::agents::enabled(&cfg(&[("claude", claude.path()), ("codex", codex.path())]));
    assert!(
        help(&both).ends_with(
            "Loaded and used are seen for Claude Code; the other agents say configured."
        ),
        "{}",
        help(&both)
    );
    // no agent lists what it loaded: nothing to say about it
    let only_codex = crate::agents::enabled(&cfg(&[("codex", codex.path())]));
    assert_eq!(help(&only_codex), HELP);
}

#[test]
fn the_memory_rows_are_worked_out_as_of_the_windows_now_not_the_clock_on_the_wall() {
    // `R2 #10`: seven readings of a growing index, from 3 to 9 days before NOW, are inside the
    // fortnight the pace is read from at NOW and outside it by the time of the real clock
    let db = Db::open_memory().unwrap();
    let (claude, _) = claude_with_memory(12);
    session_in(&db, "a", "-work-app", 1);
    for i in 0..7i64 {
        let day = day_of(NOW - (9 - i) * DAY_MS, &offset);
        db.conn
            .execute(
                "INSERT INTO memory_day(day, agent, store, lines, bytes, files) VALUES(?1,'claude','memory index',?2,?3,12)",
                params![day, 10 + i, 1_000 + 100 * i],
            )
            .unwrap();
    }
    let rows = rows(&db, &cfg(&[("claude", claude.path())]), 30);
    let r = row(&rows, "claude", "memory", "memory index");
    assert!(r.note.contains("left"), "{}", r.note);
}

// ---- the scans are bounded

/// The first moment of the window's first local day: the UTC time of its local midnight.
fn first_local_day_start(zone: &dyn Fn(i64) -> i64) -> i64 {
    let day = day_of(NOW - 6 * DAY_MS, zone);
    let utc = crate::util::iso_to_ms(&format!("{day}T00:00:00.000Z")).unwrap();
    utc - zone(utc)
}

#[test]
fn only_sessions_near_the_window_are_read_and_the_first_local_day_is_kept_in_every_time_zone() {
    // 14 hours east: the window's first local day starts 14 hours before its UTC midnight
    let east = |_: i64| 14 * 3_600_000;
    let db = Db::open_memory().unwrap();
    // local 2026-11-15 00:10 is the first minutes of a 7-day window that ends on 2026-11-21
    session(&db, "first", "claude", "/work/x", 0);
    db.conn
        .execute(
            "UPDATE session SET last_activity_at=?1 WHERE id='first'",
            [first_local_day_start(&east) + 10 * 60_000],
        )
        .unwrap();
    session(&db, "old", "claude", "/work/x", 90);
    for sid in ["first", "old"] {
        seen(&db, sid, "server", "claude_ai_Slack", 400);
        call(&db, sid, "Bash", 0);
    }
    let home = empty_home();
    let c = cfg(&[("claude", home.path())]);
    let agents = crate::agents::enabled(&c);
    let (from, to) = (day_of(NOW - 6 * DAY_MS, &east), day_of(NOW, &east));
    let left_out = gates::left_out(&db, &c, Purpose::Counts).unwrap();
    let r = build(&db, &agents, 7, (&from, &to), NOW, &east, &left_out).unwrap();
    let slack = row(&r, "claude", "mcp", "Slack");
    // the old session is outside the window and is not counted, the first one is
    assert_eq!(slack.sessions, 1, "{from} to {to}");
}
