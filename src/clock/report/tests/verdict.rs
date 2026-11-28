//! What the verdict says, and when it says too little to name anything.

use super::*;

#[test]
fn worse_evenings_with_a_steady_model_are_you() {
    let mut w = World::new();
    w.steady_days_worse_evenings(1000);
    let r = w.report("");
    assert_eq!((r.prompts, r.corrections), (1300, 136));
    assert_eq!(
        r.bad,
        [Bad {
            from_h: 19,
            to_h: 21,
            label: "evening"
        }]
    );
    assert_eq!(r.verdict.kind, Kind::You);
    assert_eq!(
        (r.verdict.you_ratio, r.verdict.you_n),
        (Some(2.0), Some(64))
    );
    assert_eq!(r.verdict.think_ratio, Some(1.0));
    assert!(r
        .verdict
        .text
        .starts_with("Evenings: 2.0x more corrections (64)."));
    assert_eq!(
        (r.hours.len(), r.hours[19].prompts, r.hours[19].think),
        (24, 200, Some(1000))
    );
    assert_eq!(
        (r.from.as_str(), r.to.as_str()),
        ("2026-11-03", "2026-12-01")
    );
}

#[test]
fn a_model_that_thinks_less_in_those_hours_makes_it_both() {
    let mut w = World::new();
    w.steady_days_worse_evenings(700);
    let r = w.report("");
    assert_eq!(r.verdict.kind, Kind::Both);
    assert_eq!(r.verdict.think_ratio, Some(0.7));
    assert!(r.verdict.text.ends_with("Both moved."));
}

#[test]
fn a_model_that_slips_while_you_stay_steady_is_the_model() {
    let mut w = World::new();
    for h in 9..18 {
        w.hour(h, 50, 4, 1000);
    }
    // an hour with a high rate but too few corrections to rule out chance, and a shallower model
    w.hour(19, 40, 6, 500);
    let r = w.report("");
    assert_eq!(r.verdict.kind, Kind::Model);
    // the hours the sentence names are the hours the chart gets
    assert_eq!(
        r.bad
            .iter()
            .map(|b| (b.from_h, b.to_h, b.label))
            .collect::<Vec<_>>(),
        [(19, 20, "evening")]
    );
    assert_eq!(
        r.verdict.text,
        "Evenings: your corrections not clearly different. Model thinking \u{2212}50%. Tool errors flat. Mostly the model."
    );
}

#[test]
fn no_hour_standing_out_is_no_pattern() {
    let mut w = World::new();
    for h in 9..18 {
        w.hour(h, 50, 4, 1000);
    }
    let r = w.report("");
    assert_eq!(r.verdict.kind, Kind::None);
    assert!(r.bad.is_empty());
}

#[test]
fn too_few_prompts_or_corrections_say_so() {
    let mut w = World::new();
    w.hour(10, 100, 5, 1000);
    let r = w.report("");
    assert_eq!(r.verdict.kind, Kind::TooFew);
    assert!(r
        .verdict
        .text
        .starts_with("Too few to tell yet: 100 prompts and 5 corrections"));
    assert!(r.bad.is_empty());
}

#[test]
fn a_few_thoughts_in_the_hours_are_no_model_side() {
    let mut w = World::new();
    w.steady_days_worse_evenings(1000);
    let hour19 = "kind='think' AND (ts % 86400000)/3600000 IN (19, 20)";
    w.db.conn
        .execute(
            &format!(
                "DELETE FROM turn WHERE {hour19} AND rowid NOT IN
                 (SELECT rowid FROM turn WHERE {hour19} LIMIT 12)"
            ),
            [],
        )
        .unwrap();
    let r = w.report("");
    assert_eq!(r.verdict.kind, Kind::You);
    assert_eq!(r.verdict.think_ratio, None);
    assert!(r
        .verdict
        .text
        .contains("No thinking data. Tool errors flat."));
}

