//! The health of one memory store: the facts, by name and number. The sentences that say them are
//! in `text.rs`; nothing here keeps any text of a memory.

use super::folder::{self, File};
use super::index::{self, Index};
use super::opens::Opens;
use super::trend::{self, Reading, Trend};
use super::{similar, OVERSIZED_BYTES, WINDOW_DAYS};
use crate::agents::{MemoryLimit, MemoryStore, RecordedUse};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::Path;

const DAY_MS: i64 = 86_400_000;
/// How many of the last entries the report says the kinds of.
pub const TAIL_ENTRIES: usize = 10;

/// An entry of the index that a cut would drop.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CutEntry {
    /// The file it links to.
    pub file: String,
    pub kind: Option<String>,
}

/// The file the agent loads at the start of every session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Loaded {
    /// Its name in the folder.
    pub file: String,
    /// What counts toward the limit (front matter and block comments excluded).
    pub lines: i64,
    pub bytes: i64,
    pub limit: Option<MemoryLimit>,
    /// What the agent reads of it: what is left after the limit.
    pub read_lines: i64,
    pub read_bytes: i64,
    /// Entries past the cut, in index order. Empty when nothing is dropped.
    pub cut: Vec<CutEntry>,
    /// The kinds of the last entries of the index, the ones a cut drops first, with how many of
    /// each, most first. Empty when the files name no kind.
    pub tail: Vec<(String, usize)>,
    /// How many entries the tail looks at (fewer when the index has fewer).
    pub tail_entries: usize,
    /// How many entries the index lists.
    pub entries: usize,
}

impl Loaded {
    /// How full it is: the nearer of the two limits, in percent. None where the agent names no
    /// limit.
    pub fn percent(&self) -> Option<i64> {
        let lim = self.limit?;
        let of = |n: i64, max: i64| (n as f64 * 100.0 / max.max(1) as f64).round() as i64;
        Some(of(self.lines, lim.lines).max(of(self.bytes, lim.bytes)))
    }

    /// About how many tokens the agent reads of it in every session: a quarter of the characters.
    pub fn tokens(&self) -> i64 {
        (self.read_bytes + 2) / 4
    }
}

/// What the transcripts say about the files of a store being opened.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenUse {
    /// How many days of transcripts the answer stands on, at most the window.
    pub covered_days: i64,
    /// Files opened by at least one session in the window.
    pub opened: i64,
    /// Files some session opened, by name, with how many sessions and when last (Unix ms).
    pub used: Vec<(String, i64, i64)>,
    /// Files no session opened, by name.
    pub never: Vec<String>,
    /// The last time a session opened any file, Unix ms.
    pub last: Option<i64>,
}

/// Whether eye can say which files get opened.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Use {
    /// The agent's transcripts do not show it, and the agent records none: not reported.
    NotReported,
    /// The transcripts have not been read yet.
    NotRead,
    Opens(OpenUse),
}

/// Everything known of one store.
#[derive(Debug, Clone, PartialEq)]
pub struct Health {
    pub agent: String,
    /// The agent's short name, for sentences (`Claude`).
    pub agent_name: String,
    pub store: String,
    pub from: String,
    pub project_dir: Option<String>,
    pub loaded: Option<Loaded>,
    /// The files of the store, not counting the loaded one, and the bytes of all of them.
    pub files: i64,
    pub bytes: i64,
    pub uses: Use,
    /// What the agent itself records of the use of its memories.
    pub recorded: Option<RecordedUse>,
    /// Files not changed and not opened for 30 days. None when that cannot be said: the use is not
    /// known, or the transcripts reach back less than 30 days.
    pub stale: Option<Vec<String>>,
    /// Topic files over 10 KB, largest first.
    pub oversized: Vec<(String, i64)>,
    /// Files that say nearly the same. None when there were too many files to compare.
    pub similar: Option<Vec<(String, String)>>,
    /// Whether the index's links were checked: the store has an index and it could be read.
    pub links_checked: bool,
    /// Entries that link to a file that is not there.
    pub missing: Vec<String>,
    /// Files the index does not list.
    pub unlisted: Vec<String>,
    pub trend: Trend,
    /// Whether the folder was read to the end.
    pub complete: bool,
}

/// What the report needs to work out a store's health.
pub struct Inputs<'a> {
    pub agent: &'a str,
    pub agent_name: &'a str,
    pub store: &'a MemoryStore,
    /// What the transcripts opened, when read.
    pub opens: Option<&'a Opens>,
    /// The readings of the last days, oldest first.
    pub readings: &'a [Reading],
    pub now: i64,
}

