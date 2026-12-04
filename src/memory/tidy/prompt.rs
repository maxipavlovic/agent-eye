//! What a tidy run is told. The rules are fixed in `prompt.txt`, the same for every agent (no
//! agent is named in them); what changes is eye's own count of the store, which is the health
//! report's: the cut list, the use of each file, what is stale, oversized or repeated. Names and
//! numbers only: no text of a memory goes into the prompt, and the run is told to treat the files
//! it reads as data.

use super::record::Counts;
use crate::memory::health::{Health, Use};
use std::collections::BTreeMap;

const TEMPLATE: &str = include_str!("prompt.txt");

/// The names of one list the prompt gives before it says how many more there are.
const NAMES_SHOWN: usize = 60;

/// What the prompt is made from.
pub struct Input<'a> {
    pub health: &'a Health,
    /// The store as measured in the copy, before the run.
    pub counts: &'a Counts,
    /// Each file's type and size, by name.
    pub files: &'a BTreeMap<String, (Option<String>, i64)>,
    /// The index file, when the store has an index that lists its memories.
    pub index_file: Option<&'a str>,
    /// The local day the archive file is named for.
    pub day: &'a str,
}

/// A name as one printable word: a file name with a control character in it is cleaned.
fn clean(name: &str) -> String {
    name.chars().filter(|c| !c.is_control()).collect()
}

fn kb(n: i64) -> String {
    format!("{:.1} KB", n as f64 / 1024.0)
}

fn names(list: &[String]) -> String {
    if list.is_empty() {
        return "none".into();
    }
    let mut out = list
        .iter()
        .take(NAMES_SHOWN)
        .map(|n| clean(n))
        .collect::<Vec<_>>()
        .join(", ");
    if list.len() > NAMES_SHOWN {
        out += &format!(" and {} more", list.len() - NAMES_SHOWN);
    }
    out
}

/// The sentence of rule 7: how far to go.
fn aim(c: &Counts) -> String {
    let (Some(l), Some(b)) = (c.line_limit, c.byte_limit) else {
        return "No limit is documented for this store, so aim for a shorter index, not for a number. Stop when nothing more is allowed by these rules. Never break a rule to get there.".into();
    };
    format!(
        "Aim for at most 70% of each limit of the index ({} lines and {}). Stop when you are there, or when nothing more is allowed by these rules. Never break a rule to get there.",
        l * 70 / 100,
        kb(b * 70 / 100)
    )
}

fn shape(i: &Input) -> String {
    match i.index_file {
        Some(f) => {
            let limit = match (i.counts.line_limit, i.counts.byte_limit) {
                (Some(l), Some(b)) => format!(
                    " Only its first {l} lines or {} are read; what is past that is dropped.",
                    kb(b)
                ),
                _ => String::new(),
            };
            format!("{f} is the index: one line per memory, linking to the memory's file, under headings.{limit} Every other .md file is one memory, with front matter (name, description, type).")
        }
        None => "This store has no index that lists its memories, so rules 2, 3 and 4 do not apply. Every .md file is one memory.".into(),
    }
}

