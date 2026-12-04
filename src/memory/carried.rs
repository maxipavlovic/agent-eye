//! The memory rows of the CARRIED table: one per store that was loaded in a session of the window.
//! The table is built in `tools::carried`, which knows the sessions of the window and the rules
//! that leave some out; it asks here for the rows of the stores and says how many sessions
//! carried each, so the gates stay in one place.

use super::{Health, Report};

/// One memory store in the CARRIED table, in the shape of the table's other rows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    pub agent: String,
    pub name: String,
    /// `global` for a folder every project shares, `project` for one project's own.
    pub from: String,
    /// About how many tokens the agent reads of it in every session; None where nothing is loaded.
    pub tokens: Option<i64>,
    /// The sessions of the window that loaded it.
    pub sessions: i64,
    pub note: String,
}

/// The row of a store, or None when no session of the window loaded it: a memory nothing
/// carried is not in the table. `sessions` says how many sessions of the window loaded the store.
pub fn row(h: &Health, sessions: i64) -> Option<Row> {
    (sessions > 0).then(|| Row {
        agent: h.agent.clone(),
        name: h.store.clone(),
        from: h.from.clone(),
        tokens: h.loaded.as_ref().map(|l| l.tokens()),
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
