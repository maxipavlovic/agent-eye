//! The decisions pass: once a night, read what the sessions that grew since the last read have said
//! and keep the decisions and the questions still open (`items`). It runs in the daemon's nightly
//! round beside the corrections pass, with the agent and model of `[summary]` when that pair passed
//! the check (`models`).
//!
//! A session is read whole the first time. After that only what is new is read, with the items
//! kept so far, so a long session costs once and its later days cost their own length. A session
//! read whole again (its transcript was rewritten) is shown the items too, and keeps their keys. The marker
//! `decision_state` says how many turns were taken and how long the last of them was: the
//! conversation grows at its end, and its last turn grows too (an agent that goes on speaking
//! after a background task ends adds to the reply it had begun), so a turn that is longer now is
//! read again, from its start, as the next part. Reading in any number of steps gives the items
//! one read of the whole would. A night reads at most [`NIGHTLY_SESSIONS`] sessions and
//! [`NIGHTLY_CHARS`] characters, newest first, one at a time; what does not fit waits for the next
//! night, and a session longer than one call is read a part a night.
//!
//! `eye decisions --read` runs the same pass now with a [`Plan`] of its own: as many sessions as it
//! is asked for, [`READ_PARALLEL`] model calls at once. The calls run on threads; everything that
//! touches the database (what was stored, the marker) stays on the thread that called [`run_plan`],
//! so one writer stores the results one at a time, each as the night stores its own. A call that
//! cannot be made (the plan's limit, the agent missing) stops new calls; the ones in flight finish
//! and are stored. Only one pass runs at a time on a home (`lock`).

mod lock;

use super::convo::{self, Turn, Who};
use super::items::{self, Answer, Dates, Marker};
use super::models::{self, Run};
use super::{project_of, prompt};
use crate::agents::{Agents, HeadlessReply, HeadlessRequest};
use crate::archive;
use crate::config::Config;
use crate::db::Db;
use crate::gates::{self, Purpose};
use crate::model::Session;
use crate::paths::Paths;
use crate::summarize::mask_secrets;
use crate::util::DAY_MS;
use anyhow::{anyhow, Context, Result};
use serde_json::Value;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::Duration;

/// How far back a session may have been active to be read, in weeks. With [`NIGHTLY_SESSIONS`] it
/// bounds what switching the pass on costs: that many first reads a night until the backlog of
/// these weeks is read.
pub const LOOKBACK_WEEKS: i64 = 12;
/// Most sessions read in one night.
pub const NIGHTLY_SESSIONS: usize = 30;
/// Most characters of conversation sent in one night (about 750,000 tokens).
pub const NIGHTLY_CHARS: usize = 3_000_000;
/// Most characters of conversation sent in one call: a longer session is read in parts, a night
/// each.
pub const CALL_CHARS: usize = 450_000;
/// Model calls at once in a pass `eye decisions --read` runs. The night asks one at a time.
pub const READ_PARALLEL: usize = 4;
const TIMEOUT: Duration = Duration::from_secs(20 * 60);

/// How much of what waits `eye decisions --read` reads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Take {
    /// The newest this many sessions.
    First(usize),
    /// Every session that waits.
    All,
}

impl Take {
    /// `30`, `200` or `all`. A number under 1 is refused, with the reason.
    pub fn parse(s: &str) -> Result<Take, String> {
        let s = s.trim();
        if s.eq_ignore_ascii_case("all") {
            return Ok(Take::All);
        }
        match s.parse::<i64>() {
            Ok(n) if n >= 1 => Ok(Take::First(n as usize)),
            Ok(n) => Err(format!("{n} reads nothing: use a number from 1, or all")),
            Err(_) => Err("not a number from 1, or all".into()),
        }
    }
}

/// What one pass takes: how many sessions, how many characters, how many calls at once.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Plan {
    /// Most sessions sent to a model.
    pub sessions: usize,
    /// Most characters of conversation sent; none for no limit. The first session is always read,
    /// however long.
    pub chars: Option<usize>,
    /// Most model calls at once.
    pub parallel: usize,
}

impl Plan {
    /// A night: [`NIGHTLY_SESSIONS`] sessions and [`NIGHTLY_CHARS`] characters, one at a time.
    pub const NIGHT: Plan = Plan {
        sessions: NIGHTLY_SESSIONS,
        chars: Some(NIGHTLY_CHARS),
        parallel: 1,
    };

