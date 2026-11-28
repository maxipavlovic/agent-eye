//! The command line of a run for each agent, and a run that really starts.

use super::*;

#[test]
fn the_claude_command_denies_every_way_out_and_names_its_session() {
    let cfg = Config::default();
    let s = launch::build(
        &cfg,
        &run_of("claude", "idea"),
        "claude",
        Path::new("/w"),
        Some("uuid-1"),
        None,
    );
    assert_eq!(s.args[0], "-p");
    assert!(s.args[1].ends_with("\n\nmake it better"), "{}", s.args[1]);
    assert_eq!(after(&s.args, "--session-id"), "uuid-1");
    assert_eq!(s.session_id.as_deref(), Some("uuid-1"));
    assert_eq!(after(&s.args, "--permission-mode"), "auto");
    assert!(!s.args.contains(&"--allowedTools".to_string()));
    let deny = after(&s.args, "--disallowedTools");
    for w in [
        "git push",
        "git remote",
        "Bash(gh*)",
        "Bash(ssh*)",
        "npm publish",
    ] {
        assert!(deny.contains(w), "{w} in {deny}");
    }
    assert!(!s
        .args
        .iter()
        .any(|a| a.contains("force") || a == "--dangerously-skip-permissions"));
    assert!(!s.args.contains(&"--resume".to_string()));
}

#[test]
fn accept_edits_mode_adds_an_allow_list_and_a_model_when_set() {
    let cfg =
        Config::parse("[night]\nclaude_permission = \"acceptEdits\"\nclaude_model = \"haiku\"\n")
            .unwrap();
    let s = launch::build(
        &cfg,
        &run_of("claude", "idea"),
        "claude",
        Path::new("/w"),
        Some("u"),
        None,
    );
    assert_eq!(after(&s.args, "--permission-mode"), "acceptEdits");
    assert!(after(&s.args, "--allowedTools").contains("Bash(cargo test*)"));
    assert!(after(&s.args, "--disallowedTools").contains("git push"));
    assert_eq!(after(&s.args, "--model"), "haiku");
}

#[test]
fn a_prompt_that_starts_with_a_dash_is_not_read_as_a_flag() {
    let mut r = run_of("claude", "idea");
    r.prompt = "--dangerously-skip-permissions".into();
    for agent in ["claude", "agy", "codex", "opencode"] {
        r.agent = agent.into();
        let s = launch::build(
            &Config::default(),
            &r,
            agent,
            Path::new("/w"),
            Some("u"),
            None,
        );
        // `-p <prompt>` for Claude and agy, the last argument for the others
        let sent = if s.args[0] == "-p" {
            &s.args[1]
        } else {
            s.args.last().unwrap()
        };
        assert!(sent.starts_with("Night run:"), "{agent}: {sent}");
        assert!(sent.ends_with("--dangerously-skip-permissions"), "{agent}");
    }
}

#[test]
fn continue_tonight_forks_the_session_for_claude_and_codex() {
    let cfg = Config::default();
    let s = launch::build(
        &cfg,
        &run_of("claude", "session"),
        "claude",
        Path::new("/w"),
        Some("new-1"),
        None,
    );
    let i = s.args.iter().position(|a| a == "--resume").unwrap();
    assert_eq!(s.args[i + 1], "sess-1");
    assert_eq!(s.args[i + 2], "--fork-session");
    assert_eq!(after(&s.args, "--session-id"), "new-1");
    let c = launch::build(
        &cfg,
        &run_of("codex", "session"),
        "codex",
        Path::new("/w"),
        None,
        None,
    );
    assert_eq!(c.args[..2], ["exec".to_string(), "fork".to_string()]);
    assert!(c.args.contains(&"sess-1".to_string()));
    assert!(c.args.iter().any(|a| a.contains("workspace-write")));
    let told = c.args.last().unwrap();
    assert!(
        told.ends_with("make it better") && told.contains("change nothing in"),
        "{told}"
    );
}

