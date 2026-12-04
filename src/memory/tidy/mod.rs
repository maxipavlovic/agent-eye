//! Tidy memory tonight: a night run proposes a tidier copy of one memory folder, you read what it
//! did, and eye applies it only when you press APPLY, after a backup. eye never writes a memory
//! folder on its own, and this adds no exception to the night run's barrier.
//!
//! A tidy is a night run of kind `memory` (`night_run.kind`). It goes the night shift's way, with
//! the same window, quiet rule, limit and agents, and two things of its own:
//!
//! * **A copy of a plain folder, not a worktree.** A memory folder is not a git repo (and one that
//!   sits in a dotfiles repo must not be treated as the repo's checkout), so the run works in a
//!   copy: `<eye home>/night/<run>/work/memory`, made file by file (`tree.rs`), with the agent's
//!   own folder `work/` around it, where its notes go. The run's barrier locks the real folder
//!   completely, as it does for a copy of a repo. The run's `folder` column holds the real
//!   folder, as any run's does; the API, the reports and the log show a label instead.
//! * **A record the run cannot write** (`record.rs`, `night/<run>/tidy.json`): which store, the
//!   hash and file list of the folder as the copy was made, what the checks found, and, once
//!   applied, where the backup is.
//!
//! The agent's report is not used: it could quote memory. What the board and the CLI show is eye's
//! own count (`measure.rs`), what `check.rs` found by comparing the copy with the folder, and the
//! names of the pairs of files the run and eye's own comparison flagged. The diff, which holds
//! memory text, is built only when asked for (`diff.rs`).

pub mod apply;
mod check;
pub mod diff;
mod measure;
mod plan;
mod prompt;
pub mod record;
pub mod report;
mod tree;

pub use plan::{advice, finish, plan, prepare, PlanOpts, Prepared};
pub use record::Record;

use crate::agents::{Agents, MemoryStore};
use crate::night::Run;
use crate::paths::Paths;
use std::path::PathBuf;

/// `night_run.kind` of a tidy.
pub const KIND: &str = "memory";

/// The sessions that tidied memory. They read every memory, so no summary is written for them by
/// itself (a summary, and the card it fills, would carry what they read): `eye summarize <id>`
/// still writes one when asked for by id.
pub fn session_ids(db: &crate::db::Db) -> anyhow::Result<std::collections::HashSet<String>> {
    let mut st = db.conn.prepare(
        "SELECT run_session_id FROM night_run WHERE kind=?1 AND run_session_id IS NOT NULL",
    )?;
    let rows = st.query_map([KIND], |r| r.get::<_, String>(0))?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

/// The folder the agent works on, inside the run's own folder.
pub const COPY: &str = "memory";
/// Where the agent writes its notes for the person, next to the copy.
pub const NOTES: &str = "tidy-notes.json";

/// What a run is called where a path would be: `Tidy memory: Claude · memory index (global)`.
pub fn label(title: &str) -> String {
    format!("Tidy memory: {title}")
}

/// The copy of a run, when it has one.
pub fn copy_dir(run: &Run) -> Option<PathBuf> {
    Some(run.worktree.as_deref().map(PathBuf::from)?.join(COPY))
}

/// The store a run tidies, found among the stores the agents keep now: the same agent, the same
/// name and the same folder as when it was planned.
pub fn find_store(agents: &Agents, run: &Run, rec: &Record) -> Option<MemoryStore> {
    let here = canonical(&run.folder);
    agents
        .iter()
        .filter(|a| a.id() == rec.agent)
        .flat_map(|a| a.memory_stores())
        .find(|s| s.store == rec.store && canonical(&s.dir.to_string_lossy()) == here)
}

/// A path as the file system names it, or as it was written when it cannot say.
pub(crate) fn canonical(p: &str) -> PathBuf {
    std::fs::canonicalize(p).unwrap_or_else(|_| PathBuf::from(p))
}

/// Everything about a run for the board and the CLI: its state, its sentences and the JSON.
/// None when the run is not a tidy or has no record.
pub fn view(paths: &Paths, agents: &Agents, run: &Run) -> Option<(Record, report::Status)> {
    if run.kind != KIND {
        return None;
    }
    let rec = Record::load(paths, run.id).ok()??;
    // the folder is read again only for a result that waits for APPLY
    let waiting =
        rec.outcome.is_some() && rec.applied.as_ref().is_none_or(|a| a.undone_at.is_some());
    let now_state = report::Now {
        live_unchanged: if waiting {
            apply::live_unchanged(agents, run, &rec)
        } else {
            Some(true)
        },
        copy_there: copy_dir(run).is_some_and(|d| d.is_dir()),
    };
    let st = report::status(run, &rec, &now_state);
    Some((rec, st))
}

/// A run's `--settings` JSON with the agent's own memory switched off: the run reads and writes
/// the copy it is given, and must not load the real memory as context or add memories of its own.
/// This only takes something away from the barrier's settings, never adds a permission.
pub fn without_auto_memory(settings: &str) -> String {
    match serde_json::from_str::<serde_json::Value>(settings) {
        Ok(mut v) => {
            v["autoMemoryEnabled"] = serde_json::Value::Bool(false);
            v.to_string()
        }
        Err(_) => settings.to_string(),
    }
}

/// The diff of a run's copy against the folder as it is now, for the person who asked. It holds the
/// text of memories.
pub fn show_diff(paths: &Paths, agents: &Agents, run: &Run) -> anyhow::Result<String> {
    use anyhow::Context;
    let rec = Record::load(paths, run.id)?.context("this run has no tidy record")?;
    let copy_dir = copy_dir(run)
        .filter(|d| d.is_dir())
        .context("the run's copy was discarded, so there is no diff to show")?;
    let store =
        find_store(agents, run, &rec).context("eye does not find that memory store any more")?;
    let (live, copy) = (tree::scan(&store.dir)?, tree::scan(&copy_dir)?);
    let mut out = String::new();
    if Some(live.hash().as_str()) != run.base_ref.as_deref() {
        out.push_str("Your memory changed after the run started; this compares the copy with the folder as it is now.\n");
    }
    out.push_str(&diff::show(&store.dir, &copy_dir, &live, &copy));
    Ok(out)
}

#[cfg(test)]
mod testing;
#[cfg(test)]
mod tests;
