//! What the daemon does for the clock: sample the idle time once a minute while `[clock] idle` is
//! on, and run the nightly round once a night, in the night window when the night shift is on and
//! from 04:00 otherwise. The round is the corrections pass and, beside it, the decisions pass
//! (`crate::decisions::pass`), each with its own switches. A night is tried once: a pass that
//! fails (the agent is missing, the plan limit is hit) is not repeated until the next night. A
//! round does not start while you are at work (it spends plan quota next to your live session); it
//! stays due and starts when you stop. The settings are read again for every pass and sample, so a
//! change on the board counts at once.

use super::idle::{Sampler, SENSOR_KEY};
use super::pass;
use crate::agents;
use crate::config::Config;
use crate::config_clock::ClockCfg;
use crate::daemon::log;
use crate::db::{meta_set, Db};
use crate::decisions;
use crate::night::clock::{in_window, local_date, night_of, OffsetFn, Window};
use crate::paths::Paths;
use crate::platform::idle::{idle_ms, RealSys};
use crate::quiet::Quiet;
use crate::util::now_ms;
use rusqlite::Connection;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

/// `meta` key holding the night the pass last started for.
const DONE_KEY: &str = "clock_detect_night";
const IDLE_EVERY: Duration = Duration::from_secs(60);
const DUE_EVERY: Duration = Duration::from_secs(60);
/// You are at work when you sent a prompt or an agent did anything (a reply, a tool call) this
/// recently, so a long run you started counts while it works...
const BUSY_TURN_MS: i64 = 10 * 60_000;
/// ...or, with the idle sensor on, had input this recently.
const BUSY_IDLE_MS: i64 = 2 * 60_000;
/// Without the night shift, the pass runs from this local hour on.
const START_HOUR: usize = 4;

/// The night the round is due for now, or None. `done` is the night it last started for. It is
/// due when either pass has work to do with the settings: corrections are judged, or the pair
/// that writes summaries reads sessions for decisions.
pub fn due(cfg: &Config, now: i64, done: Option<&str>, off: OffsetFn) -> Option<String> {
    if !ClockCfg::llm_on(cfg) && !decisions::models::wanted(cfg) {
        return None;
    }
    let night = if cfg.night.enabled {
        let w = Window::parse(&cfg.night.window).unwrap_or_default();
        in_window(&w, now, off).then(|| night_of(&w, now, off))?
    } else {
        (super::bands::local_hour(now, off) >= START_HOUR).then(|| local_date(now, off))?
    };
    (done != Some(night.as_str())).then_some(night)
}

/// Is the user at work: any turn event (a prompt, an agent's reply or tool call) in the last ten
/// minutes, but for those of a session `[board] quiet` keeps quiet (a program's), or (`idle` is how
/// long the machine has been idle, when the sensor is on) input in the last two.
pub fn user_busy(conn: &Connection, cfg: &Config, now: i64, idle: Option<i64>) -> bool {
    let quiet = Quiet::of(cfg);
    let working = conn
        .prepare(
            "SELECT DISTINCT s.origin FROM turn t LEFT JOIN session s ON s.id=t.session_id
             WHERE t.ts>=?1",
        )
        .and_then(|mut st| {
            st.query_map([now - BUSY_TURN_MS], |r| r.get::<_, Option<String>>(0))?
                .collect::<rusqlite::Result<Vec<_>>>()
        })
        .is_ok_and(|origins| origins.iter().any(|o| !quiet.holds(o.as_deref())));
    working || idle.is_some_and(|ms| ms < BUSY_IDLE_MS)
}

/// The clock's part of the daemon's loop.
pub struct Clock {
    sampler: Sampler,
    last_idle: Option<Instant>,
    last_due: Option<Instant>,
    busy: Arc<AtomicBool>,
    /// The last idle reading and when it was taken.
    reading: Option<(Instant, i64)>,
    /// What was last noted for `eye doctor` (see `SENSOR_KEY`).
    noted: Option<bool>,
}