    /// `eye decisions --read`: [`READ_PARALLEL`] at a time, and for N sessions the night's
    /// characters scaled to N (3,000,000 for 30), for all of them no limit.
    pub fn now(take: Take) -> Plan {
        match take {
            Take::First(n) => Plan {
                sessions: n,
                chars: Some(NIGHTLY_CHARS.saturating_mul(n) / NIGHTLY_SESSIONS),
                parallel: READ_PARALLEL,
            },
            Take::All => Plan {
                sessions: usize::MAX,
                chars: None,
                parallel: READ_PARALLEL,
            },
        }
    }
}

/// What a pass did.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Outcome {
    /// Sessions a model read something of.
    pub read: usize,
    /// Rows written: items found, and items whose status changed.
    pub written: usize,
    /// Sessions with more to read: not read (the budget was spent, or the pass stopped), or read
    /// in part (a long one is read a part a pass).
    pub waiting: usize,
    /// Sessions whose read did not work out (no transcript, an answer that was not one).
    pub failed: usize,
    /// Sessions that wait but have no new words, since their last read or at all: marked read
    /// to their end, with no line and no model asked.
    pub unchanged: usize,
    /// Why the pass did not run (the pair is not one that reads sessions) or stopped early (the
    /// agent is missing, a plan limit was hit).
    pub stopped: Option<String>,
}

/// What a pass says as it goes.
#[derive(Debug)]
pub enum Progress<'a> {
    /// Before the first call: the sessions that wait, how many this pass sends to a model at most
    /// (newest first) and how many calls run at once.
    Start {
        waiting: usize,
        takes: usize,
        parallel: usize,
    },
    /// A session is done, `n` of the `of` this pass takes at most, counted as they finish. A
    /// session that failed before a model was asked (its transcript is gone) has no `n`: it is not
    /// one of them.
    Session {
        n: Option<usize>,
        of: usize,
        id: &'a str,
        project: &'a str,
        title: &'a str,
        /// The items stored, or why the read did not work out.
        items: Result<usize, &'a str>,
    },
}

/// What came of preparing one session.
enum Prepared {
    /// Nothing new to read.
    Unchanged,
    /// It does not fit in what is left of the budget.
    Waits,
    Failed(String),
    /// A model is to be asked.
    Call(Box<Call>),
}

/// A model call to make, and what is needed to store its answer.
struct Call {
    input: String,
    schema: Value,
    keep: Keep,
}

/// What a read of one session needs once the model has answered.
struct Keep {
    session: Session,
    /// The items stored before this read.
    stored: Vec<items::Item>,
    /// The turns this call reads.
    read: Vec<Turn>,
    /// Their length, as the budget counts it.
    chars: usize,
    /// The turns taken so far, this call's included, and how many there are in all.
    end: usize,
    turns: usize,
    last_chars: usize,
}

/// Run one night's pass. `say` gets a short line after each session a model read.
pub fn run(
    db: &Db,
    paths: &Paths,
    cfg: &Config,
    agents: &Agents,
    now: i64,
    say: &mut dyn FnMut(&str),
) -> Result<Outcome> {
    run_plan(db, paths, cfg, agents, now, Plan::NIGHT, &mut |p| {
        if let Progress::Session { id, items, .. } = p {
            say(&match items {
                Ok(n) => format!("read {id}, {n} items stored"),
                Err(why) => format!("{id}: {why}"),
            });
        }
    })
}

