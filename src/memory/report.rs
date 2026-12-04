//! The report over every store of every enabled agent, as `eye memory`, `GET /api/memory` and the
//! CARRIED table read it. Building it can also refresh what it stands on: read the transcripts that
//! changed (`opens`) and store today's reading of each index (`memory_day`); the daemon does that
//! every few minutes, and `eye memory` does it when it runs.

use super::health::{self, Health, Inputs};
use super::opens::{self, Opens};
use super::text::Say;
use super::trend;
use crate::agents::{Agent, Agents, MemoryStore};
use crate::config::Config;
use crate::db::Db;
use crate::paths::Paths;
use crate::usage::day_of;
use anyhow::Result;
use serde_json::{json, Value};

/// How to build the report.
#[derive(Debug, Clone, Copy, Default)]
pub struct Options {
    /// Read the transcripts that changed and store today's readings first. Without it the report
    /// stands on what was read and stored before, which is what a database that cannot be written
    /// gives.
    pub refresh: bool,
}

/// Every store, and the agents that keep none.
#[derive(Debug, Clone, PartialEq)]
pub struct Report {
    pub now: i64,
    pub stores: Vec<Health>,
    /// The agents with no memory found, by short name.
    pub none: Vec<String>,
}

impl Report {
    /// The JSON of the report.
    pub fn json(&self) -> Value {
        let offset = &crate::worked::summary::local_offset_ms;
        let say = Say {
            now: self.now,
            offset,
        };
        json!({
            "window_days": super::WINDOW_DAYS,
            "stores": self.stores.iter().map(|h| h.json(&say)).collect::<Vec<_>>(),
            "none": self.none,
            "text": self.none_line(),
        })
    }

    /// The sentence that says which agents keep no memory; None when every agent does.
    pub fn none_line(&self) -> Option<String> {
        let names = &self.none;
        match names.len() {
            0 => None,
            1 => Some(format!("No memory found for {}.", names[0])),
            n => Some(format!(
                "No memory found for {} and {}.",
                names[..n - 1].join(", "),
                names[n - 1]
            )),
        }
    }

    /// What `eye memory` prints: each store's title and findings, then the agents with none.
    pub fn lines(&self) -> Vec<String> {
        let offset = &crate::worked::summary::local_offset_ms;
        let say = Say {
            now: self.now,
            offset,
        };
        let mut out = vec![];
        for h in &self.stores {
            if !out.is_empty() {
                out.push(String::new());
            }
            out.push(h.title());
            out.extend(h.lines(&say).into_iter().map(|l| format!("  {l}")));
        }
        if let Some(l) = self.none_line() {
            if !out.is_empty() {
                out.push(String::new());
            }
            out.push(l);
        }
        out
    }
}

/// The readings of the store from the last days, oldest first.
fn readings(db: &Db, agent: &str, store: &str, now: i64) -> Result<Vec<trend::Reading>> {
    let offset = &crate::worked::summary::local_offset_ms;
    let from = trend::window_start(now, &|t| day_of(t, offset));
    trend::readings(db, agent, store, &from)
}

/// Measure one agent's stores.
fn agent_stores(
    db: &Db,
    agent: &dyn Agent,
    stores: &[MemoryStore],
    now: i64,
    refresh: bool,
) -> Result<Vec<Health>> {
    let writable = !db.is_read_only();
    let kept: Option<Opens> = if stores.iter().any(|s| s.opens) {
        if refresh && writable {
            Some(opens::refresh(db, agent, stores, now)?)
        } else {
            Opens::load(db, agent.id())
        }
    } else {
        None
    };
    let offset = &crate::worked::summary::local_offset_ms;
    let mut out = vec![];
    for s in stores {
        let before = readings(db, agent.id(), &s.store, now)?;
        let mut h = health::build(Inputs {
            agent: agent.id(),
            agent_name: agent.short_name(),
            store: s,
            opens: kept.as_ref(),
            readings: &before,
            now,
        });
        if refresh && writable {
            if let Some(l) = &h.loaded {
                trend::record(
                    db,
                    &day_of(now, offset),
                    (agent.id(), &s.store),
                    (l.lines, l.bytes, h.files),
                )?;
                h.trend = trend::trend(&readings(db, agent.id(), &s.store, now)?, s.limit);
            }
        }
        out.push(h);
    }
    Ok(out)
}

/// The report for the enabled agents as of `now`.
pub fn build(db: &Db, agents: &Agents, now: i64, opts: Options) -> Result<Report> {
    let mut stores = vec![];
    let mut none = vec![];
    for a in agents.iter() {
        let found = a.memory_stores();
        if found.is_empty() {
            none.push(a.short_name().to_string());
            continue;
        }
        stores.extend(agent_stores(db, a.as_ref(), &found, now, opts.refresh)?);
    }
    Ok(Report { now, stores, none })
}

/// One refresh for the daemon: the transcripts that changed and today's readings. The config is
/// read again by the caller, so a switch made since counts.
pub fn refresh_all(paths: &Paths, cfg: &Config) -> Result<usize> {
    let db = Db::open(&paths.db_path())?;
    let r = build(
        &db,
        &crate::agents::enabled(cfg),
        crate::util::now_ms(),
        Options { refresh: true },
    )?;
    Ok(r.stores.len())
}

#[cfg(test)]
mod tests;