impl Clock {
    pub fn new() -> Clock {
        Clock {
            sampler: Sampler::default(),
            last_idle: None,
            last_due: None,
            busy: Arc::new(AtomicBool::new(false)),
            reading: None,
            noted: None,
        }
    }

    /// Called every tick; does something at most once a minute. `cfg` is what the daemon started
    /// with: the file is read again before anything is done.
    pub fn tick(&mut self, db: &Db, paths: &Paths, cfg: &Config) {
        let every = |last: Option<Instant>, d: Duration| last.is_none_or(|t| t.elapsed() >= d);
        let (idle_due, pass_due) = (
            every(self.last_idle, IDLE_EVERY),
            every(self.last_due, DUE_EVERY),
        );
        if !idle_due && !pass_due {
            return;
        }
        let cfg = cfg.fresh(&paths.config_path());
        if idle_due {
            self.last_idle = Some(Instant::now());
            self.sample(db, paths, &cfg);
        }
        if pass_due {
            self.last_due = Some(Instant::now());
            self.start_pass(db, paths, &cfg);
        }
    }

    /// One idle sample, when the sensor is on; notes for `eye doctor` whether the daemon can read it.
    fn sample(&mut self, db: &Db, paths: &Paths, cfg: &Config) {
        self.reading = None;
        if !cfg.clock.enabled || !cfg.clock.idle {
            return;
        }
        let reading = idle_ms(&RealSys);
        if self.noted != Some(reading.is_some()) {
            let note = if reading.is_some() { "ok" } else { "none" };
            if db.meta_set(SENSOR_KEY, note).is_ok() {
                self.noted = Some(reading.is_some());
            }
        }
        let Some(ms) = reading else { return };
        self.reading = Some((Instant::now(), ms));
        if let Err(e) = self.sampler.sample(&db.conn, now_ms(), ms) {
            log(paths, &format!("idle sample: {e:#}"));
        }
    }

    fn start_pass(&self, db: &Db, paths: &Paths, cfg: &Config) {
        let done = db.meta_get(DONE_KEY).ok().flatten();
        let now = now_ms();
        let Some(night) = due(
            cfg,
            now,
            done.as_deref(),
            &crate::worked::summary::local_offset_ms,
        ) else {
            return;
        };
        // the night stays due: it is not marked done, so the next minute asks again
        let idle = self
            .reading
            .map(|(at, ms)| ms + at.elapsed().as_millis() as i64);
        if user_busy(&db.conn, cfg, now, idle) {
            return;
        }
        if self.busy.swap(true, Ordering::SeqCst) {
            return;
        }
        let _ = meta_set(&db.conn, DONE_KEY, &night);
        let (paths, cfg, busy) = (paths.clone(), cfg.clone(), self.busy.clone());
        std::thread::spawn(move || {
            round(&paths, &cfg);
            busy.store(false, Ordering::SeqCst);
        });
    }
}

impl Default for Clock {
    fn default() -> Self {
        Self::new()
    }
}

/// The nightly round: the corrections pass, then the decisions pass. Failures and what each did go
/// to the log.
pub fn round(paths: &Paths, cfg: &Config) {
    if ClockCfg::llm_on(cfg) {
        corrections(paths, cfg);
    }
    decisions_pass(paths, cfg);
}

fn decisions_pass(paths: &Paths, cfg: &Config) {
    let r = Db::open(&paths.db_path()).and_then(|db| {
        decisions::pass::run(&db, paths, cfg, &agents::enabled(cfg), now_ms(), &mut |l| {
            log(paths, &format!("decisions: {l}"))
        })
    });
    match r {
        // a pair that does not read sessions is the usual state, and nothing to report; nor is a
        // night whose sessions had nothing new
        Ok(o) if o.read + o.failed + o.waiting == 0 => {}
        Ok(o) => log(
            paths,
            &format!(
                "decisions: {} sessions read, {} items stored, {} waiting, {} failed, {} with nothing new{}",
                o.read,
                o.written,
                o.waiting,
                o.failed,
                o.unchanged,
                o.stopped
                    .map(|s| format!(", stopped: {s}"))
                    .unwrap_or_default()
            ),
        ),
        Err(e) => log(paths, &format!("decisions: {e:#}")),
    }
}

