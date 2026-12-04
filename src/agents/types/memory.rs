//! An agent's stores of memory and the files of them a session opened.

use std::path::PathBuf;

/// How much of a memory store's loaded file the agent reads at the start of a session; what is
/// past either limit is dropped.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MemoryLimit {
    pub lines: i64,
    pub bytes: i64,
}

/// What an agent records about the use of its memories itself (Codex: `usage_count` and
/// `last_usage` of each memory), where eye then does not have to look for it in transcripts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RecordedUse {
    /// How many memories the agent keeps use for.
    pub memories: i64,
    /// How many of them were never used.
    pub never_used: i64,
    /// When the last one was used, Unix ms.
    pub last_used: Option<i64>,
}

/// One store of an agent's memory: a folder the agent keeps notes in across sessions.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MemoryStore {
    /// A name only (`memory index`, `memory of connect`); never a path. Unique within the agent.
    pub store: String,
    /// `global` for a folder the user chose and every project shares, `project` for the agent's
    /// own folder of one project.
    pub from: String,
    /// The folder. It stays in the process: no table, API field or log holds it.
    pub dir: PathBuf,
    /// The project folder the store belongs to (the name of the agent's own folder for it), for a
    /// `project` store.
    pub project_dir: Option<String>,
    /// The file in `dir` the agent loads at the start of every session, if it loads one.
    pub loaded: Option<String>,
    /// Is `loaded` an index of the folder: one line per memory, linking to its file?
    pub indexed: bool,
    /// What the agent documents it reads of `loaded`; None where it names no limit.
    pub limit: Option<MemoryLimit>,
    /// Can eye see in the transcripts which files of the store a session opened
    /// (`Agent::memory_opens`)?
    pub opens: bool,
    /// The use the agent records itself.
    pub recorded: Option<RecordedUse>,
}

/// A session opened one file of a memory store: it read the file, or the agent put it into the
/// context. A name only, never the path or what was read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MemoryOpen {
    /// When, Unix ms.
    pub ts: i64,
    /// The store, by its position in the list the adapter was given.
    pub store: usize,
    /// The file, relative to the store's folder.
    pub file: String,
}
