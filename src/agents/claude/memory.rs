//! Claude Code's auto memory: where it is kept, and which of its files a session opened.
//!
//! **Where** (code.claude.com/docs/en/memory, "Storage location"): the folder `autoMemoryDirectory`
//! names in settings (an absolute path or one that starts with `~/`), the same for every project;
//! without it, each project's own `projects/<project>/memory/`. Auto memory can be off, by
//! `autoMemoryEnabled: false` or `CLAUDE_CODE_DISABLE_AUTO_MEMORY` in the settings' `env`; then
//! nothing is loaded and there is no store. Only the settings files in Claude's own folder are
//! read: a project's own `.claude/settings.json` can name another folder, and eye does not go
//! through every project's files to look.
//!
//! **What it loads:** the first 200 lines or 25 KB of `MEMORY.md`, the index, whichever comes
//! first. The messages Claude Code writes call the limit 24.4 KB, which is 25,000 bytes. Topic
//! files are not loaded at the start; the agent reads them when it needs them.
//!
//! **Opens**, counted in transcripts (`docs/agents.md`): a `Read` of a file of the store, a shell
//! command that reads one with `cat`, `head`, `tail`, `sed` (not `-i`), `grep`, `rg` and the like,
//! and the `file` attachment Claude Code adds when it puts a file into the context itself. Writes
//! and edits are not opens, nor is a listing of the folder.

use super::transcript::line_type;
use crate::agents::append_only::for_each_line;
use crate::agents::{MemoryLimit, MemoryOpen, MemoryStore};
use crate::tools::programs::programs;
use crate::util::iso_to_ms;
use anyhow::Result;
use regex::bytes::Regex;
use serde_json::Value;
use std::path::{Path, PathBuf};

/// The index, and what the agent reads of it.
const INDEX: &str = "MEMORY.md";
const LIMIT: MemoryLimit = MemoryLimit {
    lines: 200,
    bytes: 25_000,
};

/// The programs that read a file whose name they are given.
const READERS: [&str; 18] = [
    "cat", "head", "tail", "less", "more", "bat", "sed", "awk", "grep", "egrep", "fgrep", "rg",
    "wc", "nl", "cut", "diff", "jq", "strings",
];

fn read_json(path: &Path) -> Option<Value> {
    serde_json::from_slice(&std::fs::read(path).ok()?).ok()
}

/// What the settings in Claude's folder say, the local file over the shared one.
struct Settings(Vec<Value>);

impl Settings {
    fn read(dir: &Path) -> Settings {
        Settings(
            ["settings.local.json", "settings.json"]
                .iter()
                .filter_map(|f| read_json(&dir.join(f)))
                .collect(),
        )
    }

    fn get<'a>(&'a self, pointer: &str) -> Option<&'a Value> {
        self.0.iter().find_map(|v| v.pointer(pointer))
    }

    fn memory_off(&self) -> bool {
        let env = self.get("/env/CLAUDE_CODE_DISABLE_AUTO_MEMORY");
        self.get("/autoMemoryEnabled") == Some(&Value::Bool(false))
            || matches!(env, Some(Value::String(s)) if s == "1" || s == "true")
            || matches!(env, Some(Value::Bool(true)))
            || env.and_then(Value::as_i64) == Some(1)
    }
}

fn store(name: String, from: &str, dir: PathBuf, project_dir: Option<String>) -> MemoryStore {
    MemoryStore {
        store: name,
        from: from.to_string(),
        dir,
        project_dir,
        loaded: Some(INDEX.to_string()),
        indexed: true,
        limit: Some(LIMIT),
        opens: true,
        recorded: None,
    }
}

/// `-Users-max-code-app` as `code-app` for a home folder `/Users/max`: the folder of a project as
/// Claude Code writes it, without the home folder in front.
fn project_name(folder: &str, home: &Path) -> String {
    let home = home.to_string_lossy().replace(['/', '.'], "-");
    match folder.strip_prefix(&home) {
        Some("") => "home".to_string(),
        Some(rest) if rest.starts_with('-') => rest.trim_start_matches('-').to_string(),
        _ => folder.trim_start_matches('-').to_string(),
    }
}

/// The stores of the Claude Code folder `dir`, for the home folder `home`.
pub(super) fn stores(dir: &Path, home: &Path) -> Vec<MemoryStore> {
    let settings = Settings::read(dir);
    if settings.memory_off() {
        return vec![];
    }
    if let Some(chosen) = settings
        .get("/autoMemoryDirectory")
        .and_then(Value::as_str)
        .filter(|d| !d.is_empty())
    {
        let folder = crate::config::expand_tilde(chosen);
        return if folder.is_absolute() && folder.is_dir() {
            vec![store("memory index".into(), "global", folder, None)]
        } else {
            vec![]
        };
    }
    let Ok(rd) = std::fs::read_dir(dir.join("projects")) else {
        return vec![];
    };
    let mut out: Vec<MemoryStore> = rd
        .flatten()
        .filter_map(|e| {
            let memory = e.path().join("memory");
            let folder = e.file_name().to_string_lossy().into_owned();
            memory.join(INDEX).is_file().then(|| {
                store(
                    format!("memory of {}", project_name(&folder, home)),
                    "project",
                    memory,
                    Some(folder),
                )
            })
        })
        .collect();
    out.sort_by(|a, b| a.store.cmp(&b.store));
    out
}

