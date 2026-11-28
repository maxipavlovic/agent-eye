//! The once-a-minute check: what starts, what a limit stops, and where a finished run ends up.

use super::*;

#[test]
fn nothing_starts_until_the_night_shift_is_switched_on() {
    let mut db = db_with(1, "2026-11-21");
    let f = Fake::new("2026-11-21", "03:00");
    let off = Config::parse("[night]\nenabled = false\n").unwrap();
    assert!(tick(&mut db, &f, &off).started.is_empty());
    assert_eq!(status_of(&db, 1), "planned");
}

#[test]
fn the_quiet_rule_holds_new_runs_back_but_not_running_ones() {
    let cfg = cfg_with("");
    let mut db = db_with(2, "2026-11-21");
    let f = Fake::new("2026-11-21", "03:00");
    f.busy.set(true);
    assert!(tick(&mut db, &f, &cfg).started.is_empty());
    f.busy.set(false);
    assert_eq!(tick(&mut db, &f, &cfg).started.len(), 2);
    // a session you start now does not stop the runs that already go
    f.busy.set(true);
    let p = tick(&mut db, &f, &cfg);
    assert!(p.finished.is_empty() && p.stopped.is_empty());
    assert_eq!(status_of(&db, 1), "running");
}

#[test]
fn planned_runs_never_block_each_other_up_to_parallel() {
    let cfg = cfg_with("parallel = 2");
    let mut db = db_with(3, "2026-11-21");
    let f = Fake::new("2026-11-21", "03:00");
    assert_eq!(tick(&mut db, &f, &cfg).started, vec![1, 2]);
    assert_eq!(status_of(&db, 3), "planned");
    // nothing more while both go
    assert!(tick(&mut db, &f, &cfg).started.is_empty());
    // one ends: the third starts on the pass that finds the room
    let r1 = get(&db, 1).unwrap().unwrap();
    f.end(&r1, 0);
    let p = tick(&mut db, &f, &cfg);
    assert_eq!(p.finished, vec![1]);
    assert_eq!(p.started, vec![3]);
    assert_eq!(status_of(&db, 1), "done");
    assert!(f
        .notes
        .borrow()
        .iter()
        .any(|n| n == "Night shift: 1 run finished"));
}

fn token_session(db: &Db, id: &str, tokens: i64) {
    session_row(db, id, "/n/1/wt", None);
    db.conn
        .execute(
            "UPDATE session SET tok_in=?2 WHERE id=?1",
            params![id, tokens],
        )
        .unwrap();
}

#[test]
fn a_token_budget_stops_the_run_and_says_why() {
    let cfg = cfg_with("");
    let mut db = db_with(1, "2026-11-21");
    let f = Fake::new("2026-11-21", "03:00");
    running_run(&db, &f, &cfg, Some("2M"), "s-1");
    token_session(&db, "s-1", 1_000_000);
    tick(&mut db, &f, &cfg);
    assert_eq!(status_of(&db, 1), "running", "under the budget");
    db.conn
        .execute("UPDATE session SET tok_in=2500000 WHERE id='s-1'", [])
        .unwrap();
    let p = tick(&mut db, &f, &cfg);
    assert_eq!(p.stopped, vec![1]);
    let r = get(&db, 1).unwrap().unwrap();
    assert_eq!(r.status, "stopped");
    assert!(r.why.unwrap().contains("token budget"), "why");
    assert_eq!(f.terminated.borrow().len(), 1);
    // while the process lingers it is not finished; when it is gone it is, and stays stopped
    assert!(r.ended_at.is_none());
    f.end(&get(&db, 1).unwrap().unwrap(), 143);
    tick(&mut db, &f, &cfg);
    let r = get(&db, 1).unwrap().unwrap();
    assert_eq!(r.status, "stopped");
    assert!(r.ended_at.is_some());
}

#[test]
fn a_time_budget_stops_the_run() {
    let cfg = cfg_with("");
    let mut db = db_with(1, "2026-11-21");
    let f = Fake::new("2026-11-21", "03:00");
    running_run(&db, &f, &cfg, Some("30m"), "s-1");
    tick(&mut db, &f, &cfg);
    f.now.set(f.now.get() + 29 * 60_000);
    assert!(tick(&mut db, &f, &cfg).stopped.is_empty());
    f.now.set(f.now.get() + 2 * 60_000);
    assert_eq!(tick(&mut db, &f, &cfg).stopped, vec![1]);
    assert!(get(&db, 1)
        .unwrap()
        .unwrap()
        .why
        .unwrap()
        .contains("time limit 30 min"));
}

