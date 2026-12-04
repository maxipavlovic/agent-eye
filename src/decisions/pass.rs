//! The decisions pass: once a night, read what the sessions that grew since the last read have said
//! and keep the decisions and the questions still open (`items`). It runs in the daemon's nightly
//! round beside the corrections pass, with the agent and model of `[summary]` when that pair passed
//! the check (`models`).
//!
//! A session is read whole the first time. After that only what is new is read, with the items
//! kept so far, so a long session costs once and its later days cost their own length. The marker
//! `decision_state` says how many messages were taken; reading in any number of steps gives the
//! items one read of the whole would. A night reads at most [`NIGHTLY_SESSIONS`] sessions and
//! [`NIGHTLY_CHARS`] characters, newest first; what does not fit waits for the next night, and a
//! session longer than one call is read a part a night.

use super::convo::{self, Turn, Who};
use super::items::{self, Answer, Dates, Marker};
use super::models::{self, Run};
use super::prompt;
use crate::agents::{Agents, HeadlessRequest};
use crate::archive;
use crate::clock::report::MAX_WEEKS;
use crate::clock::signals::left_out;
use crate::config::Config;
use crate::db::Db;
use crate::model::Session;
use crate::paths::Paths;
use crate::summarize::mask_secrets;
use anyhow::{Context, Result};
use std::time::Duration;

/// Most sessions read in one night.
pub const NIGHTLY_SESSIONS: usize = 30;
/// Most characters of conversation sent in one night (about 750,000 tokens).
pub const NIGHTLY_CHARS: usize = 3_000_000;
/// Most characters of conversation sent in one call: a longer session is read in parts, a night
/// each.
pub const CALL_CHARS: usize = 450_000;
const TIMEOUT: Duration = Duration::from_secs(20 * 60);
const DAY_MS: i64 = 86_400_000;

/// What a pass did.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Outcome {
    /// Sessions a model read something of.
    pub read: usize,
    /// Rows written: items found, and items whose status changed.
    pub written: usize,
    /// Sessions that grew and were not read tonight: the night's budget was spent.
    pub waiting: usize,
    /// Sessions whose read did not work out (no transcript, an answer that was not one).
    pub failed: usize,
    /// Why the pass did not run (the pair is not one that reads sessions) or stopped early (the
    /// agent is missing, a plan limit was hit).
    pub stopped: Option<String>,
}

/// What came of one session.
enum Step {
    /// A model read this many characters and these rows were written.
    Read {
        chars: usize,
        written: usize,
    },
    /// Nothing new to read.
    Unchanged,
    /// It does not fit in what is left of the night.
    Waits,
    Failed(String),
    /// The agent could not be asked: the pass stops.
    Stop(String),
}

/// Run one pass. `say` gets a short line after each session a model read.
pub fn run(
    db: &Db,
    paths: &Paths,
    cfg: &Config,
    agents: &Agents,
    now: i64,
    say: &mut dyn FnMut(&str),
) -> Result<Outcome> {
    let ask = match models::gate(cfg, agents) {
        Ok(run) => run,
        Err(why) => {
            return Ok(Outcome {
                stopped: Some(why),
                ..Outcome::default()
            })
        }
    };
    let candidates = candidates(db, cfg, agents, now)?;
    let work = paths.home.join("work");
    std::fs::create_dir_all(&work).with_context(|| format!("creating {}", work.display()))?;
    let mut out = Outcome::default();
    let mut used = 0;
    for s in candidates {
        if out.read >= NIGHTLY_SESSIONS {
            out.waiting += 1;
            continue;
        }
        match read_session(db, paths, agents, &ask, &work, &s, used, now) {
            Ok(Step::Read { chars, written }) => {
                used += chars;
                out.read += 1;
                out.written += written;
                say(&format!(
                    "read {} of {}, {written} items stored",
                    crate::util::short_id(&s.id),
                    out.read + out.waiting
                ));
            }
            Ok(Step::Unchanged) => {}
            Ok(Step::Waits) => out.waiting += 1,
            Ok(Step::Failed(why)) => {
                out.failed += 1;
                say(&format!("{}: {why}", crate::util::short_id(&s.id)));
            }
            Ok(Step::Stop(why)) => {
                out.stopped = Some(why);
                out.waiting += 1;
                break;
            }
            Err(e) => {
                out.failed += 1;
                say(&format!("{}: {e:#}", crate::util::short_id(&s.id)));
            }
        }
    }
    Ok(out)
}

