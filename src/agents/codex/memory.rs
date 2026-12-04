//! Codex's memories, which are off until the user turns them on (developers.openai.com/codex/
//! memories). They live under the Codex home: `memories/` when that folder exists, else
//! `memories_v2/`, with `memory_summary.md` (the one file Codex puts into a session's prompt),
//! `MEMORY.md` and `raw_memories.md` (which it opens when it needs them) and `rollout_summaries/`.
//! The file names come from Codex's own consolidation prompts. Next to them, `memories_<n>.sqlite`
//! keeps one row per remembered thread in `stage1_outputs`, with a `usage_count` and a `last_usage`
//! that Codex updates when it uses the memory. No limit on what is loaded is documented.
//!
//! The database is Codex's, so it is only opened read-only, and a missing file, table or row is
//! simply no use recorded. Codex does not document the unit of `last_usage`: a value under 10^11 is
//! read as seconds, anything larger as milliseconds.

use super::goals::read_with;
use crate::agents::{MemoryStore, RecordedUse};
use std::path::{Path, PathBuf};

const SUMMARY: &str = "memory_summary.md";

/// The memories folder in use: the old name wins when it is there.
fn folder(dir: &Path) -> Option<PathBuf> {
    ["memories", "memories_v2"]
        .iter()
        .map(|n| dir.join(n))
        .find(|p| p.is_dir())
}

/// The newest `memories_<n>.sqlite` of the Codex home.
fn database(dir: &Path) -> Option<PathBuf> {
    std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().to_string_lossy().into_owned();
            let n: u32 = name
                .strip_prefix("memories_")?
                .strip_suffix(".sqlite")?
                .parse()
                .ok()?;
            Some((n, e.path()))
        })
        .max_by_key(|(n, _)| *n)
        .map(|(_, p)| p)
}

/// What Codex recorded of the use of its memories: None when it kept none.
fn recorded(db: &Path) -> Option<RecordedUse> {
    let (memories, never, last) = read_with(db, |c| {
        c.query_row(
            "SELECT count(*), COALESCE(SUM(COALESCE(usage_count, 0) = 0), 0), MAX(last_usage)
             FROM stage1_outputs",
            [],
            |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, i64>(1)?,
                    r.get::<_, Option<i64>>(2)?,
                ))
            },
        )
    })?;
    (memories > 0).then_some(RecordedUse {
        memories,
        never_used: never,
        last_used: last
            .filter(|t| *t > 0)
            .map(|t| if t < 100_000_000_000 { t * 1000 } else { t }),
    })
}

/// The store of the Codex home `dir`, when Codex keeps any memory there.
pub(super) fn stores(dir: &Path) -> Vec<MemoryStore> {
    let folder = folder(dir);
    let recorded = database(dir).and_then(|p| recorded(&p));
    if folder.is_none() && recorded.is_none() {
        return vec![];
    }
    let folder = folder.unwrap_or_else(|| dir.join("memories_v2"));
    let loaded = folder.join(SUMMARY).is_file().then(|| SUMMARY.to_string());
    vec![MemoryStore {
        store: "memories".into(),
        from: "global".into(),
        dir: folder,
        project_dir: None,
        loaded,
        indexed: false,
        limit: None,
        opens: false,
        recorded,
    }]
}

#[cfg(test)]
mod tests;
