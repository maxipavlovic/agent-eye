//! The stored tool calls of a session (`tool_day` and `program_day`), what it carried
//! (`context_seen`, see `context`) and where its count stands (`tool_state`). A session with a state row has been counted; one without has not, and
//! `backfill` will do it. A read that adds to a session that was never counted would be counted
//! twice (once here, once by the backfill, which reads the whole transcript), so such a read is
//! left out. A refusal of yours that the whole transcript ends on is counted by that read, and
//! `waiting` keeps it from being counted again when the read that goes on reports it.

mod waiting;

use super::{context, ToolCall, ToolOutcome};
use crate::agents::ContextItem;
use crate::util::head_chars;
use anyhow::Result;
use rusqlite::{params, Connection, OptionalExtension};
use std::collections::BTreeMap;

pub use waiting::key as waiting_key;
pub use waiting::PREFIX as WAITING_PREFIX;

/// The longest tool name kept: a model can call a tool anything. A name that is not one
/// (`tools::is_name`) is kept as `tools::NO_NAME`.
const MAX_TOOL_NAME: usize = 120;

/// The calls of one tool on one day, split by how they ended. Every call is in exactly one of the
/// outcome columns or is `ok`, so `calls` is the sum of them and `ok`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Counts {
    pub calls: i64,
    pub errors: i64,
    pub blocked: i64,
    pub declined: i64,
    pub interrupted: i64,
    pub unknown: i64,
    pub out_bytes: i64,
}

impl Counts {
    /// Count one call.
    pub fn add(&mut self, outcome: ToolOutcome, out_bytes: i64) {
        self.calls += 1;
        self.out_bytes += out_bytes.max(0);
        match outcome {
            ToolOutcome::Ok => {}
            ToolOutcome::Error => self.errors += 1,
            ToolOutcome::Blocked => self.blocked += 1,
            ToolOutcome::Declined => self.declined += 1,
            ToolOutcome::Interrupted => self.interrupted += 1,
            ToolOutcome::Unknown => self.unknown += 1,
        }
    }

    /// Add another group of calls.
    pub fn merge(&mut self, o: &Counts) {
        self.calls += o.calls;
        self.errors += o.errors;
        self.blocked += o.blocked;
        self.declined += o.declined;
        self.interrupted += o.interrupted;
        self.unknown += o.unknown;
        self.out_bytes += o.out_bytes;
    }
}

/// The shell lines that ran one program on one day.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Lines {
    /// Every line that used it.
    pub lines: i64,
    /// The lines in which it started a command, and not only came after a pipe.
    pub starts: i64,
}

/// What the calls come to by local day: per `(day, tool, sub)` the outcomes, and per `(day,
/// program)` the lines that ran it. `sub` says the calls were made inside sub-agents.
#[derive(Debug, Default)]
pub struct Daily {
    pub tools: BTreeMap<(String, String, bool), Counts>,
    pub programs: BTreeMap<(String, String), Lines>,
}

impl Daily {
    /// Add `calls`, made inside sub-agents when `sub`, into their local days.
    pub fn add(&mut self, calls: &[ToolCall], sub: bool, offset: &dyn Fn(i64) -> i64) {
        for c in calls {
            let (day, tool, sub) = row_of(c, sub, offset);
            self.tools
                .entry((day.clone(), tool, sub))
                .or_default()
                .add(c.outcome, c.out_bytes);
            for p in &c.programs {
                let n = self.programs.entry((day.clone(), p.clone())).or_default();
                n.lines += 1;
                n.starts += i64::from(c.starts.contains(p));
            }
        }
    }
}

/// The `(day, tool, sub)` row a call is counted in. A tool name that is not one is `(unknown)`.
fn row_of(c: &ToolCall, sub: bool, offset: &dyn Fn(i64) -> i64) -> (String, String, bool) {
    let tool = if super::is_name(&c.tool) {
        head_chars(&c.tool, MAX_TOOL_NAME)
    } else {
        super::NO_NAME.to_string()
    };
    (crate::usage::day_of(c.ts, offset), tool, sub)
}

fn state(conn: &Connection, sid: &str) -> Result<Option<bool>> {
    Ok(conn
        .query_row(
            "SELECT unreadable FROM tool_state WHERE session_id=?1",
            [sid],
            |r| r.get::<_, i64>(0),
        )
        .optional()?
        .map(|u| u != 0))
}

/// Has the session been counted, or given up on?
pub fn is_counted(conn: &Connection, sid: &str) -> Result<bool> {
    Ok(state(conn, sid)?.is_some())
}

/// Add what a read that goes on from the last one found a session carried: to a session that has
/// been counted, as `add` does with calls, and to no other.
pub fn add_context(tx: &Connection, sid: &str, items: &[ContextItem]) -> Result<()> {
    if items.is_empty() || state(tx, sid)? != Some(false) {
        return Ok(());
    }
    context::add(tx, sid, items)
}

