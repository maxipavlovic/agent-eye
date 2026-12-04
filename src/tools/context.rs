//! What each session carried into its context (`context_seen`): the MCP servers, skills and
//! instruction files its transcript listed, and the skills it ran. A session's rows live and die
//! with its tool calls: the backfill sets them with the calls it counts (`store::replace`), a read
//! that goes on from the last one adds, and `store::invalidate` clears them. Names and sizes only.

use crate::agents::ContextItem;
use anyhow::Result;
use rusqlite::{params, Connection};

/// Replace what is stored for a session with `items`.
pub fn set(tx: &Connection, sid: &str, items: &[ContextItem]) -> Result<()> {
    clear(tx, sid)?;
    add(tx, sid, items)
}

/// Add `items` to a session. Each is merged with what is stored by the rule of
/// `ContextItem::merge`: the biggest listing wins, the skills that ran add up.
pub fn add(tx: &Connection, sid: &str, items: &[ContextItem]) -> Result<()> {
    for i in items {
        tx.execute(
            "INSERT INTO context_seen(session_id, kind, name, items, chars) VALUES(?1,?2,?3,?4,?5)
             ON CONFLICT(session_id, kind, name) DO UPDATE SET
               items=CASE WHEN kind='skill_used' THEN items+excluded.items
                          ELSE max(items, excluded.items) END,
               chars=max(chars, excluded.chars)",
            params![sid, i.kind.as_str(), i.name, i.items, i.chars],
        )?;
    }
    Ok(())
}

/// Forget what a session carried.
pub fn clear(tx: &Connection, sid: &str) -> Result<()> {
    tx.execute("DELETE FROM context_seen WHERE session_id=?1", [sid])?;
    Ok(())
}