/// One corrections pass.
fn corrections(paths: &Paths, cfg: &Config) {
    let r = Db::open(&paths.db_path()).and_then(|db| {
        pass::run(&db, paths, cfg, &agents::enabled(cfg), now_ms(), &mut |l| {
            log(paths, &format!("corrections: {l}"))
        })
    });
    match r {
        Ok(o) => log(
            paths,
            &format!(
                "corrections: {} judged, {} corrections, {} pending{}",
                o.sent,
                o.corrections,
                o.pending,
                o.stopped
                    .map(|s| format!(", stopped: {s}"))
                    .unwrap_or_default()
            ),
        ),
        Err(e) => log(paths, &format!("corrections: {e:#}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::night::clock::test_ms;

    fn plus2(_: i64) -> i64 {
        2 * 3_600_000
    }
    fn at(day: &str, hm: &str) -> i64 {
        test_ms(day, hm, 2)
    }
    fn cfg(t: &str) -> Config {
        Config::parse(t).unwrap()
    }

    #[test]
    fn a_tick_follows_the_file_and_not_the_config_the_daemon_started_with() {
        let tmp = tempfile::tempdir().unwrap();
        let paths = Paths {
            home: tmp.path().to_path_buf(),
        };
        paths.ensure_home().unwrap();
        std::fs::write(paths.config_path(), "[clock]\nenabled = false\n").unwrap();
        let db = Db::open(&paths.db_path()).unwrap();
        let started = cfg("[clock]\nenabled = true\nidle = true\n");
        Clock::new().tick(&db, &paths, &started);
        // switched off since: no idle reading, so nothing noted for `eye doctor`
        assert_eq!(db.meta_get(SENSOR_KEY).unwrap(), None);
    }

    #[test]
    fn without_the_night_shift_it_is_due_from_four_in_the_morning_once_a_day() {
        let c = cfg("");
        assert_eq!(due(&c, at("2026-11-26", "03:59"), None, &plus2), None);
        assert_eq!(
            due(&c, at("2026-11-26", "04:00"), None, &plus2).as_deref(),
            Some("2026-11-26")
        );
        assert_eq!(
            due(&c, at("2026-11-26", "15:00"), None, &plus2).as_deref(),
            Some("2026-11-26")
        );
        assert_eq!(
            due(&c, at("2026-11-26", "15:00"), Some("2026-11-26"), &plus2),
            None
        );
        assert_eq!(
            due(&c, at("2026-11-27", "04:00"), Some("2026-11-26"), &plus2).as_deref(),
            Some("2026-11-27")
        );
    }

    #[test]
    fn with_the_night_shift_it_is_due_inside_its_window_once_a_night() {
        let c = cfg("[night]\nenabled = true\nwindow = \"23:00-05:00\"");
        assert_eq!(due(&c, at("2026-11-26", "22:59"), None, &plus2), None);
        assert_eq!(
            due(&c, at("2026-11-26", "23:30"), None, &plus2).as_deref(),
            Some("2026-11-26")
        );
        // after midnight it is the same night
        assert_eq!(
            due(&c, at("2026-11-27", "01:00"), Some("2026-11-26"), &plus2),
            None
        );
        assert_eq!(due(&c, at("2026-11-27", "05:00"), None, &plus2), None);
    }

    #[test]
    fn it_is_never_due_when_judging_is_off() {
        let now = at("2026-11-26", "10:00");
        assert_eq!(due(&cfg("[clock]\nllm = false"), now, None, &plus2), None);
        assert_eq!(
            due(&cfg("[clock]\nenabled = false"), now, None, &plus2),
            None
        );
        assert_eq!(
            due(&cfg("[summary]\nenabled = false"), now, None, &plus2),
            None
        );
    }

    #[test]
    fn the_decisions_pass_makes_the_night_due_with_or_without_the_corrections_check() {
        let now = at("2026-11-26", "10:00");
        let due = |t: &str| due(&cfg(t), now, None, &plus2).is_some();
        // a pair that passed: due, whatever the clock does
        let sonnet = "[summary]\nmodel = \"sonnet\"\n";
        assert!(due(sonnet));
        assert!(due(&format!("{sonnet}[clock]\nllm = false\n")));
        assert!(due(&format!("{sonnet}[clock]\nenabled = false\n")));
        // the cheap default: only the corrections check makes it due
        assert!(due(""));
        assert!(!due("[clock]\nllm = false\n"));
        assert!(!due("[clock]\nenabled = false\n"));
        // summaries off stops both
        assert!(!due("[summary]\nenabled = false\nmodel = \"sonnet\"\n"));
        // a model that has not passed is not enough
        assert!(!due("[summary]\nmodel = \"opus\"\n[clock]\nllm = false\n"));
    }

    fn db_with_prompt_at(ts: i64) -> crate::db::Db {
        let db = crate::db::Db::open_memory().unwrap();
        db.conn
            .execute("INSERT INTO session(id, agent) VALUES('s','claude')", [])
            .unwrap();
        db.conn
            .execute(
                "INSERT INTO turn(session_id, ts, kind, n) VALUES('s',?1,'prompt',5)",
                [ts],
            )
            .unwrap();
        db
    }

    #[test]
    fn an_agent_still_at_work_means_you_are_busy_after_your_prompt_is_old() {
        // a prompt 25 minutes ago, and the agent's last tool call 3 minutes ago
        let now = 100 * 60_000;
        let db = db_with_prompt_at(now - 25 * 60_000);
        assert!(!user_busy(&db.conn, &Config::default(), now, None));
        for (ts, kind) in [(now - 3 * 60_000, "tool"), (now - 60_000, "end")] {
            db.conn
                .execute(
                    "INSERT INTO turn(session_id, ts, kind, n) VALUES('s',?1,?2,0)",
                    rusqlite::params![ts, kind],
                )
                .unwrap();
            assert!(user_busy(&db.conn, &Config::default(), now, None), "{kind}");
            db.conn
                .execute("DELETE FROM turn WHERE kind=?1", [kind])
                .unwrap();
        }
    }

    #[test]
    fn a_session_kept_quiet_does_not_count_as_you_at_work() {
        let now = 100 * 60_000;
        let db = db_with_prompt_at(now - 60_000);
        db.conn
            .execute("UPDATE session SET origin='app' WHERE id='s'", [])
            .unwrap();
        let mut cfg = Config::default();
        assert!(user_busy(&db.conn, &cfg, now, None));
        cfg.board.quiet = vec!["app".into()];
        assert!(!user_busy(&db.conn, &cfg, now, None));
        // your own turn beside it still counts
        db.conn
            .execute("INSERT INTO session(id, agent) VALUES('mine','claude')", [])
            .unwrap();
        db.conn
            .execute(
                "INSERT INTO turn(session_id, ts, kind, n) VALUES('mine',?1,'prompt',5)",
                [now - 60_000],
            )
            .unwrap();
        assert!(user_busy(&db.conn, &cfg, now, None));
    }

    #[test]
    fn a_recent_prompt_or_recent_input_means_you_are_at_work() {
        let now = 100 * 60_000;
        let db = db_with_prompt_at(now - 9 * 60_000);
        assert!(user_busy(&db.conn, &Config::default(), now, None));
        let old = db_with_prompt_at(now - 11 * 60_000);
        assert!(!user_busy(&old.conn, &Config::default(), now, None));
        // the idle sensor: input a minute ago is work, ten minutes of quiet is not
        assert!(user_busy(&old.conn, &Config::default(), now, Some(60_000)));
        assert!(!user_busy(
            &old.conn,
            &Config::default(),
            now,
            Some(10 * 60_000)
        ));
        let empty = crate::db::Db::open_memory().unwrap();
        assert!(!user_busy(&empty.conn, &Config::default(), now, None));
    }
}