fn insert(tx: &Connection, agent: &str, sid: &str, daily: &Daily) -> Result<()> {
    for ((day, tool, sub), c) in &daily.tools {
        tx.execute(
            "INSERT INTO tool_day(session_id, day, agent, tool, sub, calls, errors, blocked, declined, interrupted, unknown, out_bytes)
             VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12)
             ON CONFLICT(session_id, day, tool, sub) DO UPDATE SET calls=calls+excluded.calls,
               errors=errors+excluded.errors, blocked=blocked+excluded.blocked,
               declined=declined+excluded.declined, interrupted=interrupted+excluded.interrupted,
               unknown=unknown+excluded.unknown, out_bytes=out_bytes+excluded.out_bytes",
            params![
                sid,
                day,
                agent,
                tool,
                i64::from(*sub),
                c.calls,
                c.errors,
                c.blocked,
                c.declined,
                c.interrupted,
                c.unknown,
                c.out_bytes
            ],
        )?;
    }
    for ((day, program), n) in &daily.programs {
        tx.execute(
            "INSERT INTO program_day(session_id, day, program, lines, starts) VALUES(?1,?2,?3,?4,?5)
             ON CONFLICT(session_id, day, program) DO UPDATE SET lines=lines+excluded.lines,
               starts=starts+excluded.starts",
            params![sid, day, program, n.lines, n.starts],
        )?;
    }
    Ok(())
}

fn daily(main: &[ToolCall], sub: &[ToolCall]) -> Daily {
    let offset = &crate::worked::summary::local_offset_ms;
    let mut d = Daily::default();
    d.add(main, false, offset);
    d.add(sub, true, offset);
    d
}

/// Add what is new to a session that has been counted: calls made in its own transcript, or inside
/// a sub-agent when `sub`. Anything else is left to the backfill. A refusal that a whole read
/// counted ahead of its message (`ToolCall::provisional`) is not new: see `waiting`.
pub fn add(tx: &Connection, agent: &str, sid: &str, calls: &[ToolCall], sub: bool) -> Result<()> {
    if calls.is_empty() || state(tx, sid)? != Some(false) {
        return Ok(());
    }
    let new = waiting::settle(tx, sid, calls, sub)?;
    let d = if sub {
        daily(&[], &new)
    } else {
        daily(&new, &[])
    };
    insert(tx, agent, sid, &d)
}

/// Store the whole tool use of a session, replacing what was stored: `main` is the calls of its
/// own transcript, `sub` those of its sub-agents. What the session carried is cleared with them
/// and set by `context::set` in the same transaction.
pub fn replace(
    tx: &Connection,
    agent: &str,
    sid: &str,
    main: &[ToolCall],
    sub: &[ToolCall],
) -> Result<()> {
    delete_rows(tx, sid)?;
    insert(tx, agent, sid, &daily(main, sub))?;
    let mut counted_ahead = vec![];
    for (calls, inside) in [(main, false), (sub, true)] {
        for c in calls.iter().filter(|c| c.provisional) {
            waiting::remember(&mut counted_ahead, c, inside);
        }
    }
    waiting::save(tx, sid, &counted_ahead)?;
    tx.execute(
        "INSERT INTO tool_state(session_id, unreadable) VALUES(?1,0)
         ON CONFLICT(session_id) DO UPDATE SET unreadable=0",
        [sid],
    )?;
    Ok(())
}

fn delete_rows(tx: &Connection, sid: &str) -> Result<()> {
    tx.execute("DELETE FROM tool_day WHERE session_id=?1", [sid])?;
    tx.execute("DELETE FROM program_day WHERE session_id=?1", [sid])?;
    waiting::clear(tx, sid)?;
    context::clear(tx, sid)
}

/// Forget a session's tool calls: the transcript was rewritten, or a sub-agent's was, so what is
/// stored no longer adds up. The backfill counts it again from the files.
pub fn invalidate(tx: &Connection, sid: &str) -> Result<()> {
    delete_rows(tx, sid)?;
    tx.execute("DELETE FROM tool_state WHERE session_id=?1", [sid])?;
    Ok(())
}

/// Note that a session cannot be read, so the backfill does not try it again at every pass. A
/// rewrite of the transcript (`invalidate`) gives it another chance.
pub fn mark_unreadable(tx: &Connection, sid: &str) -> Result<()> {
    delete_rows(tx, sid)?;
    tx.execute(
        "INSERT INTO tool_state(session_id, unreadable) VALUES(?1,1)
         ON CONFLICT(session_id) DO UPDATE SET unreadable=1",
        [sid],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests;
