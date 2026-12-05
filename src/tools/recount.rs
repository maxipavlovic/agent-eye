//! A database that an earlier build counted keeps what that build's rules made of it. 0.6.0-rc.1
//! stored schema 19 with a parser that took the patterns of a `case` arm, array words and function
//! calls for programs, and no refusal a session ends on, so those counts are wrong for the whole
//! window until they are made again. The back-fill already counts a session that has no `tool_state`
//! from its files, so a recount is to forget what is stored, once: `meta` holds the version of the
//! rules that counted it, and a database counted by older rules (or by none that said so) is cleared
//! the first time a back-fill runs. It is one write transaction, so the daemon and a command that
//! start together clear it once, and it does not repeat on later starts.
//!
//! Only sessions the back-fill can read again are cleared. One whose transcript is gone with no
//! archive copy keeps what it had, since forgetting it would lose it.
//!
//! OpenCode's sub-agent sessions need nothing here: the scan reads each one the first time it meets
//! it and adds its calls and tokens to a session that is counted (the tokens too, so its usage is
//! not cleared: the usage back-fill would count the sub-agents and the scan would add them again),
//! and the tool back-fill waits for that read before it counts a session itself.

use crate::db::{meta_set, Db};
use anyhow::Result;
use rusqlite::{OptionalExtension, TransactionBehavior};

/// The rules that count tool calls and programs now. 1 is every build before this key (0.6.0-rc.1).
pub const VERSION: i64 = 2;
/// The `meta` key that holds the version of the rules that counted what is stored.
pub const KEY: &str = "counting_version";

/// The sessions a back-fill reads again: the same ones `backfill::WAITING` picks, whatever the agent.
const READABLE: &str = "SELECT id FROM session WHERE transcript_state IN ('present','archived')";

/// Forget what older rules counted, if the database was counted by older rules. Returns whether it
/// did.
pub fn once(db: &mut Db) -> Result<bool> {
    let tx = db
        .conn
        .transaction_with_behavior(TransactionBehavior::Immediate)?;
    let have: i64 = tx
        .query_row("SELECT value FROM meta WHERE key=?1", [KEY], |r| {
            r.get::<_, String>(0)
        })
        .optional()?
        .and_then(|v| v.parse().ok())
        .unwrap_or(1);
    if have >= VERSION {
        return Ok(false);
    }
    for table in ["tool_day", "program_day", "context_seen", "tool_state"] {
        tx.execute(
            &format!("DELETE FROM {table} WHERE session_id IN ({READABLE})"),
            [],
        )?;
    }
    tx.execute(
        &format!(
            "DELETE FROM meta WHERE key IN (SELECT '{}'||id FROM ({READABLE}))",
            super::store::WAITING_PREFIX
        ),
        [],
    )?;
    tx.execute("DELETE FROM meta WHERE key=?1", [super::backfill::DONE_KEY])?;
    meta_set(&tx, KEY, &VERSION.to_string())?;
    tx.commit()?;
    Ok(true)
}

#[cfg(test)]
mod tests;