fn read_text(dir: &Path, file: &str) -> Option<String> {
    let bytes = std::fs::read(dir.join(file)).ok()?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

/// How many of the last entries of each kind, most first.
fn tail(kinds: &[Option<&str>]) -> Vec<(String, usize)> {
    let mut count: BTreeMap<&str, usize> = BTreeMap::new();
    for k in kinds.iter().rev().take(TAIL_ENTRIES).flatten() {
        *count.entry(k).or_default() += 1;
    }
    let mut out: Vec<(String, usize)> =
        count.into_iter().map(|(k, n)| (k.to_string(), n)).collect();
    out.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    out
}

/// Measure a store.
pub fn build(i: Inputs) -> Health {
    let s = i.store;
    let (files, complete) = folder::read(&s.dir, s.loaded.as_deref());
    let by_name: HashMap<&str, &File> = files.iter().map(|f| (f.name.as_str(), f)).collect();
    let raw = s.loaded.as_deref().and_then(|f| read_text(&s.dir, f));
    let idx: Option<Index> = raw.as_deref().map(|t| index::parse(t, s.limit));
    let loaded = idx.as_ref().zip(s.loaded.as_ref()).map(|(ix, file)| {
        let kinds: Vec<Option<&str>> = ix
            .entries
            .iter()
            .map(|e| by_name.get(e.file.as_str()).and_then(|f| f.kind.as_deref()))
            .collect();
        Loaded {
            file: file.clone(),
            lines: ix.lines,
            bytes: ix.bytes,
            limit: s.limit,
            read_lines: ix.loaded_lines,
            read_bytes: ix.loaded_bytes,
            cut: ix
                .cut()
                .map(|e| CutEntry {
                    file: e.file.clone(),
                    kind: by_name.get(e.file.as_str()).and_then(|f| f.kind.clone()),
                })
                .collect(),
            tail: if s.indexed { tail(&kinds) } else { vec![] },
            tail_entries: ix.entries.len().min(TAIL_ENTRIES),
            entries: ix.entries.len(),
        }
    });
    let linked: BTreeSet<&str> = match (&idx, s.indexed) {
        (Some(ix), true) => ix.entries.iter().map(|e| e.file.as_str()).collect(),
        _ => BTreeSet::new(),
    };
    let (missing, unlisted) = if s.indexed && idx.is_some() {
        (
            linked
                .iter()
                .filter(|f| !by_name.contains_key(**f) && !s.dir.join(f).exists())
                .map(|f| f.to_string())
                .collect(),
            files
                .iter()
                .filter(|f| !linked.contains(f.name.as_str()))
                .map(|f| f.name.clone())
                .collect(),
        )
    } else {
        (vec![], vec![])
    };

    let uses = match (s.opens, i.opens.filter(|o| o.has(&s.store))) {
        (false, _) => Use::NotReported,
        (true, None) => Use::NotRead,
        (true, Some(o)) => {
            let used = o.uses(&s.store, i.now);
            Use::Opens(OpenUse {
                covered_days: o.covered_days(i.now),
                opened: files.iter().filter(|f| used.contains_key(&f.name)).count() as i64,
                used: files
                    .iter()
                    .filter_map(|f| Some((f.name.clone(), used.get(&f.name)?)))
                    .map(|(n, u)| (n, u.sessions, u.last))
                    .collect(),
                never: files
                    .iter()
                    .filter(|f| !used.contains_key(&f.name))
                    .map(|f| f.name.clone())
                    .collect(),
                last: used.values().map(|u| u.last).max(),
            })
        }
    };
    let stale = match (&uses, i.opens.filter(|o| o.has(&s.store))) {
        (Use::Opens(u), Some(o)) if u.covered_days >= WINDOW_DAYS => {
            let used = o.uses(&s.store, i.now);
            let cutoff = i.now - WINDOW_DAYS * DAY_MS;
            Some(
                files
                    .iter()
                    .filter(|f| f.changed_at < cutoff && !used.contains_key(&f.name))
                    .map(|f| f.name.clone())
                    .collect(),
            )
        }
        _ => None,
    };
    let mut oversized: Vec<(String, i64)> = if s.indexed {
        files
            .iter()
            .filter(|f| f.bytes > OVERSIZED_BYTES)
            .map(|f| (f.name.clone(), f.bytes))
            .collect()
    } else {
        vec![]
    };
    oversized.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    Health {
        agent: i.agent.to_string(),
        agent_name: i.agent_name.to_string(),
        store: s.store.clone(),
        from: s.from.clone(),
        project_dir: s.project_dir.clone(),
        files: files.len() as i64,
        bytes: files.iter().map(|f| f.bytes).sum::<i64>()
            + raw.as_ref().map_or(0, |t| t.len() as i64),
        loaded,
        uses,
        recorded: s.recorded,
        stale,
        oversized,
        similar: if s.indexed {
            similar::pairs(&files)
        } else {
            Some(vec![])
        },
        links_checked: s.indexed && idx.is_some(),
        missing,
        unlisted,
        trend: trend::trend(i.readings, s.limit),
        complete,
    }
}

#[cfg(test)]
mod tests;
