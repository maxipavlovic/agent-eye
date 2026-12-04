//! Which files of a memory store sessions opened, from the transcripts of the last 30 days. The
//! adapter reads one transcript (`Agent::memory_opens`); this module reads them all, the main
//! transcripts and the sub-agents' (whose opens count for their session), and keeps the answer so
//! the next look reads only what changed.
//!
//! The answer is kept in `meta` (`memory_opens:<agent>`) as one list: the store, the file, a
//! short hash of the session and the time of its last open. No session id, path or text is in it.
//! A transcript that changed since the last read is read again whole and its opens are merged by
//! the same key, so reading a file twice adds nothing.
//!
//! Memory is global, so every session counts, whatever the board's lists leave out: a session in
//! an excluded folder, a temporary one, a hidden one or one a script started opened the file as
//! much as any other. Nothing here goes through the `session` table.

use super::WINDOW_DAYS;
use crate::agents::{Agent, MemoryStore};
use crate::db::Db;
use anyhow::Result;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet, HashMap};

const DAY_MS: i64 = 86_400_000;
/// A transcript written this close to the start of a read is read again by the next one.
const SLACK_MS: i64 = 60_000;

fn key(agent: &str) -> String {
    format!("memory_opens:{agent}")
}

/// How one file was used in the window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FileUse {
    /// Sessions that opened it.
    pub sessions: i64,
    /// The last time one did, Unix ms.
    pub last: i64,
}

/// What the transcripts said, as it is kept.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Opens {
    /// Transcripts that last changed before this were read to the end (Unix ms).
    to: i64,
    /// The oldest of the agent's transcripts (by the time it last changed), which is how far back
    /// the opens can be seen. Zero when the agent had none.
    since: i64,
    /// The stores these opens were read for.
    stores: BTreeSet<String>,
    /// `(store, file, session hash, last open)`.
    opens: Vec<(String, String, String, i64)>,
}

impl Opens {
    /// What was kept for the agent; None when nothing was read yet.
    pub fn load(db: &Db, agent: &str) -> Option<Opens> {
        let text = db.meta_get(&key(agent)).ok().flatten()?;
        serde_json::from_str(&text).ok()
    }

    fn save(&self, db: &Db, agent: &str) -> Result<()> {
        db.meta_set(&key(agent), &serde_json::to_string(self)?)
    }

    /// Was this store part of the last read?
    pub fn has(&self, store: &str) -> bool {
        self.stores.contains(store)
    }

    /// How many days back the opens can be seen, at most the window: the agent's oldest transcript
    /// says how far its history goes, and a new install has less than 30 days of it.
    pub fn covered_days(&self, now: i64) -> i64 {
        if self.since == 0 {
            return 0;
        }
        ((now - self.since) / DAY_MS).clamp(0, WINDOW_DAYS)
    }

    /// The use of each file of the store in the window ending `now`.
    pub fn uses(&self, store: &str, now: i64) -> HashMap<String, FileUse> {
        let cutoff = now - WINDOW_DAYS * DAY_MS;
        let mut sessions: HashMap<&str, (BTreeSet<&str>, i64)> = HashMap::new();
        for (s, file, who, ts) in &self.opens {
            if s != store || *ts < cutoff {
                continue;
            }
            let e = sessions.entry(file).or_default();
            e.0.insert(who);
            e.1 = e.1.max(*ts);
        }
        sessions
            .into_iter()
            .map(|(f, (who, last))| {
                (
                    f.to_string(),
                    FileUse {
                        sessions: who.len() as i64,
                        last,
                    },
                )
            })
            .collect()
    }
}

/// A short stand-in for a session: enough to tell sessions apart, nothing to find one by.
fn hash(agent: &str, session: &str) -> String {
    let d = Sha256::digest(format!("{agent}\n{session}"));
    d.iter().take(6).map(|b| format!("{b:02x}")).collect()
}

/// Read what changed since the last read, merge it into what was kept, keep that and return it.
/// Only the stores the adapter can see opens of (`MemoryStore::opens`) are asked. A transcript that
/// cannot be read is left for the next time.
pub fn refresh(db: &Db, agent: &dyn Agent, stores: &[MemoryStore], now: i64) -> Result<Opens> {
    let seen: Vec<MemoryStore> = stores.iter().filter(|s| s.opens).cloned().collect();
    let names: BTreeSet<String> = seen.iter().map(|s| s.store.clone()).collect();
    let mut cache = Opens::load(db, agent.id()).unwrap_or_default();
    let cutoff = now - WINDOW_DAYS * DAY_MS;
    // a store that was not read before needs the whole window
    let from = if names.is_subset(&cache.stores) {
        cache.to.max(cutoff)
    } else {
        cutoff
    };
    let mut merged: BTreeMap<(String, String, String), i64> = cache
        .opens
        .drain(..)
        .filter(|(s, _, _, ts)| names.contains(s) && *ts >= cutoff)
        .map(|(s, f, who, ts)| ((s, f, who), ts))
        .collect();
    let listing = agent.transcripts();
    cache.since = listing
        .files
        .iter()
        .map(|t| t.stamp.mtime)
        .min()
        .unwrap_or(0);
    if !seen.is_empty() {
        for t in listing.files.iter().filter(|t| t.stamp.mtime >= from) {
            let who = hash(agent.id(), &t.session_id);
            let mut files = vec![t.path.clone()];
            files.extend(
                agent
                    .subagents(t)
                    .transcripts
                    .into_iter()
                    .filter(|s| s.stamp.mtime >= from)
                    .map(|s| s.path),
            );
            for path in files {
                for o in agent.memory_opens(&path, &seen).unwrap_or_default() {
                    let Some(store) = seen.get(o.store) else {
                        continue;
                    };
                    let e = merged
                        .entry((store.store.clone(), o.file, who.clone()))
                        .or_default();
                    *e = (*e).max(o.ts);
                }
            }
        }
    }
    cache.opens = merged
        .into_iter()
        .filter(|(_, ts)| *ts >= cutoff)
        .map(|((s, f, who), ts)| (s, f, who, ts))
        .collect();
    cache.stores = names;
    cache.to = now - SLACK_MS;
    cache.save(db, agent.id())?;
    Ok(cache)
}

#[cfg(test)]
mod tests;