/// Run one pass as `plan` says. Fails when another pass is running on this home.
pub fn run_plan(
    db: &Db,
    paths: &Paths,
    cfg: &Config,
    agents: &Agents,
    now: i64,
    plan: Plan,
    say: &mut dyn FnMut(Progress),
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
    let _alone = lock::take(paths)?;
    let candidates = candidates(db, cfg, agents, now)?;
    // an agent that asks one question at a time whatever eye starts is started one at a time
    let parallel = match ask.agent.asks_at_once() {
        Some(most) => plan.parallel.min(most.max(1)),
        None => plan.parallel,
    };
    let work = paths.home.join("work");
    std::fs::create_dir_all(&work).with_context(|| format!("creating {}", work.display()))?;
    let night = Night {
        db,
        paths,
        agents,
        ask,
        work,
        now,
    };
    let takes = plan.sessions.min(candidates.len());
    if takes > 0 {
        say(Progress::Start {
            waiting: candidates.len(),
            takes,
            parallel: parallel.min(takes),
        });
    }
    let mut out = Outcome::default();
    // sessions sent to a model: each of them is a numbered line. One that failed before a call is
    // a line too, but takes no place: it costs no call, and the next night tries it again.
    let mut taken = 0;
    let mut said = 0;
    // characters sent, and in the calls still running
    let mut used = 0;
    let mut next = 0;
    let mut running: HashMap<usize, Keep> = HashMap::new();
    let (tx, rx) = mpsc::channel::<(usize, Result<HeadlessReply>)>();
    let mut finish = |s: &Session, called: bool, items: Result<usize, &str>| {
        said += usize::from(called);
        let (project, title) = (project_of(s).1, crate::pick::session_title(s));
        say(Progress::Session {
            n: called.then_some(said),
            of: takes,
            id: crate::util::short_id(&s.id),
            project: &project,
            title: &title,
            items,
        });
    };
    std::thread::scope(|scope| {
        loop {
            while out.stopped.is_none()
                && running.len() < parallel
                && taken < plan.sessions
                && next < candidates.len()
            {
                let n = next;
                next += 1;
                let s = &candidates[n];
                let prepared = night
                    .prepare(s, used, plan.chars)
                    .unwrap_or_else(|e| Prepared::Failed(format!("{e:#}")));
                match prepared {
                    Prepared::Unchanged => out.unchanged += 1,
                    Prepared::Waits => out.waiting += 1,
                    Prepared::Failed(why) => {
                        out.failed += 1;
                        finish(s, false, Err(&why));
                    }
                    Prepared::Call(call) => {
                        let Call {
                            input,
                            schema,
                            keep,
                        } = *call;
                        taken += 1;
                        used += keep.chars;
                        let (tx, ask, work) = (tx.clone(), &night.ask, &night.work);
                        scope.spawn(move || {
                            let _ = tx.send((n, ask_once(ask, work, &input, &schema)));
                        });
                        running.insert(n, keep);
                    }
                }
            }
            if running.is_empty() {
                break;
            }
            // a call that ended is stored here, on this thread, one at a time
            let Ok((n, reply)) = rx.recv() else { break };
            let Some(keep) = running.remove(&n) else {
                break;
            };
            match reply {
                Err(e) => {
                    // this session and everything not started wait; the calls running go on
                    used -= keep.chars;
                    out.waiting += 1;
                    out.stopped.get_or_insert(format!("{e:#}"));
                }
                Ok(reply) => match night.store(&keep, &reply) {
                    Ok(written) => {
                        out.read += 1;
                        out.written += written;
                        // a long session read in part is due again: the rest is still to read
                        out.waiting += usize::from(keep.end < keep.turns);
                        finish(&keep.session, true, Ok(written));
                    }
                    Err(e) => {
                        used -= keep.chars;
                        out.failed += 1;
                        finish(&keep.session, true, Err(&format!("{e:#}")));
                    }
                },
            }
        }
    });
    out.waiting += candidates.len() - next;
    Ok(out)
}

/// The sessions that grew since they were last read, newest first: those of an agent that is on,
/// with a transcript or a copy, not busy and quiet for `[summary] quiet_minutes`, active in the
/// last [`LOOKBACK_WEEKS`] weeks. Left out: what `gates::left_out` leaves out of your words (a folder
/// `[exclude]` keeps out, hidden sessions, those a program started and the sessions that tidied
/// memory).
fn candidates(db: &Db, cfg: &Config, agents: &Agents, now: i64) -> Result<Vec<Session>> {
    let left_out = gates::left_out(db, cfg, Purpose::Words)?;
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
            rusqlite::params![now - LOOKBACK_WEEKS * 7 * DAY_MS, now, quiet_ms],
            |r| r.get(0),
        )?
        .collect::<rusqlite::Result<_>>()?;
    let mut out = vec![];
    for id in ids {
        let Some(s) = db.session_by_id(&id)? else {
            continue;
        };
        if !left_out.contains(&s.id) && agents.of_session(&s).is_some() {
            out.push(s);
        }
    }
    Ok(out)
}

/// The turn a read goes on at, given what the last read took: the one after the last it took, or
/// that one itself when it is longer now (the agent went on speaking in it). A conversation that
/// got shorter than what was read, or whose last turn read got shorter (rewritten, compacted), is
/// read again whole. A marker with no length (an earlier build made it) trusts the turn count.
fn resume_at(turns: &[Turn], marker: Option<Marker>) -> usize {
    let Some(m) = marker.filter(|m| m.messages > 0 && turns.len() >= m.messages) else {
        return 0;
    };
    let last = turns[m.messages - 1].full;
    match last.cmp(&m.last_chars) {
        _ if m.last_chars == 0 => m.messages,
        std::cmp::Ordering::Equal => m.messages,
        std::cmp::Ordering::Greater => m.messages - 1,
        std::cmp::Ordering::Less => 0,
    }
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

/// What one night works with.
struct Night<'a> {
    db: &'a Db,
    paths: &'a Paths,
    agents: &'a Agents,
    ask: Run,
    /// An empty folder the agent runs in.
    work: PathBuf,
    now: i64,
}

