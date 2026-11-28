use super::*;
use crate::agents::claude::Claude;
use crate::clock::verdict::Kind;
use crate::db::Db;
use std::sync::Arc;

const H: i64 = 3_600_000;
const DAY: i64 = 86_400_000;
/// 2026-11-10 00:00 UTC.
const D0: i64 = 20_767 * DAY;
/// Three weeks on, at 19:30, so a four-week window holds all of the days seeded.
const NOW: i64 = D0 + 21 * DAY + 19 * H + 30 * 60_000;

fn utc(_: i64) -> i64 {
    0
}

struct World {
    db: Db,
    n: i64,
}

impl World {
    fn new() -> World {
        let db = Db::open_memory().unwrap();
        db.conn
            .execute("INSERT INTO session(id, agent) VALUES('s','claude')", [])
            .unwrap();
        World { db, n: 0 }
    }

    fn turn(&mut self, ts: i64, kind: &str, n: i64) {
        self.db
            .conn
            .execute(
                "INSERT INTO turn(session_id, ts, kind, n) VALUES('s',?1,?2,?3)",
                rusqlite::params![ts, kind, n],
            )
            .unwrap();
    }

    /// `prompts` prompts in local hour `h`, all judged, of which `corrections` were corrections,
    /// each with an agent turn before it, 20 tool calls (2 failed) and one thought of `think`.
    fn hour(&mut self, h: i64, prompts: i64, corrections: i64, think: i64) {
        for i in 0..prompts {
            self.n += 1;
            let ts = D0 + (self.n % 20) * DAY + h * H + i * 1000;
            self.turn(ts - 500, "end", 5);
            self.turn(ts, "prompt", 30);
            // the pass stores a verdict for every prompt it judged, `no` as well as `yes`
            self.db
                .conn
                .execute(
                    "INSERT INTO correction(session_id, prompt_ts, verdict, model) VALUES('s',?1,?2,'haiku')",
                    rusqlite::params![ts, if i < corrections { "yes" } else { "no" }],
                )
                .unwrap();
            // every call is a `tool`, and a failed one a `tool_error` as well
            for k in 0..20 {
                self.turn(ts + 10 + k, "tool", 0);
                if k < 2 {
                    self.turn(ts + 10 + k, "tool_error", 0);
                }
            }
            self.turn(ts + 40, "think", think);
        }
    }

    /// Nine day hours at 8% and two evening hours at 16%: enough that shuffling the corrections
    /// over the prompts rarely does as well.
    fn steady_days_worse_evenings(&mut self, evening_think: i64) {
        for h in 9..18 {
            self.hour(h, 100, 8, 1000);
        }
        for h in 19..21 {
            self.hour(h, 200, 32, evening_think);
        }
    }

    fn report(&self, cfg: &str) -> Report {
        let agents = Agents::from_vec(vec![Arc::new(Claude::new("/nonexistent".into()))]);
        build(
            &self.db.conn,
            &Config::parse(cfg).unwrap(),
            &agents,
            NOW,
            4,
            &utc,
        )
        .unwrap()
    }
}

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

/// A fixed-seed xorshift, so the noise is the same on every run.
struct Noise(u64);

impl Noise {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn chance(&mut self, p: f64) -> bool {
        (self.next() % 10_000) as f64 / 10_000.0 < p
    }

    /// A standard normal number (Box-Muller).
    fn normal(&mut self) -> f64 {
        let unit = |n: &mut Noise| ((n.next() >> 11) as f64 + 0.5) / (1u64 << 53) as f64;
        let (u, v) = (unit(self), unit(self));
        (-2.0 * u.ln()).sqrt() * (std::f64::consts::TAU * v).cos()
    }
}

