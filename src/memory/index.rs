//! The file an agent loads at the start of every session, measured the way the agent measures it:
//! its own front matter and block comments are not loaded and do not count, and what is past the
//! limit is dropped. The index is a list with one line per memory, each linking to the memory's
//! file; those links are what the rest of the report goes by. Nothing of the text is kept but the
//! link targets.

use crate::agents::MemoryLimit;
use regex::Regex;
use std::sync::LazyLock;

/// A list line that links to a file: `- [Title](file.md) — hook`.
static RE_ENTRY: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^\s*(?:[-*+]|\d+[.)])\s+\[[^\]]*\]\(\s*<?([^)\s>]+)").expect("static regex")
});

/// One memory the index lists.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// The file it links to, relative to the folder, as a clean path.
    pub file: String,
    /// Its line among the lines that load, counting from 1.
    pub line: i64,
}

/// What the agent would load of an index.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Index {
    /// The lines and bytes that count: everything but front matter and block comments.
    pub lines: i64,
    pub bytes: i64,
    /// What is left after the limit: the lines and bytes the agent reads.
    pub loaded_lines: i64,
    pub loaded_bytes: i64,
    pub entries: Vec<Entry>,
}

impl Index {
    /// The entries whose line is not loaded, in index order.
    pub fn cut(&self) -> impl Iterator<Item = &Entry> {
        self.entries.iter().filter(|e| e.line > self.loaded_lines)
    }
}

/// The lines of the text that load: the front matter at the very top and every block comment (a
/// line that starts a `<!--`, up to the line that ends it) are taken out. Each line keeps its
/// line end, so its length is its bytes.
fn loading_lines(raw: &str) -> Vec<&str> {
    let all: Vec<&str> = raw.split_inclusive('\n').collect();
    let start = if all.first().is_some_and(|l| l.trim_end() == "---") {
        all.iter()
            .skip(1)
            .position(|l| l.trim_end() == "---")
            .map_or(0, |end| end + 2)
    } else {
        0
    };
    let mut out = vec![];
    let mut in_comment = false;
    for l in &all[start..] {
        if in_comment || l.trim_start().starts_with("<!--") {
            // a comment ends on the line that closes it, which may be the line that opens it
            in_comment = !l.contains("-->");
        } else {
            out.push(*l);
        }
    }
    out
}

/// The file a link names, when it names a file of the folder: no address, no anchor-only link, no
/// way out of the folder.
fn target(link: &str) -> Option<String> {
    let link = link.split(['#', '?']).next().unwrap_or_default();
    if link.is_empty() || link.contains("://") || link.starts_with(['/', '~']) {
        return None;
    }
    let mut parts: Vec<&str> = vec![];
    for p in link.split('/') {
        match p {
            "" | "." => {}
            ".." => return None,
            p => parts.push(p),
        }
    }
    (!parts.is_empty() && !link.starts_with("mailto:")).then(|| parts.join("/"))
}

/// The file an index line links to, when the line is a list entry that names a file of the folder.
pub(super) fn entry_target(line: &str) -> Option<String> {
    RE_ENTRY
        .captures(line)
        .and_then(|c| target(c.get(1).map_or("", |m| m.as_str())))
}

/// Measure an index. Without a limit everything loads.
pub fn parse(raw: &str, limit: Option<MemoryLimit>) -> Index {
    let lines = loading_lines(raw);
    let mut idx = Index {
        lines: lines.len() as i64,
        bytes: lines.iter().map(|l| l.len() as i64).sum(),
        ..Index::default()
    };
    let mut dropping = false;
    for (i, l) in lines.iter().enumerate() {
        let n = i as i64 + 1;
        let fits = limit
            .is_none_or(|lim| n <= lim.lines && idx.loaded_bytes + l.len() as i64 <= lim.bytes);
        if !fits {
            dropping = true;
        }
        if !dropping {
            idx.loaded_lines = n;
            idx.loaded_bytes += l.len() as i64;
        }
        if let Some(file) = entry_target(l) {
            idx.entries.push(Entry { file, line: n });
        }
    }
    idx
}

#[cfg(test)]
mod tests;