#[test]
fn nothing_measured_on_the_model_side_is_said_so() {
    let mut w = World::new();
    // no tool calls and no thinking at all: the steady day hours and the worse evening
    let hours: Vec<(i64, i64, i64)> = (9..18)
        .map(|h| (h, 100, 8))
        .chain((19..21).map(|h| (h, 200, 32)))
        .collect();
    for (h, prompts, corrections) in hours {
        for i in 0..prompts {
            let ts = D0 + h * H + i * 1000;
            w.turn(ts - 500, "end", 5);
            w.turn(ts, "prompt", 30);
            if i < corrections {
                w.db.conn
                    .execute(
                        "INSERT INTO correction(session_id, prompt_ts, verdict) VALUES('s',?1,'yes')",
                        [ts],
                    )
                    .unwrap();
            }
        }
    }
    let r = w.report("");
    assert_eq!(r.verdict.kind, Kind::Unmeasured);
    assert!(r.verdict.text.contains("No model-side data"));
    assert!(!r.verdict.text.contains("flat"));
    assert_eq!(r.bad.len(), 1);
}

#[test]
fn the_report_says_why_corrections_are_not_judged() {
    let w = World::new();
    let judging = |cfg: &str| {
        let r = w.report(cfg);
        (r.judging, r.judging_reason)
    };
    assert_eq!(judging(""), (Judging::On, None));
    assert_eq!(
        judging("[clock]\nllm = false"),
        (Judging::Off, Some("[clock] llm is off".into()))
    );
    let (j, why) = judging("[summary]\nenabled = false");
    assert_eq!(j, Judging::Off);
    assert!(why.unwrap().contains("[summary] enabled"));
    let (j, why) = judging("[clock]\nenabled = false");
    assert_eq!(j, Judging::Off);
    assert!(why.unwrap().contains("clock is off"));
    let none = build(
        &w.db.conn,
        &Config::default(),
        &Agents::default(),
        NOW,
        4,
        &utc,
    )
    .unwrap();
    assert_eq!(none.judging, Judging::Unavailable);
    assert!(none.judging_reason.unwrap().contains("no enabled agent"));
}

#[test]
fn the_tool_error_strip_is_one_agents_so_it_matches_the_verdict() {
    let mut w = World::new();
    w.steady_days_worse_evenings(1000);
    let alone = w.report("");
    // codex fails 1 call in 2 in the evening only; the strip must not show it
    w.db.conn
        .execute("INSERT INTO session(id, agent) VALUES('x','codex')", [])
        .unwrap();
    for i in 0..60 {
        let ts = D0 + 19 * H + i * 1000;
        w.db.conn
            .execute(
                "INSERT INTO turn(session_id, ts, kind, n) VALUES('x',?1,?2,0)",
                rusqlite::params![ts, if i % 2 == 0 { "tool" } else { "tool_error" }],
            )
            .unwrap();
    }
    let both = w.report("");
    assert_eq!(both.tool_agent.as_deref(), Some("claude"));
    assert_eq!(both.hours[19].tool_calls, alone.hours[19].tool_calls);
    assert_eq!(both.hours[19].tool_errors, alone.hours[19].tool_errors);
    assert_eq!(alone.tool_agent.as_deref(), Some("claude"));
    assert_eq!(World::new().report("").tool_agent, None);
}

#[test]
fn a_scripted_session_does_not_move_the_hours() {
    let mut w = World::new();
    w.steady_days_worse_evenings(1000);
    let before = w.report("");
    w.db.conn
        .execute("UPDATE session SET origin='headless' WHERE id='s'", [])
        .unwrap();
    let after = w.report("");
    assert_eq!((before.prompts, after.prompts), (1300, 0));
}

#[test]
fn judging_says_an_unproven_agent_is_not_used_and_the_verdict_does_not_blame_llm() {
    let w = World::new();
    let agents = Agents::from_vec(vec![Arc::new(crate::clock::judging::unproven::Unproven(
        Arc::new(crate::agents::claude::Claude::new("/nonexistent".into())),
    ))]);
    let r = build(&w.db.conn, &Config::default(), &agents, NOW, 4, &utc).unwrap();
    assert_eq!(r.judging, Judging::Unavailable);
    let why = r.judging_reason.unwrap();
    assert!(why.contains("Claude Code is not used for judging"), "{why}");
    assert!(r.verdict.text.contains(&why) && !r.verdict.text.contains("llm"));
    let off = w.report("[summary]\nenabled = false");
    assert!(off.verdict.text.contains("[summary] enabled is off"));
    assert!(!off.verdict.text.contains("[clock] llm"));
}