/// What real Claude transcripts show, counted read-only on 1,447 turns with tool calls and 17,279
/// thoughts: a turn has 6 calls at the median and a few have over a hundred; a failed call comes
/// with the turn it is in, so failures vary between turns 1.2 to 1.5 times more than independent
/// calls would (a turn is either going fine or stuck failing again and again); the length of a
/// thought varies with a log-normal spread of 0.8 around 1,740.
const CALLS_MEDIAN: f64 = 6.0;
const CALLS_SPREAD: f64 = 1.25;
/// The share of turns that are stuck, and how often a call fails in a stuck turn and in the others.
const STUCK: f64 = 0.02;
const FAILS_STUCK: f64 = 0.3;
const FAILS_OTHERWISE: f64 = 0.02;
const THINK_MEDIAN: f64 = 1740.0;
const THINK_SPREAD: f64 = 0.79;

/// Twelve hours of random steering for two agents (`per_hour` prompts an hour each), the same 8% of
/// prompts corrected in every hour, the real shape of calls and thoughts above; `worse` lifts the
/// corrections of three evening hours to `worse`.
fn seeded_world(seed: u64, worse: f64, per_hour: i64) -> World {
    let mut w = World::new();
    w.db.conn
        .execute("INSERT INTO session(id, agent) VALUES('o','codex')", [])
        .unwrap();
    let mut noise = Noise(seed * 7919 + 104_729);
    for _ in 0..10 {
        noise.chance(0.5);
    }
    w.db.conn.execute_batch("BEGIN").unwrap();
    let mut put =
        w.db.conn
            .prepare("INSERT INTO turn(session_id, ts, kind, n) VALUES(?1,?2,?3,?4)")
            .unwrap();
    let mut correct = w
        .db
        .conn
        .prepare("INSERT INTO correction(session_id, prompt_ts, verdict, model) VALUES(?1,?2,'yes','haiku')")
        .unwrap();
    for (session, day_shift) in [("s", 0), ("o", 1)] {
        for h in 9..21 {
            let p = if (18..21).contains(&h) { worse } else { 0.08 };
            for i in 0..per_hour {
                w.n += 1;
                let ts = D0 + ((w.n + day_shift) % 20) * DAY + h * H + i * 1000;
                put.execute(rusqlite::params![session, ts - 500, "end", 5])
                    .unwrap();
                put.execute(rusqlite::params![session, ts, "prompt", 30])
                    .unwrap();
                let calls = (CALLS_MEDIAN * (CALLS_SPREAD * noise.normal()).exp()).ceil() as i64;
                let fails = if noise.chance(STUCK) {
                    FAILS_STUCK
                } else {
                    FAILS_OTHERWISE
                };
                for k in 0..calls.min(150) {
                    // every call is a `tool`, and a failed one a `tool_error` as well
                    put.execute(rusqlite::params![session, ts + 10 + k, "tool", 0])
                        .unwrap();
                    if noise.chance(fails) {
                        put.execute(rusqlite::params![session, ts + 10 + k, "tool_error", 0])
                            .unwrap();
                    }
                }
                let think = THINK_MEDIAN * (THINK_SPREAD * noise.normal()).exp();
                put.execute(rusqlite::params![session, ts + 200, "think", think as i64])
                    .unwrap();
                if noise.chance(p) {
                    correct.execute(rusqlite::params![session, ts]).unwrap();
                }
            }
        }
    }
    drop((put, correct));
    w.db.conn.execute_batch("COMMIT").unwrap();
    w
}

fn two_agents() -> Agents {
    Agents::from_vec(vec![
        Arc::new(Claude::new("/nonexistent".into())),
        Arc::new(crate::agents::codex::Codex::new("/nonexistent".into())),
    ])
}

/// The whole report of each of `seeds` random worlds (`worse` is the correction rate of the three
/// evening hours, `per_hour` the prompts an hour for each agent).
fn reports(seeds: std::ops::RangeInclusive<u64>, worse: f64, per_hour: i64) -> Vec<Report> {
    let agents = two_agents();
    seeds
        .map(|seed| {
            let w = seeded_world(seed, worse, per_hour);
            let cfg = Config::parse("").unwrap();
            build(&w.db.conn, &cfg, &agents, NOW, 4, &utc).unwrap()
        })
        .collect()
}