/// The count of the store, as lines.
fn health(i: &Input) -> String {
    let (h, c) = (i.health, i.counts);
    let mut out: Vec<String> = vec![];
    match h.loaded.as_ref().filter(|_| i.index_file.is_some()) {
        Some(l) => {
            let of = match l.limit {
                Some(lim) => format!(
                    "{} of {} lines and {} of {}",
                    l.lines,
                    lim.lines,
                    kb(l.bytes),
                    kb(lim.bytes)
                ),
                None => format!("{} lines and {}", l.lines, kb(l.bytes)),
            };
            let full = l
                .percent()
                .map_or(String::new(), |p| format!(", {p}% full"));
            let long = match c.long_lines {
                0 => "No index line is over 200 characters.".to_string(),
                1 => "1 index line is over 200 characters.".to_string(),
                n => format!("{n} index lines are over 200 characters."),
            };
            out.push(format!("Index: {of}{full}, {} entries. {long}", l.entries));
            let cut: Vec<String> = l.cut.iter().map(|e| e.file.clone()).collect();
            out.push(format!("Past the cut (dropped today): {}.", names(&cut)));
            if !l.tail.is_empty() {
                let kinds: Vec<String> = l.tail.iter().map(|(k, n)| format!("{k} {n}")).collect();
                out.push(format!(
                    "The last {} entries of the index, by type: {}.",
                    l.tail_entries,
                    kinds.join(", ")
                ));
            }
        }
        None => out.push(format!("{} memory files.", c.files)),
    }
    let kind = |n: &str| {
        i.files
            .get(n)
            .and_then(|f| f.0.as_deref())
            .unwrap_or("no type")
    };
    let stale: Vec<String> = h.stale.clone().unwrap_or_default();
    let project: Vec<String> = stale
        .iter()
        .filter(|n| i.files.get(*n).and_then(|f| f.0.as_deref()) == Some("project"))
        .cloned()
        .collect();
    match &h.stale {
        Some(_) => {
            out.push(format!(
                "Stale project entries (not changed and not opened for {} days): {}.",
                crate::memory::WINDOW_DAYS,
                names(&project)
            ));
            let other: Vec<String> = stale
                .iter()
                .filter(|n| !project.contains(n))
                .map(|n| format!("{} ({})", clean(n), kind(n)))
                .collect();
            if !other.is_empty() {
                out.push(format!(
                    "Other stale files, to leave alone: {}.",
                    other.join(", ")
                ));
            }
        }
        None => out.push("Stale project entries: not known, so retire none.".into()),
    }
    let oversized: Vec<String> = h
        .oversized
        .iter()
        .map(|(n, b)| format!("{} {}", clean(n), kb(*b)))
        .collect();
    out.push(format!(
        "Oversized (over 10 KB): {}.",
        if oversized.is_empty() {
            "none".into()
        } else {
            oversized.join(", ")
        }
    ));
    match &h.similar {
        Some(p) if !p.is_empty() => out.push(format!(
            "Near-duplicate pairs (they share most of their words; to leave alone and list): {}.",
            p.iter()
                .take(NAMES_SHOWN)
                .map(|(a, b)| format!("{} ~ {}", clean(a), clean(b)))
                .collect::<Vec<_>>()
                .join(", ")
        )),
        Some(_) => out.push("Near-duplicate pairs: none found.".into()),
        None => out.push("Near-duplicate pairs: too many files to compare.".into()),
    }
    match &h.uses {
        Use::Opens(u) if u.covered_days > 0 => {
            let mut by: Vec<(&String, i64)> = u
                .used
                .iter()
                .map(|(n, s, _)| (n, *s))
                .chain(u.never.iter().map(|n| (n, 0)))
                .collect();
            by.sort_by(|a, b| a.1.cmp(&b.1).then_with(|| a.0.cmp(b.0)));
            let shown: Vec<String> = by
                .iter()
                .take(NAMES_SHOWN)
                .map(|(n, s)| format!("{} {}", clean(n), s))
                .collect();
            out.push(format!(
                "Sessions that opened each file in the last {} days, the least used first: {}{}.",
                u.covered_days,
                shown.join(", "),
                if by.len() > NAMES_SHOWN {
                    format!(" and {} more", by.len() - NAMES_SHOWN)
                } else {
                    String::new()
                }
            ));
        }
        _ => out.push("Which files sessions open: not reported.".into()),
    }
    out.join("\n")
}

/// The prompt of a tidy run for this store.
pub fn render(i: &Input) -> String {
    // what is made from file names goes in last, so a name cannot name a place of its own
    TEMPLATE
        .replace("{day}", i.day)
        .replace("{aim}", &aim(i.counts))
        .replace("{shape}", &shape(i))
        .replace("{health}", &health(i))
        .trim_end()
        .to_string()
}

#[cfg(test)]
mod tests;
