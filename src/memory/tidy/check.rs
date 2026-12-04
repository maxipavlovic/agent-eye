//! Did the run keep to the rules? The agent proposes a copy; this compares the copy with the folder
//! it was made from and says, by file name, what the copy broke. It is what makes "never change
//! what a memory says" a thing eye checks, not a thing it hopes for: APPLY refuses a copy that
//! breaks one. The text of the files is read to compare it and dropped; only names and counts come
//! out.
//!
//! What a copy may do, and nothing else:
//! - change the index: move its entries, shorten an entry's text, drop a heading, and take an
//!   entry out into `archive-<day>.md` when its file was offered as stale;
//! - add `archive-<day>.md` (the taken-out entries and headings only);
//! - split a topic file: the current file and a new `<name>-history.md` hold, between them, exactly
//!   the lines of the old file, and the current one is smaller;
//! - remove a file whose body is the same as another file's that stays.

use super::record::{Problem, Record};
use super::tree::Tree;
use crate::memory::{folder, index};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::Path;

/// What the comparison found.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Verdict {
    pub problems: Vec<Problem>,
    /// Entries taken out into the archive file.
    pub moved: i64,
    /// Entries that kept a place in the index but not their place in line.
    pub reordered: i64,
    pub shortened: i64,
    pub split: Vec<String>,
    pub merged: Vec<String>,
    pub archive: Option<String>,
}

fn problem(file: &str, kind: &str) -> Problem {
    Problem {
        file: file.to_string(),
        kind: kind.to_string(),
    }
}

fn text(dir: &Path, name: &str) -> String {
    folder::read_text(&dir.join(name)).unwrap_or_default()
}

/// The lines of a file's body (what follows the front matter), trimmed, without the blank ones.
fn body_lines(text: &str) -> Vec<String> {
    let (_, _, body) = folder::front_matter(text);
    body.lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .map(String::from)
        .collect()
}

/// A body as one string, for the duplicate test.
fn body_key(text: &str) -> String {
    body_lines(text).join("\n")
}

/// One line of an index: the file it links to, when it is an entry, and its text.
struct Line {
    target: Option<String>,
    text: String,
}

fn index_lines(text: &str) -> Vec<Line> {
    text.lines()
        .map(|l| Line {
            target: index::entry_target(l),
            text: l.trim_end().to_string(),
        })
        .collect()
}

/// The entries of an index in order, as (file, text).
fn entries(lines: &[Line]) -> Vec<(&str, &str)> {
    lines
        .iter()
        .filter_map(|l| Some((l.target.as_deref()?, l.text.as_str())))
        .collect()
}

/// The lines that are not entries, trimmed, without the blank ones, counted.
fn prose(lines: &[Line]) -> BTreeMap<&str, usize> {
    let mut m = BTreeMap::new();
    for l in lines.iter().filter(|l| l.target.is_none()) {
        let t = l.text.trim();
        if !t.is_empty() {
            *m.entry(t).or_default() += 1;
        }
    }
    m
}

/// Length of the longest strictly increasing run of the numbers, in order.
fn longest_increasing(v: &[usize]) -> usize {
    let mut tails: Vec<usize> = vec![];
    for &x in v {
        match tails.binary_search(&x) {
            Ok(_) => {}
            Err(i) if i == tails.len() => tails.push(x),
            Err(i) => tails[i] = x,
        }
    }
    tails.len()
}

/// A split of `cur` into itself and `hist` is whole when the two together hold exactly the lines
/// the file had, and the current one is smaller.
fn split_whole(old: &str, cur: &str, hist: &str, old_bytes: u64, cur_bytes: u64) -> bool {
    let set = |t: &str| body_lines(t).into_iter().collect::<BTreeSet<_>>();
    let (o, c, h) = (set(old), set(cur), set(hist));
    let union: BTreeSet<_> = c.union(&h).cloned().collect();
    cur_bytes < old_bytes && union == o
}

/// Compare the copy with the folder it was made from.
pub fn compare(
    live_dir: &Path,
    copy_dir: &Path,
    live: &Tree,
    copy: &Tree,
    rec: &Record,
) -> Verdict {
    let mut v = Verdict::default();
    let index_file = rec.index_file.as_deref();
    let archive_name = format!("archive-{}.md", rec.day);
    let is_index = |n: &str| Some(n) == index_file;

    let mut removed: Vec<&str> = vec![];
    let mut changed: Vec<&str> = vec![];
    let mut added: Vec<&str> = vec![];
    for (n, e) in &live.files {
        if is_index(n) {
            continue;
        }
        match copy.files.get(n) {
            None => removed.push(n),
            Some(c) if c.hash != e.hash => changed.push(n),
            Some(_) => {}
        }
    }
    for n in copy.files.keys() {
        if !is_index(n) && !live.files.contains_key(n) {
            added.push(n);
        }
    }

    // splits: a changed file and its new history file
    for h in added.clone() {
        let Some(stem) = h.strip_suffix("-history.md") else {
            continue;
        };
        let cur = format!("{stem}.md");
        if !changed.contains(&cur.as_str()) {
            continue;
        }
        let whole = split_whole(
            &text(live_dir, &cur),
            &text(copy_dir, &cur),
            &text(copy_dir, h),
            live.files[&cur].bytes,
            copy.files[&cur].bytes,
        );
        added.retain(|a| *a != h);
        changed.retain(|c| *c != cur);
        if whole {
            v.split.push(cur);
        } else {
            v.problems.push(problem(&cur, "rewrote"));
        }
    }
    let archived = added.contains(&archive_name.as_str());
    if archived {
        added.retain(|a| *a != archive_name);
        v.archive = Some(archive_name.clone());
    }
    for n in &added {
        v.problems.push(problem(n, "new_file"));
    }
    for n in &changed {
        v.problems.push(problem(n, "rewrote"));
    }

    // removed files must be copies of a file that stays
    let staying: HashMap<String, &str> = copy
        .files
        .keys()
        .filter(|n| !is_index(n))
        .map(|n| (body_key(&text(copy_dir, n)), n.as_str()))
        .collect();
    let mut merged: BTreeSet<&str> = BTreeSet::new();
    for n in &removed {
        let key = body_key(&text(live_dir, n));
        if !key.is_empty() && staying.contains_key(&key) {
            merged.insert(n);
            v.merged.push((*n).to_string());
        } else {
            v.problems.push(problem(n, "deleted"));
        }
    }

    if let Some(idx) = index_file {
        compare_index(
            idx, live_dir, copy_dir, live, copy, rec, archived, &merged, &mut v,
        );
    }
    v.problems
        .sort_by(|a, b| (&a.file, &a.kind).cmp(&(&b.file, &b.kind)));
    v.problems.dedup();
    v
}