#[test]
fn the_codex_command_is_sandboxed_to_the_worktree_without_network() {
    let cfg = Config::parse("[night]\ncodex_model = \"gpt-mini\"\n").unwrap();
    let c = launch::build(
        &cfg,
        &run_of("codex", "idea"),
        "codex",
        Path::new("/w/x"),
        None,
        None,
    );
    assert_eq!(c.args[0], "exec");
    assert_eq!(after(&c.args, "--sandbox"), "workspace-write");
    assert_eq!(after(&c.args, "--cd"), "/w/x");
    assert_eq!(after(&c.args, "-m"), "gpt-mini");
    assert!(!c
        .args
        .iter()
        .any(|a| a.contains("danger") || a.contains("bypass")));
    assert!(c.session_id.is_none());
}

#[test]
fn the_opencode_command_carries_its_permission_rules_in_the_environment() {
    let cfg = Config::parse("[night]\nopencode_model = \"opencode/x-free\"\n").unwrap();
    let c = launch::build(
        &cfg,
        &run_of("opencode", "idea"),
        "/bin/opencode",
        Path::new("/w/x"),
        None,
        None,
    );
    assert_eq!(c.program, "env");
    assert!(c.args[0].starts_with("OPENCODE_CONFIG_CONTENT="));
    assert_eq!(
        &c.args[1..7],
        [
            "/bin/opencode",
            "run",
            "--standalone",
            "--auto",
            "--agent",
            launch::OPENCODE_AGENT
        ]
    );
    assert_eq!(after(&c.args, "-m"), "opencode/x-free");
    assert_eq!(c.cwd, Path::new("/w/x"));
    let rules: serde_json::Value =
        serde_json::from_str(c.args[0].trim_start_matches("OPENCODE_CONFIG_CONTENT=")).unwrap();
    let bash = &rules["permission"]["bash"];
    assert_eq!(bash["*"], "allow");
    for d in [
        "git push*",
        "gh*",
        "ssh*",
        "npm publish*",
        "docker push*",
        "cargo publish*",
    ] {
        assert_eq!(bash[d], "deny", "{d}");
    }
    assert_eq!(rules["permission"]["external_directory"], "deny");
    assert_eq!(rules["permission"]["task"], "deny");
    assert_eq!(rules["autoupdate"], false);
    // the run's own agent has the same rules, so the user's agent permissions cannot beat them
    let agent = &rules["agent"][launch::OPENCODE_AGENT];
    assert_eq!(agent["permission"], rules["permission"]);
    assert_eq!(agent["mode"], "primary");
    // the allow-all rule comes first: the last matching rule wins in OpenCode
    assert_eq!(bash.as_object().unwrap().keys().next().unwrap(), "*");
    assert!(c.args.last().unwrap().ends_with("\n\nmake it better"));
}

#[test]
fn the_mcp_servers_of_an_opencode_runs_folder_are_switched_off_by_its_guard() {
    let guard = launch::opencode_permissions(&["jira".into()]);
    let c = launch::build(
        &Config::default(),
        &run_of("opencode", "idea"),
        "/bin/opencode",
        Path::new("/w/x"),
        None,
        Some(&guard),
    );
    assert_eq!(c.args[0], format!("OPENCODE_CONFIG_CONTENT={guard}"));
    let rules: serde_json::Value = serde_json::from_str(&guard).unwrap();
    assert_eq!(rules["mcp"]["jira"]["enabled"], false);
    assert_eq!(rules["permission"]["bash"]["git push*"], "deny");
}

#[test]
fn an_opencode_run_is_refused_in_the_plan_unless_allow_unsandboxed_says_so() {
    let no = Config::parse("[night]\nenabled = true\n").unwrap();
    let e = barrier::gate_unsandboxed(&no).unwrap_err().to_string();
    assert!(
        e.contains("no sandbox") && e.contains("allow_unsandboxed = true"),
        "{e}"
    );
    let yes = Config::parse("[night]\nenabled = true\nallow_unsandboxed = true\n").unwrap();
    assert!(barrier::gate_unsandboxed(&yes).is_ok());
}