/// The sessions that grew since they were last read, newest first: those of an agent that is on,
/// with a transcript or a copy, not busy and quiet for `[summary] quiet_minutes`, active in the
/// last [`MAX_WEEKS`] weeks. Left out: a folder `[exclude]` keeps out (and temp folders), hidden
/// sessions, and those a program started (a script, the night shift, `[board] quiet`), whose
/// words are not yours.
fn candidates(db: &Db, cfg: &Config, agents: &Agents, now: i64) -> Result<Vec<Session>> {
    let hidden = crate::hide::hidden_ids(db, cfg)?;
    let not_yours = left_out(cfg);
    let mut st = db.conn.prepare(
        "SELECT s.id FROM session s LEFT JOIN decision_state d ON d.session_id=s.id
         WHERE s.transcript_state IN ('present','archived') AND s.kind IS NOT 'history_only'
           AND s.live_status IS NOT 'busy'
           AND s.last_activity_at >= ?1 AND ?2 - s.last_activity_at >= ?3
           AND (d.session_id IS NULL OR s.last_activity_at > d.at)
         ORDER BY s.last_activity_at DESC",
    )?;
    let quiet_ms = i64::from(cfg.summary.quiet_minutes) * 60_000;
    let ids: Vec<String> = st
        .query_map(
            rusqlite::params![now - MAX_WEEKS * 7 * DAY_MS, now, quiet_ms],
            |r| r.get(0),
        )?
        .collect::<rusqlite::Result<_>>()?;
    let mut out = vec![];
    for id in ids {
        let Some(s) = db.session_by_id(&id)? else {
            continue;
        };
        let left_out = hidden.contains(&s.id)
            || s.cwd.as_deref().is_some_and(|c| cfg.is_excluded(c))
            || s.origin.as_deref().is_some_and(|o| not_yours.contains(&o))
            || agents.of_session(&s).is_none();
        if !left_out {
            out.push(s);
        }
    }
    Ok(out)
}

/// The turns from `start` that one call takes: as many as fit in [`CALL_CHARS`], and at least one.
fn part(turns: &[Turn], start: usize) -> usize {
    let mut chars = 0;
    for (n, t) in turns[start..].iter().enumerate() {
        chars += convo::len_of(start + n, t);
        if chars > CALL_CHARS && n > 0 {
            return start + n;
        }
    }
    turns.len()
}

/// The words of a text as a quote is looked for in it: lower case, one space between words.
fn words(s: &str) -> String {
    s.to_lowercase()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

#[allow(clippy::too_many_arguments)]
fn read_session(
    db: &Db,
    paths: &Paths,
    agents: &Agents,
    ask: &Run,
    work: &std::path::Path,
    s: &Session,
    used: usize,
    now: i64,
) -> Result<Step> {
    let Some(agent) = agents.of_session(s) else {
        return Ok(Step::Unchanged);
    };
    let copy = match archive::readable(s, paths, agent.as_ref()) {
        Ok(c) => c,
        Err(e) => return Ok(Step::Failed(format!("{e:#}"))),
    };
    let messages = agent.read_conversation(&copy.path)?;
    // the agent's multiple-choice questions are a bonus: a transcript that gives none is read without
    let asked = agent.asked(&copy.path).unwrap_or_default();
    drop(copy);
    let turns = convo::conversation(&messages, &asked);
    let stored = items::of_session(&db.conn, &s.id)?;
    let last_activity = s.last_activity_at.unwrap_or(0);
    let marker = items::marker(&db.conn, &s.id)?;
    // a conversation that got shorter than what was read (rewritten, compacted) is read again whole
    let start = marker.map_or(0, |m| {
        if turns.len() < m.messages {
            0
        } else {
            m.messages
        }
    });
    if start >= turns.len() {
        let messages = turns.len();
        items::set_marker(
            &db.conn,
            &s.id,
            Marker {
                messages,
                at: last_activity,
            },
        )?;
        return Ok(Step::Unchanged);
    }
    let end = part(&turns, start);
    let chars: usize = (start..end).map(|i| convo::len_of(i, &turns[i])).sum();
    if used > 0 && used + chars > NIGHTLY_CHARS {
        return Ok(Step::Waits);
    }
    let read = &turns[start..end];
    let before = (start > 0).then(|| items::previous(&stored));
    let title = mask_secrets(&crate::pick::session_title(s));
    let input = prompt::input(&title, before.as_ref(), read, start);
    let schema = prompt::schema();
    let reply = match ask.agent.ask(&HeadlessRequest {
        model: &ask.model,
        effort: ask.effort,
        system: prompt::SYSTEM,
        input: &input,
        schema: &schema,
        work_dir: work,
        timeout: TIMEOUT,
    }) {
        Ok(r) => r,
        Err(e) => return Ok(Step::Stop(format!("{e:#}"))),
    };
    let answer = match Answer::parse(&reply.output) {
        Ok(a) => a,
        Err(e) => return Ok(Step::Failed(format!("{e:#}"))),
    };
    let as_of = read.iter().rev().find_map(|t| t.ts).unwrap_or(now);
    let said_at = |quote: &str| {
        let quote = words(quote);
        (!quote.is_empty())
            .then(|| {
                read.iter()
                    .filter(|t| t.who == Who::User)
                    .find(|t| words(&t.text).contains(&quote))
                    .and_then(|t| t.ts)
            })
            .flatten()
    };
    let rows = items::merge(
        &stored,
        &answer,
        &Dates {
            said_at: &said_at,
            as_of,
        },
    );
    let tx = db.conn.unchecked_transaction()?;
    items::put(&tx, &s.id, &rows)?;
    items::set_marker(
        &tx,
        &s.id,
        Marker {
            messages: end,
            // while a part waits, the session stays due
            at: if end == turns.len() { last_activity } else { 0 },
        },
    )?;
    tx.commit()?;
    Ok(Step::Read {
        chars,
        written: rows.len(),
    })
}

#[cfg(test)]
mod tests;
