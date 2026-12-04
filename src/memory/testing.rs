//! A memory folder for the tests, in the shape Claude Code writes (counted on a real folder): an
//! index `MEMORY.md` with `##` sections and one `- [Title](file.md) — hook` line per memory, and
//! one topic file each, with front matter (`name`, `description`, and under `metadata:` the
//! `type`, `node_type`, `originSessionId` and `modified`). The text is made up. Every body and
//! hook holds [`CANARY`], so a test can look for it in anything that must not carry text.

use crate::agents::{MemoryLimit, MemoryStore};
use std::path::Path;

/// A word that is in the text of every made-up memory and must never appear in an output.
pub const CANARY: &str = "zebracanary";

/// What Claude Code reads of its index.
pub const LIMIT: MemoryLimit = MemoryLimit {
    lines: 200,
    bytes: 25_000,
};

/// The text of a topic file: front matter in the real shape, then a body of `words` distinct words
/// that start with `seed`, so two files with different seeds share none.
pub fn topic(kind: &str, modified: Option<&str>, seed: &str, words: usize) -> String {
    let mut s = String::from("---\nname: made up\ndescription: a made-up note\nmetadata:\n");
    s += &format!("  type: {kind}\n  node_type: memory\n  originSessionId: 0000\n");
    if let Some(m) = modified {
        s += &format!("  modified: {m}\n");
    }
    s += "---\n\n";
    s += &format!("{CANARY} body\n");
    for i in 0..words {
        s += &format!("{seed}{i} ");
    }
    s.push('\n');
    s
}

/// One index line of a memory.
pub fn index_line(file: &str) -> String {
    format!("- [Note {file}](./{file}) — {CANARY} hook\n")
}

/// A store the tests can hand to the report: Claude's shape, with the index file `MEMORY.md`.
pub fn store(dir: &Path) -> MemoryStore {
    MemoryStore {
        store: "memory index".into(),
        from: "global".into(),
        dir: dir.to_path_buf(),
        project_dir: None,
        loaded: Some("MEMORY.md".into()),
        indexed: true,
        limit: Some(LIMIT),
        opens: true,
        recorded: None,
    }
}

/// Write an index from sections of memories, and each memory's file: `(file, kind)` under a
/// heading. The files are in `dir`.
pub fn write_store(dir: &Path, sections: &[(&str, &[(&str, &str)])]) {
    std::fs::create_dir_all(dir).unwrap();
    let mut index = String::new();
    for (heading, notes) in sections {
        index += &format!("## {heading}\n");
        for (file, kind) in *notes {
            index += &index_line(file);
            std::fs::write(
                dir.join(file),
                topic(kind, None, &file.replace(['-', '.'], ""), 40),
            )
            .unwrap();
        }
        index.push('\n');
    }
    std::fs::write(dir.join("MEMORY.md"), index).unwrap();
}

/// Set a file's modification time to `ms` (Unix ms).
pub fn touch(path: &Path, ms: i64) {
    let t = std::time::UNIX_EPOCH + std::time::Duration::from_millis(ms as u64);
    std::fs::File::options()
        .write(true)
        .open(path)
        .unwrap()
        .set_modified(t)
        .unwrap();
}

/// Every string in a JSON value, keys included, to look for text in.
pub fn strings(v: &serde_json::Value) -> Vec<String> {
    match v {
        serde_json::Value::String(s) => vec![s.clone()],
        serde_json::Value::Array(a) => a.iter().flat_map(strings).collect(),
        serde_json::Value::Object(o) => o
            .iter()
            .flat_map(|(k, v)| std::iter::once(k.clone()).chain(strings(v)))
            .collect(),
        _ => vec![],
    }
}

/// 4 December 2026, noon UTC: the "now" of the tests.
pub const NOW: i64 = 1_796_385_600_000;
pub const DAY_MS: i64 = 86_400_000;

/// A Claude Code folder whose settings point at a memory folder, with an eye database.
pub struct World {
    pub tmp: tempfile::TempDir,
    /// Claude Code's folder.
    pub dir: std::path::PathBuf,
    /// The memory folder the settings name.
    pub mem: std::path::PathBuf,
    pub db: crate::db::Db,
}

impl World {
    pub fn new() -> World {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("claude");
        let mem = tmp.path().join("memory");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::create_dir_all(&mem).unwrap();
        std::fs::write(
            dir.join("settings.json"),
            serde_json::json!({"autoMemoryDirectory": mem}).to_string(),
        )
        .unwrap();
        let db = crate::db::Db::open(&tmp.path().join("eye.db")).unwrap();
        World { tmp, dir, mem, db }
    }

    pub fn agent(&self) -> crate::agents::claude::Claude {
        crate::agents::claude::Claude::new(self.dir.clone())
    }

    /// A session's transcript of these lines, last written at `mtime`.
    pub fn transcript(
        &self,
        project: &str,
        session: &str,
        lines: &[String],
        mtime: i64,
    ) -> std::path::PathBuf {
        let p = self
            .dir
            .join("projects")
            .join(project)
            .join(format!("{session}.jsonl"));
        write_lines(&p, lines, mtime);
        p
    }

    /// A sub-agent's transcript of a session.
    pub fn subagent(&self, project: &str, session: &str, id: &str, lines: &[String], mtime: i64) {
        let p = self
            .dir
            .join("projects")
            .join(project)
            .join(session)
            .join("subagents")
            .join(format!("{id}.jsonl"));
        write_lines(&p, lines, mtime);
    }
}

fn write_lines(p: &Path, lines: &[String], mtime: i64) {
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(
        p,
        lines.iter().map(|l| format!("{l}\n")).collect::<String>(),
    )
    .unwrap();
    touch(p, mtime);
}

fn iso(ms: i64) -> String {
    jiff::Timestamp::from_millisecond(ms).unwrap().to_string()
}

/// The record of a `Read` of `path` at `ms`, in the shape Claude Code writes.
pub fn read_record(ms: i64, path: &Path) -> String {
    serde_json::json!({"parentUuid": null, "isSidechain": false, "type": "assistant",
        "message": {"role": "assistant", "content": [{"type": "tool_use", "id": "toolu_1",
            "name": "Read", "input": {"file_path": path}}]}, "timestamp": iso(ms)})
    .to_string()
}

/// The record of a shell command at `ms`.
pub fn shell_record(ms: i64, command: &str) -> String {
    serde_json::json!({"parentUuid": null, "isSidechain": false, "type": "assistant",
        "message": {"role": "assistant", "content": [{"type": "tool_use", "id": "toolu_2",
            "name": "Bash", "input": {"command": command}}]}, "timestamp": iso(ms)})
    .to_string()
}

/// The record of a `Write` of `path` at `ms`.
pub fn write_record(ms: i64, path: &Path) -> String {
    serde_json::json!({"parentUuid": null, "isSidechain": false, "type": "assistant",
        "message": {"role": "assistant", "content": [{"type": "tool_use", "id": "toolu_3",
            "name": "Write", "input": {"file_path": path, "content": CANARY}}]}, "timestamp": iso(ms)})
    .to_string()
}