#[test]
fn a_weekly_percent_limit_stops_the_run_from_the_stored_plan_data() {
    let cfg = cfg_with("");
    let mut db = db_with(1, "2026-11-21");
    let f = Fake::new("2026-11-21", "03:00");
    running_run(&db, &f, &cfg, Some("80%"), "s-1");
    let record = |db: &Db, pct, resets| {
        crate::usage::limits::record(
            &db.conn,
            "claude",
            &crate::usage::PlanLimits {
                seen_at: f.now.get(),
                plan: None,
                windows: vec![weekly_window(pct, resets)],
            },
        )
        .unwrap();
    };
    record(&db, 50.0, None);
    tick(&mut db, &f, &cfg);
    assert_eq!(status_of(&db, 1), "running");
    // stale data from a window that has reset says nothing
    record(&db, 95.0, Some(f.now.get() - 1000));
    assert!(tick(&mut db, &f, &cfg).stopped.is_empty());
    f.now.set(f.now.get() + 1000);
    record(&db, 81.0, Some(f.now.get() + 3_600_000));
    assert_eq!(tick(&mut db, &f, &cfg).stopped, vec![1]);
    assert_eq!(
        get(&db, 1).unwrap().unwrap().why.as_deref(),
        Some("weekly limit 80% reached (81% used)")
    );
}

#[test]
fn a_run_that_ran_out_of_plan_starts_again_on_the_other_agent_when_allowed() {
    let cfg = two_agents();
    let mut db = db_with(2, "2026-11-21");
    db.conn
        .execute("UPDATE night_run SET switch_ok=1 WHERE id=1", [])
        .unwrap();
    let mut f = Fake::new("2026-11-21", "03:00");
    f.other = Some("codex".into());
    tick(&mut db, &f, &cfg);
    let (r1, r2) = (get(&db, 1).unwrap().unwrap(), get(&db, 2).unwrap().unwrap());
    f.tails.borrow_mut().insert(
        1,
        "You've hit your session limit · resets 9pm (Europe/Madrid)".into(),
    );
    f.tails.borrow_mut().insert(
        2,
        "You've hit your session limit · resets 9pm (Europe/Madrid)".into(),
    );
    f.end(&r1, 1);
    f.end(&r2, 1);
    tick(&mut db, &f, &cfg);
    let r1 = get(&db, 1).unwrap().unwrap();
    assert_eq!(r1.status, "failed");
    assert!(r1.why.unwrap().contains("started again on codex"));
    // the one with switch allowed has a successor on codex, and it started in the same pass
    let new = get(&db, 3).unwrap().unwrap();
    assert_eq!(
        (new.agent.as_str(), new.prompt.as_str()),
        ("codex", "do it")
    );
    assert_eq!(new.status, "running");
    // the one without it just failed, with the reason
    let r2 = get(&db, 2).unwrap().unwrap();
    assert_eq!(r2.status, "failed");
    assert!(r2.why.unwrap().contains("hit your session limit"));
    assert!(get(&db, 4).unwrap().is_none());
}

#[test]
fn a_run_whose_plan_is_already_out_starts_on_the_other_agent() {
    let cfg = two_agents();
    let mut db = db_with(1, "2026-11-21");
    db.conn
        .execute("UPDATE night_run SET switch_ok=1 WHERE id=1", [])
        .unwrap();
    let mut f = Fake::new("2026-11-21", "03:00");
    f.other = Some("codex".into());
    crate::usage::limits::record(
        &db.conn,
        "claude",
        &crate::usage::PlanLimits {
            seen_at: f.now.get(),
            plan: None,
            windows: vec![weekly_window(100.0, Some(f.now.get() + 1_000_000))],
        },
    )
    .unwrap();
    tick(&mut db, &f, &cfg);
    assert_eq!(get(&db, 1).unwrap().unwrap().agent, "codex");
}

#[test]
fn a_daemon_restart_finds_running_runs_again_and_finishes_the_ended_ones() {
    let cfg = cfg_with("");
    let mut db = db_with(2, "2026-11-21");
    let f = Fake::new("2026-11-21", "03:00");
    tick(&mut db, &f, &cfg);
    let (a, b) = (get(&db, 1).unwrap().unwrap(), get(&db, 2).unwrap().unwrap());
    // a new scheduler (a new Fake) that knows only which pids are alive: run 1 is, run 2 is gone
    let g = Fake::new("2026-11-21", "03:10");
    g.alive.borrow_mut().insert(a.pid.unwrap());
    g.exits.borrow_mut().insert(2, 0);
    let p = tick(&mut db, &g, &cfg);
    assert_eq!(p.finished, vec![b.id]);
    assert!(
        p.started.is_empty(),
        "the running one is not started a second time"
    );
    assert_eq!(status_of(&db, 1), "running");
    assert_eq!(status_of(&db, 2), "done");
    assert_eq!(g.started.borrow().len(), 0);
}