/// How many reports name the three evening hours as yours (alone or with the model).
fn found_the_evenings(reports: &[Report]) -> usize {
    reports
        .iter()
        .filter(|r| {
            matches!(r.verdict.kind, Kind::You | Kind::Both)
                && !r.bad.is_empty()
                && r.bad
                    .iter()
                    .all(|b| (18..21).contains(&b.from_h) && b.to_h <= 21)
        })
        .count()
}

/// The report's power, measured on worlds built from what real transcripts look like (see
/// `CALLS_MEDIAN`): a doubled correction rate in three evening hours, 2,160 prompts in all (about
/// four weeks of two agents in steady use), is found in nine worlds in ten. The bar is four in five.
#[test]
fn a_doubled_rate_in_the_evenings_is_seen_in_nine_worlds_in_ten_from_2000_prompts() {
    let found = found_the_evenings(&reports(1..=30, 0.16, 90));
    assert!(found >= 24, "{found} of 30 doubled rates are found");
}

/// ...and with half the prompts it is found in about two worlds in three, with 960 in about one
/// in two: a verdict on a light month is a coin toss that never gives a false alarm.
#[test]
fn a_doubled_rate_over_1000_prompts_is_seen_about_half_the_time() {
    let found = found_the_evenings(&reports(1..=40, 0.16, 40));
    assert!(
        (16..=30).contains(&found),
        "{found} of 40 doubled rates are found"
    );
}

/// How many of the noise worlds of `seeds` the report names a pattern in, at each size from a
/// light month to a heavy one.
fn noise_worlds_with_a_verdict(seeds: std::ops::RangeInclusive<u64>) -> Vec<(i64, usize)> {
    [40, 90]
        .map(|per_hour| {
            let named = reports(seeds.clone(), 0.08, per_hour)
                .iter()
                .filter(|r| r.verdict.kind.names_hours())
                .count();
            (per_hour, named)
        })
        .to_vec()
}

/// With nothing going on (the same 8% corrected in every hour; real shapes of calls, failures in
/// bursts and thoughts), the report names a pattern in at most one world in ten, at every size
/// from a light month to a heavy one: the spec's rate for a false alarm over every test the
/// verdict uses (`holm`). This is the guard that runs with every `cargo test`, on 20 worlds; the
/// full sweep of 200 is `pure_noise_gets_a_verdict_in_at_most_one_world_in_ten`.
#[test]
fn twenty_noise_worlds_name_a_pattern_in_at_most_two() {
    for (per_hour, named) in noise_worlds_with_a_verdict(1..=20) {
        assert!(
            named <= 2,
            "{named} of 20 noise worlds with {per_hour} prompts an hour name a pattern"
        );
    }
}

