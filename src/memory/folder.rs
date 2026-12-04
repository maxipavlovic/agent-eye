//! The files of a memory store, read once to measure them. Of each file eye keeps its name, size,
//! when it last changed, its `type` and the set of words it uses (hashed, for the duplicate check);
//! the text itself is dropped as soon as it has been measured.

use crate::util::{iso_to_ms, mtime_ms};
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::io::Read;
use std::path::Path;

/// Deepest folder looked into, and the most files read, so a folder that is not a memory store
/// cannot hold the report up.
const MAX_DEPTH: usize = 3;
const MAX_FILES: usize = 5_000;
/// Words shorter than this are not compared.
const MIN_WORD: usize = 3;
/// The most of one file that is read: a memory is a note, and what is far past this is not one.
pub const MAX_READ: u64 = 8 << 20;

/// The first `MAX_READ` bytes of a file, as text.
pub fn read_text(path: &Path) -> Option<String> {
    let mut bytes = vec![];
    std::fs::File::open(path)
        .ok()?
        .take(MAX_READ)
        .read_to_end(&mut bytes)
        .ok()?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

/// One memory file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct File {
    /// Its path in the store, with `/` between folders.
    pub name: String,
    pub bytes: i64,
    /// When it last changed, Unix ms: the later of the file's time and the `modified` its front
    /// matter records (a copy of the folder resets the first; the agent writes the second).
    pub changed_at: i64,
    /// What kind of memory the front matter says it is (`feedback`, `project`).
    pub kind: Option<String>,
    /// The distinct words of its body, hashed and sorted.
    pub words: Vec<u64>,
}

/// The `type` and `modified` of a file's front matter, and where its body starts.
pub(super) fn front_matter(text: &str) -> (Option<String>, Option<i64>, &str) {
    let mut lines = text.split_inclusive('\n');
    let Some(first) = lines.next().filter(|l| l.trim_end() == "---") else {
        return (None, None, text);
    };
    let (mut kind, mut modified) = (None, None);
    let mut used = first.len();
    for l in lines {
        used += l.len();
        if l.trim_end() == "---" {
            return (kind, modified, &text[used..]);
        }
        // `type` and `modified` sit at the top or, as Claude Code writes them, under `metadata:`
        match l
            .split_once(':')
            .map(|(k, v)| (k.trim(), v.trim().trim_matches(['"', '\''])))
        {
            Some(("type", v)) => kind = Some(v.to_string()),
            Some(("modified", v)) => modified = timestamp(v),
            _ => {}
        }
    }
    // an unclosed fence is no front matter
    (None, None, text)
}

/// A time as the front matter writes it: a full ISO 8601 time or a bare day.
fn timestamp(v: &str) -> Option<i64> {
    iso_to_ms(v).or_else(|| iso_to_ms(&format!("{v}T00:00:00Z")))
}

/// The distinct words of a text, hashed and sorted.
fn words(body: &str) -> Vec<u64> {
    let mut out: Vec<u64> = body
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| w.chars().count() >= MIN_WORD)
        .map(|w| {
            let mut h = DefaultHasher::new();
            w.to_lowercase().hash(&mut h);
            h.finish()
        })
        .collect();
    out.sort_unstable();
    out.dedup();
    out
}

/// The files of the folder, but the one named `skip` (the file the agent loads), sorted by name.
/// Links and hidden files are left out. False in the second place when the folder held more than
/// is read.
pub fn read(dir: &Path, skip: Option<&str>) -> (Vec<File>, bool) {
    let mut out = vec![];
    let mut complete = true;
    walk(dir, "", 0, skip, &mut out, &mut complete);
    out.sort_by(|a, b| a.name.cmp(&b.name));
    (out, complete)
}

fn walk(
    dir: &Path,
    prefix: &str,
    depth: usize,
    skip: Option<&str>,
    out: &mut Vec<File>,
    complete: &mut bool,
) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    for e in rd.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        let rel = format!("{prefix}{name}");
        let Ok(md) = e.path().symlink_metadata() else {
            continue;
        };
        if name.starts_with('.') || md.file_type().is_symlink() {
            continue;
        }
        if md.is_dir() {
            if depth < MAX_DEPTH {
                walk(
                    &e.path(),
                    &format!("{rel}/"),
                    depth + 1,
                    skip,
                    out,
                    complete,
                );
            }
            continue;
        }
        if !md.is_file() || !name.ends_with(".md") || skip == Some(rel.as_str()) {
            continue;
        }
        if out.len() >= MAX_FILES {
            *complete = false;
            return;
        }
        let Some(text) = read_text(&e.path()) else {
            continue;
        };
        let (kind, modified, body) = front_matter(&text);
        out.push(File {
            name: rel,
            bytes: md.len() as i64,
            changed_at: mtime_ms(&md).max(modified.unwrap_or(0)),
            kind: kind.filter(|k| !k.is_empty()),
            words: words(body),
        });
    }
}

#[cfg(test)]
mod tests;
