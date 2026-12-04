//! How fast an index grows, from one reading a day (`memory_day`), and when that reaches the limit.
//! The daemon writes today's reading whenever it looks at a store; `eye memory` does too.
//!
//! The pace is a least-squares line through the readings of the last 14 days. When the index was
//! trimmed in those days (it shrank by 5% or more from one reading to the next), only the readings
//! from the trim on count, since growth before it says nothing about growth after it. With fewer
//! than 7 readings there is no pace, and the report says how many it has.

use super::{TREND_DAYS, TREND_MIN_DAYS};
use crate::agents::MemoryLimit;
use crate::db::Db;
use anyhow::Result;
use rusqlite::params;

const DAY_MS: i64 = 86_400_000;
/// A reading this much smaller than the one before is a trim, in percent.
const TRIM_PERCENT: i64 = 5;

/// One day's reading of a store's index.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reading {
    /// `YYYY-MM-DD`.
    pub day: String,
    pub lines: i64,
    pub bytes: i64,
}

/// What the readings say about growth.
#[derive(Debug, Clone, PartialEq)]
pub enum Trend {
    /// Fewer readings than a pace needs (since the last trim); how many there are.
    TooShort { days: usize },
    /// The index did not grow over this many days of readings.
    Flat { days: usize },
    /// It grows by this many bytes a day.
    Growing {
        days: usize,
        bytes_per_day: f64,
        /// Weeks until the first limit is reached at this pace; None where the agent names none.
        weeks_left: Option<f64>,
    },
}

/// Store today's reading, replacing an earlier one of the same day.
pub fn record(
    db: &Db,
    day: &str,
    (agent, store): (&str, &str),
    (lines, bytes, files): (i64, i64, i64),
) -> Result<()> {
    db.conn.execute(
        "INSERT OR REPLACE INTO memory_day(day, agent, store, lines, bytes, files) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![day, agent, store, lines, bytes, files],
    )?;
    Ok(())
}

/// The readings of a store from `from` (a day) on, oldest first.
pub fn readings(db: &Db, agent: &str, store: &str, from: &str) -> Result<Vec<Reading>> {
    let mut st = db.conn.prepare(
        "SELECT day, lines, bytes FROM memory_day WHERE agent=?1 AND store=?2 AND day>=?3 ORDER BY day",
    )?;
    let rows = st.query_map(params![agent, store, from], |r| {
        Ok(Reading {
            day: r.get(0)?,
            lines: r.get(1)?,
            bytes: r.get(2)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// The first day of the readings the pace is worked out from, as of `now` (local day names come
/// from `day_of`).
pub fn window_start(now: i64, day_of: &dyn Fn(i64) -> String) -> String {
    day_of(now - (TREND_DAYS - 1) * DAY_MS)
}

/// A day name as a number of days since 1970-01-01.
fn day_number(day: &str) -> Option<i64> {
    let d: jiff::civil::Date = day.parse().ok()?;
    let epoch = jiff::civil::date(1970, 1, 1);
    Some(i64::from(d.since(epoch).ok()?.get_days()))
}

/// The slope of the least-squares line through `(x, y)`.
fn slope(points: &[(f64, f64)]) -> f64 {
    let n = points.len() as f64;
    let (mx, my) = (
        points.iter().map(|p| p.0).sum::<f64>() / n,
        points.iter().map(|p| p.1).sum::<f64>() / n,
    );
    let var: f64 = points.iter().map(|p| (p.0 - mx).powi(2)).sum();
    if var == 0.0 {
        return 0.0;
    }
    points.iter().map(|p| (p.0 - mx) * (p.1 - my)).sum::<f64>() / var
}

/// The pace of growth from the readings (oldest first, already within the window) and the weeks
/// left against `limit`.
pub fn trend(readings: &[Reading], limit: Option<MemoryLimit>) -> Trend {
    let trimmed = readings
        .windows(2)
        .rposition(|w| w[1].bytes * 100 < w[0].bytes * (100 - TRIM_PERCENT))
        .map_or(0, |i| i + 1);
    let run = &readings[trimmed..];
    let numbered: Vec<(f64, &Reading)> = run
        .iter()
        .filter_map(|r| Some((day_number(&r.day)? as f64, r)))
        .collect();
    if numbered.len() < TREND_MIN_DAYS {
        return Trend::TooShort {
            days: numbered.len(),
        };
    }
    let by = |f: fn(&Reading) -> i64| -> f64 {
        slope(
            &numbered
                .iter()
                .map(|(x, r)| (*x, f(r) as f64))
                .collect::<Vec<_>>(),
        )
    };
    let (per_day, lines_per_day) = (by(|r| r.bytes), by(|r| r.lines));
    if per_day <= 0.0 && lines_per_day <= 0.0 {
        return Trend::Flat {
            days: numbered.len(),
        };
    }
    let last = numbered
        .last()
        .map(|(_, r)| *r)
        .expect("at least 7 readings");
    let weeks_left = limit.map(|lim| {
        let left = |room: i64, pace: f64| (pace > 0.0).then(|| room.max(0) as f64 / pace / 7.0);
        [
            left(lim.bytes - last.bytes, per_day),
            left(lim.lines - last.lines, lines_per_day),
        ]
        .into_iter()
        .flatten()
        .fold(f64::INFINITY, f64::min)
    });
    Trend::Growing {
        days: numbered.len(),
        bytes_per_day: per_day.max(0.0),
        weeks_left: weeks_left.filter(|w| w.is_finite()),
    }
}

#[cfg(test)]
mod tests;
