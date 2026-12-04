use super::*;
use crate::agents::claude::Claude;
use crate::clock::verdict::Kind;
use crate::db::Db;
use crate::util::DAY_MS;
use std::sync::Arc;

mod hint;
mod seeded;
mod shape;
mod verdict;

const H: i64 = 3_600_000;

/// 2026-11-10 00:00 UTC.
const D0: i64 = 20_767 * DAY_MS;

/// Three weeks on, at 19:30, so a four-week window holds all of the days seeded.
const NOW: i64 = D0 + 21 * DAY_MS + 19 * H + 30 * 60_000;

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
            let ts = D0 + (self.n % 20) * DAY_MS + h * H + i * 1000;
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