#[test]
fn a_started_opencode_run_reaches_the_program_with_its_rules() {
    let tmp = tempfile::tempdir().unwrap();
    let fake = tmp.path().join("opencode");
    std::fs::write(
        &fake,
        "#!/bin/sh\nprintf '%s\\n' \"$@\" > args.txt\nprintf '%s' \"$OPENCODE_CONFIG_CONTENT\" > rules.json\n",
    )
    .unwrap();
    std::fs::set_permissions(&fake, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    let work = tmp.path().join("w");
    std::fs::create_dir_all(&work).unwrap();
    let c = launch::build(
        &Config::default(),
        &run_of("opencode", "idea"),
        fake.to_str().unwrap(),
        &work,
        None,
        None,
    );
    let (bin, log, exit) = (
        tmp.path().join("bin"),
        tmp.path().join("log"),
        tmp.path().join("exit"),
    );
    launch::spawn(&c, &bin, &log, &exit).unwrap();
    for _ in 0..100 {
        if tmp.path().join("exit").exists() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    let args = std::fs::read_to_string(work.join("args.txt")).unwrap();
    assert!(args.starts_with("run\n--standalone\n--auto\n"), "{args}");
    let rules = std::fs::read_to_string(work.join("rules.json")).unwrap();
    assert!(rules.contains("\"git push*\":\"deny\""), "{rules}");
}

/// Without the names of the folder's MCP servers eye cannot switch them off, and the run's rules
/// (no `*` deny, `--auto`) would approve their tools unattended: the run does not start, says why
/// and leaves no worktree.
#[test]
fn an_opencode_run_does_not_start_when_its_mcp_servers_cannot_be_read() {
    let (tmp, run, paths, cfg, agents) = opencode_world("fail");
    let db = Db::open_memory().unwrap();
    let e = launch::start(&System::new(), &db, &paths, &cfg, &agents, &run).unwrap_err();
    let why = format!("{e:#}");
    assert!(
        why.contains("did not start") && why.contains("config is broken"),
        "{why}"
    );
    assert!(!tmp.path().join("bin/ran").exists());
    assert!(!super::run_dir(&paths, 9).join("wt").exists());
}

#[test]
fn a_started_opencode_run_has_its_folders_mcp_servers_switched_off() {
    let (tmp, run, paths, cfg, agents) = opencode_world("ok");
    let db = Db::open_memory().unwrap();
    launch::start(&System::new(), &db, &paths, &cfg, &agents, &run).unwrap();
    let ran = tmp.path().join("bin/ran");
    for _ in 0..100 {
        if ran.exists() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    assert!(std::fs::read_to_string(&ran)
        .unwrap()
        .contains(&format!("--agent {}", launch::OPENCODE_AGENT)));
    let config: serde_json::Value =
        serde_json::from_str(&std::fs::read_to_string(tmp.path().join("bin/config.json")).unwrap())
            .unwrap();
    assert_eq!(config["mcp"]["jira"]["enabled"], false);
}

#[test]
fn the_claude_project_folder_name_replaces_every_odd_character() {
    let tmp = tempfile::tempdir().unwrap();
    let d = tmp.path().join("a b.c");
    std::fs::create_dir_all(&d).unwrap();
    let real = d.canonicalize().unwrap();
    let name = launch::claude_project_dir(&d);
    assert!(name.starts_with('-') && name.ends_with("a-b-c"), "{name}");
    assert_eq!(name.len(), real.to_string_lossy().len());
}

#[test]
fn continuing_puts_the_transcript_where_claude_looks_from_the_worktree() {
    let tmp = tempfile::tempdir().unwrap();
    let claude = tmp.path().join("claude");
    let orig = tmp.path().join("proj");
    std::fs::create_dir_all(&orig).unwrap();
    let sid = "11111111-2222-4333-8444-555555555555";
    let pdir = claude
        .join("projects")
        .join(launch::claude_project_dir(&orig));
    std::fs::create_dir_all(&pdir).unwrap();
    let t = pdir.join(format!("{sid}.jsonl"));
    std::fs::write(&t, "{\"type\":\"user\"}\n").unwrap();
    let db = Db::open_memory().unwrap();
    session_row(&db, sid, orig.to_str().unwrap(), t.to_str());
    let cfg = Config::with_claude_dir(&claude);
    let agents = crate::agents::enabled(&cfg);
    let paths = Paths {
        home: tmp.path().join("eye"),
    };
    let wt = tmp.path().join("eye/night/1/wt");
    std::fs::create_dir_all(&wt).unwrap();
    let run = Run {
        kind: "session".into(),
        session_id: Some(sid.into()),
        agent: "claude".into(),
        ..Run::default()
    };
    launch::stage_transcript(&db, &paths, &agents, &run, &wt).unwrap();
    let dest = claude
        .join("projects")
        .join(launch::claude_project_dir(&wt))
        .join(format!("{sid}.jsonl"));
    assert_eq!(
        std::fs::read_to_string(dest).unwrap(),
        "{\"type\":\"user\"}\n"
    );
    // the original is where it was
    assert!(t.is_file());
}

// ---------- a process that really runs ----------

#[test]
fn a_spawned_run_leads_its_own_group_logs_and_leaves_an_exit_code() {
    let tmp = tempfile::tempdir().unwrap();
    let script = tmp.path().join("fake");
    std::fs::write(
        &script,
        "#!/bin/sh\necho \"args: $*\"\necho oops >&2\nexit 3\n",
    )
    .unwrap();
    std::fs::set_permissions(&script, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    let spec = launch::Spec {
        program: script.to_string_lossy().into(),
        args: vec!["-p".into(), "hello world".into()],
        cwd: tmp.path().into(),
        session_id: None,
    };
    let (log, exit) = (tmp.path().join("log"), tmp.path().join("exit"));
    let pid = launch::spawn(&spec, &tmp.path().join("bin"), &log, &exit).unwrap();
    for _ in 0..100 {
        if exit.exists() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    assert_eq!(std::fs::read_to_string(&exit).unwrap().trim(), "3");
    let text = std::fs::read_to_string(&log).unwrap();
    assert!(
        text.contains("args: -p hello world") && text.contains("oops"),
        "{text}"
    );
    assert!(pid > 1);
}

#[test]
fn two_starters_of_one_run_launch_it_once() {
    let db = db_with(1, "2026-11-21");
    let sys = Fake::new("2026-11-21", "02:00");
    let run = super::get(&db, 1).unwrap().unwrap();
    assert!(sched::start_run(&db, &sys, run.clone(), false).unwrap());
    // the second starter still holds the row it read while the run was planned
    assert!(!sched::start_run(&db, &sys, run, false).unwrap());
    assert_eq!(sys.started.borrow().len(), 1);
    assert_eq!(super::get(&db, 1).unwrap().unwrap().status, "running");
}

#[test]
fn a_run_being_launched_cannot_be_cancelled_and_cancel_wins_before() {
    let db = db_with(2, "2026-11-21");
    // a starter has claimed run 1 and is launching it
    db.conn
        .execute("UPDATE night_run SET status='starting' WHERE id=1", [])
        .unwrap();
    let err = super::cancel(&db, 1).unwrap_err().to_string();
    assert!(err.contains("starting"), "{err}");
    assert_eq!(super::get(&db, 1).unwrap().unwrap().status, "starting");
    // a cancel that came first: the starter finds the run no longer planned and launches nothing
    let stale = super::get(&db, 2).unwrap().unwrap();
    super::cancel(&db, 2).unwrap();
    let sys = Fake::new("2026-11-21", "02:00");
    assert!(!sched::start_run(&db, &sys, stale, false).unwrap());
    assert!(sys.started.borrow().is_empty());
    assert_eq!(super::get(&db, 2).unwrap().unwrap().status, "skipped");
}

#[test]
fn a_run_without_a_process_start_time_is_lost_and_never_signalled() {
    let mut db = db_with(1, "2026-11-21");
    let sys = Fake::new("2026-11-21", "02:00");
    sys.no_start_time.set(true);
    let run = super::get(&db, 1).unwrap().unwrap();
    assert!(!sched::start_run(&db, &sys, run, false).unwrap());
    let r = super::get(&db, 1).unwrap().unwrap();
    assert_eq!(r.status, "lost");
    assert!(r.pid.is_some() && r.why.as_deref().unwrap().contains("start time"));
    assert!(r.ended_at.is_some());
    // later ticks leave it alone
    sched::tick(&mut db, &sys, &cfg_with("")).unwrap();
    assert!(sys.terminated.borrow().is_empty());
    // a running row without a start time (an older eye) is never signalled when a limit is hit
    db.conn
        .execute(
            "UPDATE night_run SET status='running', ended_at=NULL, limit_kind='minutes', limit_value=1, started_at=1 WHERE id=1",
            [],
        )
        .unwrap();
    sys.alive.borrow_mut().insert(r.pid.unwrap());
    sched::tick(&mut db, &sys, &cfg_with("")).unwrap();
    assert!(sys.terminated.borrow().is_empty());
}

// ---------- agy ----------

#[test]
fn the_agy_command_runs_headless_with_accept_edits_the_sandbox_and_allow_rules() {
    let cfg = Config::parse("[night]\nagy_model = \"gemini-3.8-flash-low\"\n").unwrap();
    let c = launch::build(
        &cfg,
        &run_of("agy", "idea"),
        "agy",
        Path::new("/w/x"),
        None,
        None,
    );
    assert_eq!(c.args[0], "-p");
    assert!(c.args[1].ends_with("\n\nmake it better"), "{}", c.args[1]);
    assert_eq!(after(&c.args, "--mode"), "accept-edits");
    assert!(c.args.iter().any(|a| a == "--sandbox"));
    assert_eq!(after(&c.args, "--model"), "gemini-3.8-flash-low");
    assert_eq!(c.cwd, Path::new("/w/x"));
    assert!(c.session_id.is_none());
    assert!(!c
        .args
        .iter()
        .any(|a| a.contains("dangerously") || a == "--conversation"));
    let s: serde_json::Value = serde_json::from_str(after(&c.args, "--settings")).unwrap();
    let allow: Vec<&str> = s["permissions"]["allow"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap())
        .collect();
    assert!(allow.contains(&"command(cargo test)") && allow.contains(&"command(git status)"));
    let deny = s["permissions"]["deny"].to_string();
    assert!(
        deny.contains("command(git push)") && !deny.contains("*)"),
        "{deny}"
    );
    // no model flag when none is set
    let c = launch::build(
        &Config::default(),
        &run_of("agy", "idea"),
        "agy",
        Path::new("/w"),
        None,
        None,
    );
    assert!(!c.args.iter().any(|a| a == "--model"));
}

#[test]
fn an_agy_run_is_refused_unless_unsandboxed_runs_are_allowed_and_the_plan_says_why() {
    let no = Config::default();
    let why = barrier::agy_gate(&no).unwrap_err().to_string();
    assert!(
        why.contains("--sandbox") && why.contains("allow_unsandboxed"),
        "{why}"
    );
    let yes = Config::parse("[night]\nallow_unsandboxed = true\n").unwrap();
    assert!(!barrier::agy_gate(&yes).unwrap());

    let db = Db::open_memory().unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().to_str().unwrap();
    let id = idea(&db, Some(dir), Some("write a readme"));
    let agents_cfg = |extra: &str| {
        Config::parse(&format!(
            "[agents]\nenabled = [\"agy\"]\n[night]\nenabled = true\n{extra}\n"
        ))
        .unwrap()
    };
    let cfg = agents_cfg("");
    let e = plan_idea(
        &db,
        &cfg,
        &crate::agents::enabled(&cfg),
        id,
        &PlanOpts::default(),
    )
    .unwrap_err();
    assert!(format!("{e}").contains("allow_unsandboxed"), "{e}");
    assert_eq!(planned_count(&db).unwrap(), 0);
    let cfg = agents_cfg("allow_unsandboxed = true");
    let r = plan_idea(
        &db,
        &cfg,
        &crate::agents::enabled(&cfg),
        id,
        &PlanOpts::default(),
    )
    .unwrap();
    assert_eq!(r.agent, "agy");
}
