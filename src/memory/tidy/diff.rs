//! What the copy changed, file by file. `stat` is the short form kept with the run (names and line
//! counts); `show` is the diff itself, which holds the text of memories and is built only when the
//! person asks for it (`eye memory tidy diff`, SHOW DIFF on the board).

use super::tree::Tree;
use crate::memory::folder;
use std::path::Path;

/// A file with more lines than this on either side is not compared line by line.
const MAX_LINES: usize = 3_000;
/// Diff lines shown for one file, and for all files together.
const FILE_LINES: usize = 400;
const TOTAL_LINES: usize = 2_000;

fn text(dir: &Path, name: &str) -> String {
    folder::read_text(&dir.join(name)).unwrap_or_default()
}

/// The names that differ and how: `(name, what)` with what `changed`, `new` or `removed`.
fn changes(live: &Tree, copy: &Tree) -> Vec<(String, &'static str)> {
    let mut out: Vec<(String, &'static str)> = vec![];
    for (n, e) in &copy.files {
        match live.files.get(n) {
            None => out.push((n.clone(), "new")),
            Some(l) if l.hash != e.hash => out.push((n.clone(), "changed")),
            Some(_) => {}
        }
    }
    for n in live.files.keys().filter(|n| !copy.files.contains_key(*n)) {
        out.push((n.clone(), "removed"));
    }
    out.sort();
    out
}

/// `+4 -35`, or nothing when the file is too long to compare.
fn counts(old: &str, new: &str) -> Option<(usize, usize)> {
    if old.lines().count() > MAX_LINES || new.lines().count() > MAX_LINES {
        return None;
    }
    let d = crate::files::line_diff(old, new);
    let plus = d.iter().filter(|l| l.starts_with('+')).count();
    Some((plus, d.len() - plus))
}

/// One line per changed file, with how many lines were added and removed. Names and numbers only.
pub fn stat(live_dir: &Path, copy_dir: &Path, live: &Tree, copy: &Tree) -> String {
    changes(live, copy)
        .into_iter()
        .map(|(n, what)| {
            let old = if what == "new" {
                String::new()
            } else {
                text(live_dir, &n)
            };
            let new = if what == "removed" {
                String::new()
            } else {
                text(copy_dir, &n)
            };
            match counts(&old, &new) {
                Some((p, m)) => format!("{what:<8} {n}  +{p} -{m} lines"),
                None => format!("{what:<8} {n}"),
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// The diff, in the form `files::line_diff` writes: each added line as `+ n: text`, each removed one
/// as `- n: text`.
pub fn show(live_dir: &Path, copy_dir: &Path, live: &Tree, copy: &Tree) -> String {
    let mut out: Vec<String> = vec![];
    for (n, what) in changes(live, copy) {
        if out.len() >= TOTAL_LINES {
            out.push("… more files differ; the rest is not shown".into());
            break;
        }
        out.push(format!("--- {n} ({what})"));
        let old = if what == "new" {
            String::new()
        } else {
            text(live_dir, &n)
        };
        let new = if what == "removed" {
            String::new()
        } else {
            text(copy_dir, &n)
        };
        if counts(&old, &new).is_none() {
            out.push("(too long to compare line by line)".into());
            continue;
        }
        let d = crate::files::line_diff(&old, &new);
        let more = d.len().saturating_sub(FILE_LINES);
        out.extend(d.into_iter().take(FILE_LINES));
        if more > 0 {
            out.push(format!("… {more} more lines"));
        }
    }
    if out.is_empty() {
        out.push("The copy is the same as the folder.".into());
    }
    out.join("\n")
}
