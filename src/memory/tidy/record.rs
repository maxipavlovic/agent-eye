//! What eye writes down about a tidy run, in the run's own folder (`<eye home>/night/<run>/tidy.json`,
//! next to its log and above the folder the agent works in, which the agent cannot write): where
//! the memory stood when the copy was made, what the checks found when the run ended, and, once it
//! is applied, where the backup is. Names, numbers and hashes only: no memory text, no path of the
//! memory folder.

use crate::paths::Paths;
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::PathBuf;

/// How big a store is, measured the same way before and after.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Counts {
    /// What counts toward the limit: the index's lines and bytes.
    pub lines: i64,
    pub bytes: i64,
    pub line_limit: Option<i64>,
    pub byte_limit: Option<i64>,
    /// The nearer of the two limits, in percent.
    pub percent: Option<i64>,
    /// The memories the index lists, and the files of the folder besides the index.
    pub entries: i64,
    pub files: i64,
    /// Topic files over 10 KB.
    pub oversized: i64,
    /// Index lines over 200 characters.
    pub long_lines: i64,
}

/// A rule of the tidy that the copy broke, found by comparing it with the folder.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Problem {
    /// The file, by name.
    pub file: String,
    /// `rewrote`, `deleted`, `new_file`, `lost_entry`, `new_entry`, `broken_link`, `index_text`,
    /// `index_prose` or `retired_live`.
    pub kind: String,
}

/// What the checks and the measuring found when the run ended.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Outcome {
    pub after: Counts,
    /// Entries taken out of the index into the archive file, and entries that changed place.
    pub moved: i64,
    pub reordered: i64,
    /// Topic files split into a current file and a history file, and duplicates merged.
    pub split: Vec<String>,
    pub merged: Vec<String>,
    /// Index lines made shorter.
    pub shortened: i64,
    pub archive: Option<String>,
    /// Pairs of files for the person to look at: said by the run and found by eye, kept only when
    /// both files are still there.
    pub near_duplicates: Vec<[String; 2]>,
    pub contradictions: Vec<[String; 2]>,
    /// What broke a rule. Empty: the copy may be applied.
    pub problems: Vec<Problem>,
    /// Whether the folder differed from the copy's start when the run ended.
    pub live_changed: bool,
    /// Whether the folder could be compared with the copy (the copy was there and could be read).
    pub checked: bool,
}

/// An APPLY, and what undid it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Applied {
    pub at: i64,
    /// The backup's folder name under `<eye home>/backups/memory/`.
    pub backup: String,
    /// The hash of the folder as APPLY left it.
    pub hash_after: String,
    /// The names and hashes of the folder as APPLY left it.
    pub files_after: BTreeMap<String, String>,
    pub undone_at: Option<i64>,
    /// The backup of the folder as it was when it was undone, when that differed from APPLY's.
    pub undo_backup: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Record {
    /// The agent that keeps the store and the store's name.
    pub agent: String,
    pub store: String,
    /// `Claude · memory index (global)`.
    pub title: String,
    /// The file the agent loads at the start of every session, when the store has one.
    pub loaded: Option<String>,
    /// That file, when it is an index that lists the memories.
    pub index_file: Option<String>,
    pub started_at: i64,
    /// The local day the archive file is named for.
    pub day: String,
    pub before: Counts,
    /// The names and hashes of the folder as the copy was made.
    pub files: BTreeMap<String, String>,
    /// The files the run was offered as stale.
    pub stale: Vec<String>,
    pub outcome: Option<Outcome>,
    pub applied: Option<Applied>,
}

/// The file of a run.
pub fn path(paths: &Paths, run: i64) -> PathBuf {
    crate::night::run_dir(paths, run).join("tidy.json")
}

impl Record {
    pub fn load(paths: &Paths, run: i64) -> Result<Option<Record>> {
        let p = path(paths, run);
        let Ok(text) = std::fs::read_to_string(&p) else {
            return Ok(None);
        };
        Ok(Some(serde_json::from_str(&text).with_context(|| {
            format!("reading tidy.json of run {run}")
        })?))
    }

    pub fn save(&self, paths: &Paths, run: i64) -> Result<()> {
        crate::files::write_private(&path(paths, run), &serde_json::to_string(self)?)
    }
}
