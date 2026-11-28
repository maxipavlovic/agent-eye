//! The hint, and the breaks it counts from.

use super::*;

#[test]
fn the_hint_is_off_by_default_and_quiet_outside_the_bad_hours() {
    let mut w = World::new();
    w.steady_days_worse_evenings(1000);
    // now is 19:30, inside the bad band
    let off = w.report("");
    assert!(off.now.in_bad);
    assert_eq!(off.now.hint, None);
    let on = w.report("[clock]\nhints = true");
    assert_eq!(
        on.now.hint,
        Some(Hint {
            text: "Evening: your corrections usually run 2.0x now.".into(),
            offer: false
        })
    );
    // the offer is a flag: it is there when the night shift is
    let night = w.report("[clock]\nhints = true\n[night]\nenabled = true");
    assert_eq!(night.now.hint.map(|h| h.offer), Some(true));
    // the same data seen at 11:00 is outside it
    let agents = Agents::default();
    let cfg = Config::parse("[clock]\nhints = true").unwrap();
    let morning = build(
        &w.db.conn,
        &cfg,
        &agents,
        NOW - 8 * H - 30 * 60_000,
        4,
        &utc,
    )
    .unwrap();
    assert!(!morning.now.in_bad && morning.now.hint.is_none());
}

#[test]
fn the_picker_hint_is_the_hint_text() {
    let mut w = World::new();
    w.steady_days_worse_evenings(1000);
    let agents = Agents::default();
    let hint = |cfg: &str| {
        let cfg = Config::parse(cfg).unwrap();
        now_hint(&w.db.conn, &cfg, &agents, NOW, &utc).unwrap()
    };
    assert_eq!(
        hint("[clock]\nhints = true").as_deref(),
        Some("Evening: your corrections usually run 2.0x now.")
    );
    assert_eq!(hint(""), None, "hints are off by default");
    assert_eq!(hint("[clock]\nhints = true\nenabled = false"), None);
}

#[test]
fn since_break_is_zero_after_a_long_quiet_and_counts_from_the_last_break_otherwise() {
    let mut w = World::new();
    for (m, correction) in [(0, false), (10, false), (20, true)] {
        w.turn(NOW - 30 * 60_000 + m * 60_000, "prompt", 10);
        if correction {
            w.db.conn
                .execute(
                    "INSERT INTO correction(session_id, prompt_ts, verdict) VALUES('s',?1,'yes')",
                    [NOW - 30 * 60_000 + m * 60_000],
                )
                .unwrap();
        }
    }
    let r = w.report("");
    // the stretch began 30 minutes ago, the last prompt 10 minutes ago
    assert_eq!(r.now.since_break_min, Some(30));
    assert_eq!(r.since_break[0].prompts, 3);
    let later = build(
        &w.db.conn,
        &Config::default(),
        &Agents::default(),
        NOW + 2 * H,
        4,
        &utc,
    )
    .unwrap();
    assert_eq!(later.now.since_break_min, Some(0));
}

#[test]
fn breaks_come_from_idle_spans_and_gaps_together_when_idle_is_on() {
    let mut w = World::new();
    for m in [150, 125, 100, 75, 50] {
        w.turn(NOW - m * 60_000, "prompt", 10);
    }
    // the user was away from minute 100 to minute 60 before now: no gap between prompts shows it
    w.db.conn
        .execute(
            "INSERT INTO idle_span(start_ms, end_ms) VALUES(?1,?2)",
            [NOW - 100 * 60_000, NOW - 60 * 60_000],
        )
        .unwrap();
    let by_gaps = w.report("[clock]\nbreak_minutes = 30");
    let by_idle = w.report("[clock]\nbreak_minutes = 30\nidle = true");
    assert!(by_idle.idle && !by_gaps.idle);
    let counts = |r: &Report| r.since_break.iter().map(|b| b.prompts).collect::<Vec<_>>();
    // by gaps: one stretch from the first prompt, the last two are over an hour in
    assert_eq!(counts(&by_gaps), [3, 2, 0, 0]);
    // with idle: the span ends before the last prompt, which starts a fresh stretch
    assert_eq!(counts(&by_idle), [4, 1, 0, 0]);
}

#[test]
fn a_night_with_no_idle_span_is_still_a_break() {
    // the daemon was not running overnight, so there is no span; the gap is there
    let mut w = World::new();
    for m in [12 * 60 + 30, 12 * 60, 20, 10] {
        w.turn(NOW - m * 60_000, "prompt", 10);
    }
    let r = w.report("[clock]\nidle = true");
    let counts: Vec<_> = r.since_break.iter().map(|b| b.prompts).collect();
    assert_eq!(counts, [4, 0, 0, 0]);
    assert_eq!(r.now.since_break_min, Some(20));
}

#[test]
fn every_window_gets_the_hint_of_the_same_four_weeks() {
    let mut w = World::new();
    w.steady_days_worse_evenings(1000);
    let agents = Agents::default();
    let cfg = Config::parse("[clock]\nhints = true").unwrap();
    let hint = |weeks| {
        build(&w.db.conn, &cfg, &agents, NOW, weeks, &utc)
            .unwrap()
            .now
            .hint
    };
    let four = hint(HINT_WEEKS).expect("the evening hint");
    for weeks in [1, 2, 8, MAX_WEEKS] {
        assert_eq!(hint(weeks), Some(four.clone()), "{weeks} weeks");
    }
    // with hints off no window has one
    let off = Config::default();
    assert!(build(&w.db.conn, &off, &agents, NOW, 1, &utc)
        .unwrap()
        .now
        .hint
        .is_none());
}
