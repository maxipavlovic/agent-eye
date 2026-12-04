//! Which sessions a report or a pass leaves out, in one place. A number or a pass that takes a
//! session the user's own lists keep out (hidden, a switched-off agent, `[board] quiet`, a folder
//! `[exclude]` keeps out) is a leak, so every report and pass asks here and none writes its own
//! list. Rows of a session that is gone are in no number either: a caller counts only the
//! sessions it finds.

use crate::clock::signals::left_out as programs_origins;
use crate::config::Config;
use crate::db::Db;
use crate::quiet::Quiet;
use anyhow::Result;
use std::collections::HashSet;

/// What the caller does with the sessions it keeps.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Purpose {
    /// A count of what the agents did: tool calls, what each session carried.
    Counts,
    /// What you said, read as your words (the decisions pass): a script's headless run and the
    /// night shift said nothing of yours, and neither did the sessions that tidied memory, which
    /// read every memory.
    Words,
}

/// The ids of the sessions `purpose` leaves out: hidden ones (and those of an agent that is off),
/// those of a quiet origin, those in a folder `[exclude]` leaves out, and for `Words` also those a
/// program started and the memory tidies'.
pub fn left_out(db: &Db, cfg: &Config, purpose: Purpose) -> Result<HashSet<String>> {
    let mut out = crate::hide::hidden_ids(db, cfg)?;
    let quiet = Quiet::of(cfg);
    let programs = programs_origins(cfg);
    for s in db.all_sessions()? {
        let origin = s.origin.as_deref();
        if quiet.holds(origin)
            || s.cwd.as_deref().is_some_and(|c| cfg.is_excluded(c))
            || (purpose == Purpose::Words && origin.is_some_and(|o| programs.contains(&o)))
        {
            out.insert(s.id);
        }
    }
    if purpose == Purpose::Words {
        out.extend(crate::memory::tidy::session_ids(db)?);
    }
    Ok(out)
}

#[cfg(test)]
mod tests;