#[allow(clippy::too_many_arguments)]
fn compare_index(
    idx: &str,
    live_dir: &Path,
    copy_dir: &Path,
    live: &Tree,
    copy: &Tree,
    rec: &Record,
    archived: bool,
    merged: &BTreeSet<&str>,
    v: &mut Verdict,
) {
    if !copy.files.contains_key(idx) {
        v.problems.push(problem(idx, "deleted"));
        return;
    }
    let (live_text, copy_text) = (text(live_dir, idx), text(copy_dir, idx));
    let (li, ci) = (index_lines(&live_text), index_lines(&copy_text));
    let (le, ce) = (entries(&li), entries(&ci));
    let count = |e: &[(&str, &str)]| {
        let mut m: BTreeMap<String, usize> = BTreeMap::new();
        for (t, _) in e {
            *m.entry((*t).to_string()).or_default() += 1;
        }
        m
    };
    let (live_n, copy_n) = (count(&le), count(&ce));

    // the archive: entries of the index, as they were or shorter, and headings
    let arc_name = format!("archive-{}.md", rec.day);
    let arc_text = if archived {
        text(copy_dir, &arc_name)
    } else {
        String::new()
    };
    let arc = index_lines(&arc_text);
    let mut arc_targets: BTreeSet<&str> = BTreeSet::new();
    for l in &arc {
        match &l.target {
            Some(t) => {
                let was = le.iter().find(|(lt, _)| lt == t);
                match was {
                    Some((_, wt)) if l.text.trim().len() <= wt.trim().len() => {
                        arc_targets.insert(t);
                    }
                    _ => v.problems.push(problem(t, "new_entry")),
                }
            }
            None => {
                let t = l.text.trim();
                if !t.is_empty() && !t.starts_with('#') {
                    v.problems.push(problem(&arc_name, "index_prose"));
                }
            }
        }
    }

    for (t, n) in &live_n {
        let now = copy_n.get(t).copied().unwrap_or(0);
        if now >= *n {
            continue;
        }
        if arc_targets.contains(t.as_str()) {
            v.moved += (*n - now) as i64;
            if !rec.stale.iter().any(|s| s == t) {
                v.problems.push(problem(t, "retired_live"));
            }
        } else if !merged.contains(t.as_str()) {
            v.problems.push(problem(t, "lost_entry"));
        }
    }
    for (t, n) in &copy_n {
        if *n > live_n.get(t).copied().unwrap_or(0) {
            v.problems.push(problem(t, "new_entry"));
        }
        if !copy.files.contains_key(t) && live.files.contains_key(t) {
            v.problems.push(problem(t, "broken_link"));
        }
    }

    // the same entry, in the copy and the folder: shorter, or the same
    let mut first_live: HashMap<&str, &str> = HashMap::new();
    for (t, x) in &le {
        first_live.entry(t).or_insert(x);
    }
    let mut seen: BTreeSet<&str> = BTreeSet::new();
    for (t, x) in &ce {
        if !seen.insert(t) {
            continue;
        }
        let Some(was) = first_live.get(t) else {
            continue;
        };
        if x.trim() == was.trim() {
            continue;
        }
        if x.trim().len() < was.trim().len() {
            v.shortened += 1;
        } else {
            v.problems.push(problem(t, "index_text"));
        }
    }

    // order of the entries both indexes keep
    let live_order: Vec<&str> = le
        .iter()
        .map(|(t, _)| *t)
        .filter(|t| copy_n.contains_key(*t))
        .collect();
    let place: HashMap<&str, usize> = live_order
        .iter()
        .enumerate()
        .map(|(i, t)| (*t, i))
        .collect();
    let copy_order: Vec<usize> = ce
        .iter()
        .filter_map(|(t, _)| place.get(t).copied())
        .collect();
    v.reordered = (copy_order.len() - longest_increasing(&copy_order)) as i64;

    // headings and other lines: only ones the folder's index had
    let (lp, cp) = (prose(&li), prose(&ci));
    if cp.iter().any(|(t, n)| *n > lp.get(t).copied().unwrap_or(0)) {
        v.problems.push(problem(idx, "index_prose"));
    }
}

#[cfg(test)]
mod tests;
