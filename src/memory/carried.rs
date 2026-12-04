//! The memory rows of the CARRIED table: one per store that was loaded in a session of the window.
//! The table is built in `tools::carried`, which knows the sessions of the window and the rules
//! that leave some out; it says how many sessions carried each store, so those gates stay in one
//! place, and takes the rows from here.

use super::{Health, Report};
use crate::tools::carried::Row;

/// The row of a store, or None when no session of the window loaded it: a memory nothing carried is
/// not in the table. `sessions` is how many sessions of the window loaded the store.
pub fn row(h: &Health, sessions: i64) -> Option<Row> {
    (sessions > 0).then(|| Row {
        agent: h.agent.clone(),
        kind: "memory",
        name: h.store.clone(),
        from: h.from.clone(),
        tokens: h.loaded.as_ref().map(|l| l.tokens()),
        // always loaded, never "used": how much of it is opened is in the note
        used: None,
        used_text: crate::tools::carried::ALWAYS.to_string(),
        sessions,
        note: h.note(),
    })
}

/// The rows of the report's stores. `sessions` counts the sessions of the window that loaded a
/// store: all of the agent's for a store every project shares, those of the project for one
/// project's own.
pub fn rows(report: &Report, sessions: &dyn Fn(&Health) -> i64) -> Vec<Row> {
    report
        .stores
        .iter()
        .filter_map(|h| row(h, sessions(h)))
        .collect()
}
