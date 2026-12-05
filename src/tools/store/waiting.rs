//! A session that ends on a refusal of yours has a call that only the next message can name:
//! `declined` when the agent goes on, `interrupted` when the notice follows. A whole read of the
//! file (the back-fill, an archive copy) has no next message, so it counts that call as `declined`
//! and marks it `provisional`. The scan that read to the same end carries the call to the message
//! that does come, and reports it then. This is the list of the calls counted that way, per session
//! in `meta`, so that the report finds the call there and does not count it again: it only moves
//! it to `interrupted` when that is what happened.

use super::{row_of, ToolCall, ToolOutcome};
use anyhow::Result;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

/// The most calls kept per session: one is the real case, the rest is a transcript that is not.
const MAX_WAITING: usize = 64;

/// A call counted ahead of its message, told apart by what the scan reports again of it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Waiting {
    ts: i64,
    tool: String,
    sub: bool,
    out_bytes: i64,
    programs: Vec<String>,
}

impl Waiting {
    pub(super) fn of(c: &ToolCall, sub: bool) -> Waiting {
        Waiting {
            ts: c.ts,
            tool: c.tool.clone(),
            sub,
            out_bytes: c.out_bytes,
            programs: c.programs.clone(),
        }
    }
}

/// What the `meta` keys of the lists begin with, the session's id following.
pub const PREFIX: &str = "tools_waiting:";

/// The `meta` key of a session's list.
pub fn key(sid: &str) -> String {
    format!("{PREFIX}{sid}")
}

fn load(conn: &Connection, sid: &str) -> Result<Vec<Waiting>> {
    let json: Option<String> = conn
        .query_row("SELECT value FROM meta WHERE key=?1", [key(sid)], |r| {
            r.get(0)
        })
        .optional()?;
    Ok(json
        .and_then(|j| serde_json::from_str(&j).ok())
        .unwrap_or_default())
}

pub(super) fn save(tx: &Connection, sid: &str, list: &[Waiting]) -> Result<()> {
    if list.is_empty() {
        clear(tx, sid)
    } else {
        crate::db::meta_set(tx, &key(sid), &serde_json::to_string(list)?)
    }
}

pub(super) fn clear(tx: &Connection, sid: &str) -> Result<()> {
    tx.execute("DELETE FROM meta WHERE key=?1", [key(sid)])?;
    Ok(())
}

/// The calls of `calls`, made inside sub-agents when `sub`, that are new to the session. One that
/// a whole read counted ahead of its message is not: it is dropped, and moved to `interrupted`
/// when the message said so. A provisional call is new, and is remembered.
pub(super) fn settle(
    tx: &Connection,
    sid: &str,
    calls: &[ToolCall],
    sub: bool,
) -> Result<Vec<ToolCall>> {
    let refusal =
        |c: &ToolCall| matches!(c.outcome, ToolOutcome::Declined | ToolOutcome::Interrupted);
    if !calls.iter().any(|c| c.provisional || refusal(c)) {
        return Ok(calls.to_vec());
    }
    let mut list = load(tx, sid)?;
    let mut new = Vec::with_capacity(calls.len());
    for c in calls {
        let counted = (!c.provisional && refusal(c))
            .then(|| list.iter().position(|w| *w == Waiting::of(c, sub)))
            .flatten();
        match counted {
            Some(at) => {
                list.remove(at);
                if c.outcome == ToolOutcome::Interrupted {
                    interrupted(tx, sid, c, sub)?;
                }
            }
            None => {
                if c.provisional {
                    remember(&mut list, c, sub);
                }
                new.push(c.clone());
            }
        }
    }
    save(tx, sid, &list)?;
    Ok(new)
}

/// Add `c` to `list`, the oldest going first when it is full.
pub(super) fn remember(list: &mut Vec<Waiting>, c: &ToolCall, sub: bool) {
    if list.len() >= MAX_WAITING {
        list.remove(0);
    }
    list.push(Waiting::of(c, sub));
}

/// The call was counted as declined and turned out interrupted: move it, in the row it was counted.
fn interrupted(tx: &Connection, sid: &str, c: &ToolCall, sub: bool) -> Result<()> {
    let (day, tool, sub) = row_of(c, sub, &crate::worked::summary::local_offset_ms);
    tx.execute(
        "UPDATE tool_day SET declined=declined-1, interrupted=interrupted+1
         WHERE session_id=?1 AND day=?2 AND tool=?3 AND sub=?4 AND declined>0",
        params![sid, day, tool, i64::from(sub)],
    )?;
    Ok(())
}
