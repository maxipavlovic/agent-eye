//! Limits and planning: what a run may be planned with, and what is refused.

use super::*;

// ---------- limits ----------

#[test]
fn limits_parse_in_every_form_and_refuse_nonsense() {
    assert_eq!(Limit::parse("30%").unwrap(), Limit::WeeklyPercent(30));
    assert_eq!(Limit::parse("2M").unwrap(), Limit::Tokens(2_000_000));
    assert_eq!(Limit::parse("500k").unwrap(), Limit::Tokens(500_000));
    assert_eq!(Limit::parse("90m").unwrap(), Limit::Minutes(90));
    assert_eq!(Limit::parse("2h").unwrap(), Limit::Minutes(120));
    assert_eq!(Limit::parse("1.5M").unwrap(), Limit::Tokens(1_500_000));
    for bad in ["", "x", "0%", "101%", "-3m", "90", "m"] {
        assert!(Limit::parse(bad).is_err(), "{bad}");
    }
    let l = Limit::Minutes(90);
    assert_eq!(Limit::from_parts(Some(l.kind()), Some(l.value())), Some(l));
}

// ---------- planning ----------

#[test]
fn an_idea_needs_a_folder_and_a_prompt_and_says_which() {
    let db = Db::open_memory().unwrap();
    let cfg = Config::default();
    let agents = crate::agents::enabled(&cfg);
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().to_str().unwrap();
    let no_folder = idea(&db, None, Some("p"));
    let e = plan_idea(&db, &cfg, &agents, no_folder, &PlanOpts::default()).unwrap_err();
    assert!(format!("{e}").contains("no folder"), "{e}");
    let no_prompt = idea(&db, Some(dir), None);
    let e = plan_idea(&db, &cfg, &agents, no_prompt, &PlanOpts::default()).unwrap_err();
    assert!(format!("{e}").contains("no prompt"), "{e}");
    let ok = idea(&db, Some(dir), Some("write a readme"));
    let r = plan_idea(&db, &cfg, &agents, ok, &PlanOpts::default()).unwrap();
    assert_eq!(
        (r.status.as_str(), r.kind.as_str(), r.agent.as_str()),
        ("planned", "idea", "claude")
    );
    assert_eq!(planned_count(&db).unwrap(), 1);
    assert_eq!(get(&db, r.id).unwrap().unwrap().prompt, "write a readme");
}

#[test]
fn a_limit_the_data_cannot_check_is_refused_with_the_reason() {
    let db = Db::open_memory().unwrap();
    let cfg = Config::default();
    let agents = crate::agents::enabled(&cfg);
    let tmp = tempfile::tempdir().unwrap();
    let id = idea(&db, Some(tmp.path().to_str().unwrap()), Some("p"));
    let weekly = PlanOpts {
        limit: Some(Limit::WeeklyPercent(80)),
        ..Default::default()
    };
    let e = plan_idea(&db, &cfg, &agents, id, &weekly).unwrap_err();
    assert!(
        format!("{e}").contains("statusline") || format!("{e}").contains("eye install"),
        "{e}"
    );
    assert!(format!("{e}").contains("no weekly plan data"), "{e}");
    // tokens and minutes can always be checked
    for l in [Limit::Tokens(1000), Limit::Minutes(5)] {
        plan_idea(
            &db,
            &cfg,
            &agents,
            id,
            &PlanOpts {
                limit: Some(l),
                ..Default::default()
            },
        )
        .unwrap();
    }
    // with data it is accepted
    crate::usage::limits::record(
        &db.conn,
        "claude",
        &crate::usage::PlanLimits {
            seen_at: 1,
            plan: None,
            windows: vec![weekly_window(10.0, None)],
        },
    )
    .unwrap();
    plan_idea(&db, &cfg, &agents, id, &weekly).unwrap();
}

#[test]
fn switching_needs_a_second_agent_and_never_applies_to_a_continued_session() {
    let db = Db::open_memory().unwrap();
    let cfg = Config::default();
    let agents = crate::agents::enabled(&cfg);
    let tmp = tempfile::tempdir().unwrap();
    let id = idea(&db, Some(tmp.path().to_str().unwrap()), Some("p"));
    let e = plan_idea(
        &db,
        &cfg,
        &agents,
        id,
        &PlanOpts {
            switch: true,
            ..Default::default()
        },
    )
    .unwrap_err();
    assert!(format!("{e}").contains("second enabled agent"), "{e}");
    let cfg2 = two_agents();
    let both = crate::agents::enabled(&cfg2);
    plan_idea(
        &db,
        &cfg2,
        &both,
        id,
        &PlanOpts {
            switch: true,
            ..Default::default()
        },
    )
    .unwrap();
}

#[test]
fn continue_tonight_needs_a_prompt_and_refuses_a_switch() {
    let db = Db::open_memory().unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let cfg = Config::default();
    let agents = crate::agents::enabled(&cfg);
    let sid = "11111111-2222-4333-8444-555555555555";
    session_row(&db, sid, tmp.path().to_str().unwrap(), None);
    let e = plan_session(&db, &cfg, &agents, "111111", &PlanOpts::default()).unwrap_err();
    assert!(format!("{e}").contains("needs a prompt"), "{e}");
    let e = plan_session(
        &db,
        &cfg,
        &agents,
        "111111",
        &PlanOpts {
            prompt: Some("go".into()),
            switch: true,
            ..Default::default()
        },
    )
    .unwrap_err();
    assert!(format!("{e}").contains("ideas"), "{e}");
    let r = plan_session(
        &db,
        &cfg,
        &agents,
        "111111",
        &PlanOpts {
            prompt: Some("finish the tests".into()),
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(r.kind, "session");
    assert_eq!(r.session_id.as_deref(), Some(sid));
}

#[test]
fn cancel_only_works_on_a_planned_run() {
    let db = db_with(2, "2026-11-21");
    cancel(&db, 1).unwrap();
    assert_eq!(status_of(&db, 1), "skipped");
    assert!(cancel(&db, 1).is_err());
    db.conn
        .execute("UPDATE night_run SET status='running' WHERE id=2", [])
        .unwrap();
    assert!(cancel(&db, 2).is_err());
    assert!(set_limit(&db, &crate::agents::enabled(&Config::default()), 2, None).is_err());
}