/// The same on 200 worlds, which is what the spec's rate is about. It takes over a minute, so it
/// runs on its own: `cargo test --lib -- --ignored`, which the Linux job of CI does.
#[test]
#[ignore = "over a minute; CI runs it with --ignored"]
fn pure_noise_gets_a_verdict_in_at_most_one_world_in_ten() {
    for (per_hour, named) in noise_worlds_with_a_verdict(1..=200) {
        assert!(
            named <= 20,
            "{named} of 200 noise worlds with {per_hour} prompts an hour name a pattern"
        );
    }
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
fn an_empty_database_gives_a_whole_empty_report() {
    let r = World::new().report("");
    assert_eq!((r.prompts, r.corrections, r.pending), (0, 0, 0));
    assert_eq!(r.hours.len(), 24);
    assert_eq!(r.since_break.len(), 4);
    assert_eq!(r.verdict.kind, Kind::TooFew);
    assert_eq!(
        (r.now.in_bad, r.now.since_break_min, r.now.hint.clone()),
        (false, None, None)
    );
    assert!(r.agents.is_empty());
}

#[test]
fn a_switched_off_clock_reports_nothing() {
    let mut w = World::new();
    w.steady_days_worse_evenings(1000);
    let r = w.report("[clock]\nenabled = false");
    assert!(!r.enabled && !r.llm);
    assert_eq!(r.prompts, 0);
    assert_eq!(r.verdict.kind, Kind::TooFew);
}

#[test]
fn with_judging_off_nothing_is_pending_and_nothing_is_corrected() {
    let mut w = World::new();
    w.steady_days_worse_evenings(1000);
    // a prompt after an agent turn that the pass has not judged yet
    w.turn(NOW - H, "end", 5);
    w.turn(NOW - H + 500, "prompt", 30);
    let on = w.report("");
    assert!(on.llm && on.pending == 1);
    let off = w.report("[clock]\nllm = false");
    assert!(!off.llm);
    assert_eq!(off.pending, 0);
}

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
fn agents_are_listed_with_their_thinking_unit() {
    let mut w = World::new();
    w.hour(10, 3, 1, 100);
    let r = w.report("");
    assert_eq!(
        r.agents,
        [AgentRow {
            agent: "claude".into(),
            prompts: 3,
            corrections: 1,
            think: Some("signature"),
            think_unit: Some("signature"),
            think_ratio: None,
            tool_error_ratio: None,
            think_note: Some("no worse hours to compare"),
            tool_error_note: Some("no worse hours to compare"),
            signals: vec![
                "prompt",
                "end",
                "interrupt",
                "tool",
                "tool_error",
                "refusal",
                "think",
                "compact"
            ],
        }]
    );
    assert_eq!(r.think_agent.as_deref(), Some("claude"));
}

#[test]
fn the_json_has_the_documented_fields() {
    let mut w = World::new();
    w.steady_days_worse_evenings(1000);
    let j = w.report("").json();
    // the facts are sentences, the first one the average over the whole window
    assert!(
        j["facts"][0]
            .as_str()
            .is_some_and(|f| f.starts_with("You correct about 1 in ")),
        "{}",
        j["facts"]
    );
    let keys = |v: &serde_json::Value| {
        let mut k: Vec<String> = v.as_object().unwrap().keys().cloned().collect();
        k.sort();
        k
    };
    assert_eq!(
        keys(&j),
        [
            "agents",
            "bad",
            "corrections",
            "enabled",
            "facts",
            "from",
            "hints",
            "hours",
            "idle",
            "judging",
            "judging_reason",
            "llm",
            "now",
            "pending",
            "prompts",
            "since_break",
            "think_agent",
            "to",
            "tool_agent",
            "verdict"
        ]
    );
    assert_eq!(
        keys(&j["hours"][0]),
        [
            "corrections",
            "h",
            "interrupts",
            "prompts",
            "think",
            "think_n",
            "tool_calls",
            "tool_errors"
        ]
    );
    assert_eq!(
        keys(&j["verdict"]),
        [
            "kind",
            "text",
            "think_ratio",
            "tool_error_ratio",
            "you_n",
            "you_ratio"
        ]
    );
    assert_eq!(keys(&j["now"]), ["hint", "in_bad", "since_break_min"]);
    assert!(j["now"]["hint"].is_null());
    assert_eq!(j["verdict"]["kind"], "you");
    assert_eq!(
        j["bad"][0],
        serde_json::json!({"from_h": 19, "to_h": 21, "label": "evening"})
    );
    assert_eq!(
        keys(&j["agents"][0]),
        [
            "agent",
            "corrections",
            "prompts",
            "signals",
            "think",
            "think_note",
            "think_ratio",
            "think_unit",
            "tool_error_note",
            "tool_error_ratio"
        ]
    );
    assert_eq!(j["judging"], "on");
    assert!(j["judging_reason"].is_null());
    assert_eq!(
        keys(&j["since_break"][0]),
        ["band", "corrections", "prompts"]
    );
    // every field is documented for readers of the API and typed for the face
    let docs = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/docs/api.md"));
    let types = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/face/src/api/types.ts"
    ));
    let word = |text: &str, key: &str| {
        let is_word = |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric() || c == '_');
        text.match_indices(key).any(|(i, _)| {
            !is_word(text[..i].chars().next_back())
                && !is_word(text[i + key.len()..].chars().next())
        })
    };
    for key in keys(&j).into_iter().chain(keys(&j["hours"][0])) {
        assert!(word(docs, &key), "{key} is not in docs/api.md");
        assert!(word(types, &key), "{key} is not in types.ts");
    }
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