/// One model call, made on a thread of its own. An agent that panics is an agent that cannot be
/// asked: left alone, its thread would end without an answer and the pass would wait for ever.
fn ask_once(ask: &Run, work: &Path, input: &str, schema: &Value) -> Result<HeadlessReply> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        ask.agent.ask(&HeadlessRequest {
            model: &ask.model,
            effort: ask.effort,
            system: prompt::SYSTEM,
            input,
            schema,
            work_dir: work,
            timeout: TIMEOUT,
        })
    }))
    .unwrap_or_else(|_| Err(anyhow!("the agent's run panicked")))
}

impl Night<'_> {
    /// Read what is new of one session and make the call that asks a model about it, `used`
    /// characters of `budget` having been sent already.
    fn prepare(&self, s: &Session, used: usize, budget: Option<usize>) -> Result<Prepared> {
        let Some(agent) = self.agents.of_session(s) else {
            return Ok(Prepared::Unchanged);
        };
        let copy = match archive::readable(s, self.paths, agent.as_ref()) {
            Ok(c) => c,
            Err(e) => return Ok(Prepared::Failed(format!("{e:#}"))),
        };
        let messages = agent.read_dialogue(&copy.path)?;
        drop(copy);
        let turns = convo::conversation(&messages);
        let conn = &self.db.conn;
        let stored = items::of_session(conn, &s.id)?;
        let last_activity = s.last_activity_at.unwrap_or(0);
        let start = resume_at(&turns, items::marker(conn, &s.id)?);
        if start >= turns.len() {
            let marker = Marker {
                messages: turns.len(),
                last_chars: turns.last().map_or(0, |t| t.full),
                at: last_activity,
            };
            items::set_marker(conn, &s.id, marker)?;
            return Ok(Prepared::Unchanged);
        }
        let end = part(&turns, start);
        let chars: usize = (start..end).map(|i| convo::len_of(i, &turns[i])).sum();
        if used > 0 && budget.is_some_and(|b| used + chars > b) {
            return Ok(Prepared::Waits);
        }
        let read = &turns[start..end];
        // a part that goes on, and a whole read over items kept already (a rewritten transcript),
        // are shown what was found, so the model lists it again as it is
        let before = (start > 0 || !stored.is_empty()).then(|| items::previous(&stored));
        let title = mask_secrets(&crate::pick::session_title(s));
        Ok(Prepared::Call(Box::new(Call {
            input: prompt::input(&title, before.as_ref(), read, start),
            schema: prompt::schema(),
            keep: Keep {
                session: s.clone(),
                stored,
                read: read.to_vec(),
                chars,
                end,
                turns: turns.len(),
                last_chars: turns[end - 1].full,
            },
        })))
    }

    /// Store what a model answered about the turns of `k`: the items, and how far the session is
    /// read. How many rows were written.
    fn store(&self, k: &Keep, reply: &HeadlessReply) -> Result<usize> {
        let answer = Answer::parse(&reply.output)?;
        let said_at = |quote: &str| {
            let quote = words(quote);
            if quote.is_empty() {
                return None;
            }
            let users = k.read.iter().filter(|t| t.who == Who::User);
            users
                .filter(|t| words(&t.text).contains(&quote))
                .find_map(|t| t.ts)
        };
        let dates = Dates {
            said_at: &said_at,
            as_of: k.read.iter().rev().find_map(|t| t.ts).unwrap_or(self.now),
        };
        let rows = items::merge(&k.stored, &answer, &dates);
        let tx = self.db.conn.unchecked_transaction()?;
        items::put(&tx, &k.session.id, &rows)?;
        let marker = Marker {
            messages: k.end,
            last_chars: k.last_chars,
            // while a part waits, the session stays due
            at: if k.end == k.turns {
                k.session.last_activity_at.unwrap_or(0)
            } else {
                0
            },
        };
        items::set_marker(&tx, &k.session.id, marker)?;
        tx.commit()?;
        Ok(rows.len())
    }
}

#[cfg(test)]
mod tests;