#[test]
fn a_done_idea_leaves_ideas_for_its_session_a_failed_one_stays_and_discard_gives_it_back() {
    let cfg = cfg_with("");
    let mut db = db_with(2, "2026-11-21");
    // the runs are for ideas 1 and 2
    let (a, b) = (
        idea(&db, Some("/x"), Some("do it")),
        idea(&db, Some("/x"), Some("do it")),
    );
    assert_eq!((a, b), (1, 2));
    let f = Fake::new("2026-11-21", "03:00");
    f.sessions.borrow_mut().insert(1, "s-1".into());
    f.sessions.borrow_mut().insert(2, "s-2".into());
    session_row(&db, "s-1", "/n/1/wt", None);
    session_row(&db, "s-2", "/n/2/wt", None);
    tick(&mut db, &f, &cfg);
    f.end(&get(&db, 1).unwrap().unwrap(), 0);
    f.end(&get(&db, 2).unwrap().unwrap(), 1);
    tick(&mut db, &f, &cfg);
    let linked = |id: i64| crate::ideas::get(&db, id).unwrap().unwrap().session_id;
    assert_eq!(linked(1).as_deref(), Some("s-1"));
    assert_eq!(linked(2), None);
    assert!(crate::ideas::list_open(&db)
        .unwrap()
        .iter()
        .all(|i| i.id != 1));
    // DISCARD threw the night's work away: the idea is back in Ideas
    super::discarded(&db, &get(&db, 1).unwrap().unwrap()).unwrap();
    assert_eq!(linked(1), None);
    assert!(get(&db, 1).unwrap().unwrap().worktree.is_none());
}

#[test]
fn a_finished_run_puts_its_session_in_needs_you_with_the_next_step() {
    let cfg = cfg_with("");
    let mut db = db_with(1, "2026-11-21");
    let f = Fake::new("2026-11-21", "03:00");
    f.sessions.borrow_mut().insert(1, "s-1".into());
    session_row(&db, "s-1", "/n/1/wt", None);
    tick(&mut db, &f, &cfg);
    f.end(&get(&db, 1).unwrap().unwrap(), 0);
    tick(&mut db, &f, &cfg);
    let r = get(&db, 1).unwrap().unwrap();
    assert_eq!(
        (r.status.as_str(), r.report.as_deref()),
        ("done", Some("all done"))
    );
    assert_eq!(r.diff_stat.as_deref(), Some(" a.txt | 1 +"));
    assert_eq!(r.run_session_id.as_deref(), Some("s-1"));
    assert!(r.ended_at.is_some());
    let s = db.session_by_id("s-1").unwrap().unwrap();
    assert_eq!(s.column_manual.as_deref(), Some("needs_you"));
    assert_eq!(s.next_step.as_deref(), Some(NEXT_STEP));
    assert_eq!(of_session(&db, "s-1").unwrap().unwrap().id, 1);
}

#[test]
fn a_failed_run_keeps_the_last_line_of_its_log_as_the_reason() {
    let cfg = cfg_with("");
    let mut db = db_with(1, "2026-11-21");
    let f = Fake::new("2026-11-21", "03:00");
    tick(&mut db, &f, &cfg);
    f.tails
        .borrow_mut()
        .insert(1, "starting\nboom: no such file\n\n".into());
    f.end(&get(&db, 1).unwrap().unwrap(), 2);
    tick(&mut db, &f, &cfg);
    let r = get(&db, 1).unwrap().unwrap();
    assert_eq!(r.status, "failed");
    assert_eq!(r.why.as_deref(), Some("exit 2: boom: no such file"));
}

#[test]
fn a_session_kept_quiet_does_not_count_as_you_at_work() {
    let now = 10_000_000;
    let night = Path::new("/home/x/.agent-eye/night");
    let live = |entrypoint: &str| crate::agents::LiveSession {
        pid: 1,
        session_id: "s".into(),
        cwd: Some("/work/p".into()),
        status: Some("busy".into()),
        updated_at: Some(now),
        entrypoint: Some(entrypoint.into()),
        alive: true,
        waiting_for: None,
        remote_url: None,
        loops: vec![],
    };
    let mut cfg = Config::default();
    let work = |e: &str, cfg: &Config| {
        let quiet = crate::quiet::Quiet::of(cfg);
        sched::is_your_work("claude", &live(e), night, quiet, now, 60_000)
    };
    // the terminal and an app count while nothing is quiet; a script never does
    assert!(work("cli", &cfg) && work("sdk-py", &cfg));
    assert!(!work("sdk-cli", &cfg));
    cfg.board.quiet = vec!["app".into()];
    assert!(!work("sdk-py", &cfg) && !work("sdk-ts", &cfg));
    assert!(work("cli", &cfg), "your own session still counts");
}