/// The file of a store a path names, relative to its folder: the path is absolute, inside the
/// folder, and does not climb out of it.
fn file_in(path: &str, stores: &[MemoryStore]) -> Option<(usize, String)> {
    let p = Path::new(path);
    stores.iter().enumerate().find_map(|(i, s)| {
        let rel = p.strip_prefix(&s.dir).ok()?;
        let rel = rel.to_str()?;
        (!rel.is_empty() && !rel.split('/').any(|c| c == ".." || c == "."))
            .then(|| (i, rel.to_string()))
    })
}

/// A word of a shell line as a path, with the home folder written out: quotes and the first
/// `~/`, `$HOME/` or `${HOME}/` replaced. A word that holds a glob or a variable is no file.
fn as_path(word: &str, home: &str) -> Option<String> {
    let w = word.trim_matches(['"', '\'', '(', ')', ';', '`']);
    let w = w
        .strip_prefix("~/")
        .or_else(|| w.strip_prefix("$HOME/"))
        .or_else(|| w.strip_prefix("${HOME}/"))
        .map(|rest| format!("{home}/{rest}"))
        .unwrap_or_else(|| w.to_string());
    (w.starts_with('/') && !w.contains(['*', '?', '[', '{', '$'])).then_some(w)
}

/// The files of the stores a shell line reads. A line is a read when it runs a program that reads
/// its arguments, and a word is read when nothing redirects into it; a heredoc's text is not
/// looked at.
fn shell_reads(command: &str, stores: &[MemoryStore], home: &str) -> Vec<(usize, String)> {
    let head = command.split("<<").next().unwrap_or_default();
    let ran = programs(head).all;
    let in_place = head
        .split_whitespace()
        .any(|w| w == "--in-place" || (w.starts_with("-i") && !w.starts_with("--")));
    let reads = ran
        .iter()
        .any(|p| READERS.contains(&p.as_str()) && !(p == "sed" && in_place));
    if !reads {
        return vec![];
    }
    let mut out = vec![];
    let mut written = false;
    for w in head.split_whitespace() {
        let into = written || w.starts_with('>');
        written = matches!(w, ">" | ">>" | "1>" | "2>" | "&>");
        if into {
            continue;
        }
        if let Some(hit) = as_path(w, home).and_then(|p| file_in(&p, stores)) {
            if !out.contains(&hit) {
                out.push(hit);
            }
        }
    }
    out
}

/// What the records of one transcript line open. `line` is a whole JSON line.
fn line_opens(line: &[u8], stores: &[MemoryStore], home: &str) -> Vec<MemoryOpen> {
    let kind = line_type(line);
    if !matches!(kind, None | Some("attachment")) {
        return vec![];
    }
    let Ok(v) = serde_json::from_slice::<Value>(line) else {
        return vec![];
    };
    let Some(ts) = v
        .get("timestamp")
        .and_then(Value::as_str)
        .and_then(iso_to_ms)
    else {
        return vec![];
    };
    let mut files: Vec<(usize, String)> = vec![];
    match v.get("type").and_then(Value::as_str) {
        Some("attachment") => {
            let a = v.get("attachment");
            if a.and_then(|a| a.get("type")).and_then(Value::as_str) == Some("file") {
                files.extend(
                    a.and_then(|a| a.get("filename"))
                        .and_then(Value::as_str)
                        .and_then(|f| file_in(f, stores)),
                );
            }
        }
        Some("assistant") => {
            let blocks = v.pointer("/message/content").and_then(Value::as_array);
            for b in blocks.into_iter().flatten() {
                if b.get("type").and_then(Value::as_str) != Some("tool_use") {
                    continue;
                }
                match b.get("name").and_then(Value::as_str) {
                    Some("Read") => files.extend(
                        b.pointer("/input/file_path")
                            .and_then(Value::as_str)
                            .and_then(|f| file_in(f, stores)),
                    ),
                    Some("Bash") => {
                        if let Some(c) = b.pointer("/input/command").and_then(Value::as_str) {
                            files.extend(shell_reads(c, stores, home));
                        }
                    }
                    _ => {}
                }
            }
        }
        _ => {}
    }
    files
        .into_iter()
        .map(|(store, file)| MemoryOpen { ts, store, file })
        .collect()
}

/// The last two folders of a path, with a slash on each side, which any mention of a file of the
/// store has in it however the path is written (`~/.claude/memory/x.md`, `/Users/me/.claude/
/// memory/x.md`): what a line must hold to be worth parsing.
fn needle(dir: &Path) -> String {
    let parts: Vec<String> = dir
        .components()
        .rev()
        .take(2)
        .map(|c| c.as_os_str().to_string_lossy().into_owned())
        .collect();
    let tail: Vec<&str> = parts.iter().rev().map(String::as_str).collect();
    format!("{}/", tail.join("/"))
}

/// The files of the stores that the transcript at `path` opened, each time it did.
pub(super) fn opens(path: &Path, stores: &[MemoryStore], home: &Path) -> Result<Vec<MemoryOpen>> {
    let pattern = stores
        .iter()
        .map(|s| regex::escape(&needle(&s.dir)))
        .collect::<Vec<_>>()
        .join("|");
    if pattern.is_empty() {
        return Ok(vec![]);
    }
    let re = Regex::new(&pattern)?;
    let home = home.to_string_lossy();
    let mut out = vec![];
    for_each_line(path, 0, |line| {
        if re.is_match(line) {
            out.extend(line_opens(line, stores, &home));
        }
    })?;
    Ok(out)
}

#[cfg(test)]
mod tests;
