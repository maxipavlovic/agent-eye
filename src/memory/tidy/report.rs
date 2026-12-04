//! What a tidy run says about itself: the state it is in, the sentences, the JSON the board and the
//! CLI read. The server writes every sentence here; names and numbers only, never the text of a
//! memory. The diff is the one place memory text can be seen, and it is built only when asked for
//! (`diff.rs`).

use super::record::{Applied, Counts, Outcome, Problem, Record};
use crate::night::Run;
use crate::tools::report::commas;
use serde_json::{json, Value};

/// Names a sentence lists before it says how many more there are.
const SHOWN: usize = 8;

/// Where a run stands. `can_apply` is the only thing APPLY goes by on the board.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Status {
    /// `waiting` (the run has not ended), `proposed`, `not_safe`, `live_changed`, `discarded`,
    /// `failed`, `applied` or `undone`.
    pub state: &'static str,
    pub can_apply: bool,
    pub can_undo: bool,
    /// Why APPLY is not offered, in words.
    pub why_not: Option<String>,
}

/// What is known of the folder and the copy now.
pub struct Now {
    /// Whether the folder is, byte for byte, what the copy was made from. None when it could not
    /// be read (the store is not found any more).
    pub live_unchanged: Option<bool>,
    /// Whether the run's copy is still there.
    pub copy_there: bool,
}

pub fn status(run: &Run, rec: &Record, now: &Now) -> Status {
    let no = |state, why: &str| Status {
        state,
        can_apply: false,
        can_undo: false,
        why_not: Some(why.to_string()),
    };
    if let Some(a) = &rec.applied {
        if a.undone_at.is_none() {
            return Status {
                state: "applied",
                can_apply: false,
                can_undo: true,
                why_not: Some("it is applied already".into()),
            };
        }
    }
    match run.status.as_str() {
        crate::night::DONE => {}
        crate::night::PLANNED | crate::night::STARTING | crate::night::RUNNING => {
            return no("waiting", "the run has not finished");
        }
        _ => {
            return no(
                "failed",
                "the run did not finish, so there is no result to apply",
            );
        }
    }
    let Some(o) = &rec.outcome else {
        return no("failed", "the run left no result to apply");
    };
    if !o.problems.is_empty() {
        return no(
            "not_safe",
            "the result breaks a rule of the tidy, so eye will not apply it",
        );
    }
    if !now.copy_there {
        return no("discarded", "the run's copy was discarded");
    }
    match now.live_unchanged {
        Some(true) => Status {
            state: if rec.applied.is_some() {
                "undone"
            } else {
                "proposed"
            },
            can_apply: true,
            can_undo: false,
            why_not: None,
        },
        Some(false) => no(
            "live_changed",
            "your memory changed after the run started, so the result no longer fits it",
        ),
        None => no(
            "live_changed",
            "eye does not find that memory store any more",
        ),
    }
}

fn kb(n: i64) -> String {
    format!("{:.1} KB", n as f64 / 1024.0)
}

/// `a.md, b.md and 3 more`.
fn list(names: &[String]) -> String {
    let mut out = names
        .iter()
        .take(SHOWN)
        .cloned()
        .collect::<Vec<_>>()
        .join(", ");
    if names.len() > SHOWN {
        out += &format!(" and {} more", names.len() - SHOWN);
    }
    out
}

fn pairs(p: &[[String; 2]]) -> String {
    let mut out = p
        .iter()
        .take(SHOWN)
        .map(|[a, b]| format!("{a} and {b}"))
        .collect::<Vec<_>>()
        .join("; ");
    if p.len() > SHOWN {
        out += &format!("; and {} more", p.len() - SHOWN);
    }
    out
}

fn plural(n: i64, one: &str, many: &str) -> String {
    format!("{} {}", commas(n), if n == 1 { one } else { many })
}

/// What a rule break is, in words, after the file's name.
fn broke(kind: &str) -> &'static str {
    match kind {
        "rewrote" => "changed what it says",
        "deleted" => "was deleted and is no duplicate of a file that stays",
        "new_file" => "is a new file that the rules do not allow",
        "lost_entry" => "lost its index line, and it is not in the archive",
        "new_entry" => "has an index line it did not have",
        "broken_link" => "has an index line that links to a file that is not there",
        "index_text" => "has an index line with other words, not a shorter line",
        "index_prose" => "holds a line that is no entry and was not there before",
        "retired_live" => "was taken out of the index but was not offered as stale",
        _ => "broke a rule",
    }
}

fn problems(p: &[Problem]) -> String {
    let mut out = p
        .iter()
        .take(SHOWN)
        .map(|x| format!("{} {}", x.file, broke(&x.kind)))
        .collect::<Vec<_>>()
        .join("; ");
    if p.len() > SHOWN {
        out += &format!("; and {} more", p.len() - SHOWN);
    }
    out
}

/// `Index: 139 → 96 lines, 18.9 KB → 13.1 KB (77% → 54% of the limit).`
fn size_line(before: &Counts, after: Option<&Counts>) -> String {
    let mut s = match after {
        Some(a) => format!(
            "Index: {} → {} lines, {} → {}",
            commas(before.lines),
            commas(a.lines),
            kb(before.bytes),
            kb(a.bytes)
        ),
        None => format!(
            "Index now: {} lines, {}",
            commas(before.lines),
            kb(before.bytes)
        ),
    };
    if let (Some(b), Some(p)) = (before.percent, after.map_or(before.percent, |a| a.percent)) {
        s += &match after {
            Some(_) => format!(" ({b}% → {p}% of the limit)"),
            None => format!(" ({b}% of the limit)"),
        };
    }
    s.push('.');
    s
}

fn moved_line(o: &Outcome) -> String {
    let mut parts = vec![];
    if o.moved > 0 {
        parts.push(format!(
            "{} moved to {}",
            plural(o.moved, "entry", "entries"),
            o.archive.as_deref().unwrap_or("the archive")
        ));
    }
    if o.reordered > 0 {
        parts.push(format!("{} reordered", commas(o.reordered)));
    }
    if o.shortened > 0 {
        parts.push(format!(
            "{} shortened",
            plural(o.shortened, "line", "lines")
        ));
    }
    if parts.is_empty() {
        "Nothing moved in the index.".into()
    } else {
        format!("Index changes: {}.", parts.join(", "))
    }
}

/// What a run found, without saying what happens next: the sentences that stay true whatever
/// state the run is in. This is what is kept with the run when its process ends, before its final
/// state is known.
pub fn facts(rec: &Record) -> Vec<String> {
    let Some(o) = &rec.outcome else {
        return vec![size_line(&rec.before, None)];
    };
    let mut out = vec![size_line(&rec.before, Some(&o.after)), moved_line(o)];
    let mut files = vec![];
    if !o.split.is_empty() {
        files.push(format!("{} split ({})", o.split.len(), list(&o.split)));
    }
    if !o.merged.is_empty() {
        files.push(format!(
            "{} merged ({})",
            plural(o.merged.len() as i64, "duplicate", "duplicates"),
            list(&o.merged)
        ));
    }
    if !files.is_empty() {
        out.push(format!("Files: {}.", files.join(", ")));
    }
    if !o.problems.is_empty() {
        out.push(format!("Not safe to apply: {}.", problems(&o.problems)));
    } else if o.live_changed {
        out.push("Not checked: your memory changed after the run started (or is not found any more), so the copy no longer fits it.".into());
    } else if o.checked {
        out.push("Checked against your folder: every line of every memory is still there, and nothing was deleted that is not a duplicate.".into());
    } else {
        out.push("Not checked: the copy could not be read.".into());
    }
    if !o.near_duplicates.is_empty() {
        out.push(format!(
            "Near-duplicates for you to look at, left as they are: {}.",
            pairs(&o.near_duplicates)
        ));
    }
    if !o.contradictions.is_empty() {
        out.push(format!(
            "Contradictions for you to look at, left as they are: {}.",
            pairs(&o.contradictions)
        ));
    }
    out
}

/// The sentence that says what can be done now, for the state the run is in.
fn next(run: &Run, rec: &Record, st: &Status) -> Option<String> {
    let id = run.id;
    Some(match (st.state, &rec.applied) {
        ("applied", Some(a)) => format!(
            "Applied {}. Your memory was backed up first as {}. Undo: eye memory tidy undo {id}.",
            crate::util::fmt_ts(a.at),
            a.backup
        ),
        ("undone", Some(a)) => format!(
            "Applied {} and undone {}. It can be applied again: eye memory tidy apply {id}.",
            crate::util::fmt_ts(a.at),
            a.undone_at.map_or_else(|| "?".into(), crate::util::fmt_ts)
        ),
        ("proposed", _) => format!(
            "Nothing is changed in your memory until you apply it: eye memory tidy apply {id}. It is backed up first, and eye memory tidy undo {id} puts it back."
        ),
        ("discarded", _) => "The run's copy was discarded.".into(),
        ("waiting", _) => "Waiting for the run to finish.".into(),
        ("failed", _) => "The run did not finish, so there is nothing to apply.".into(),
        _ => {
            let w = st.why_not.clone()?;
            let mut chars = w.chars();
            let first = chars.next()?.to_uppercase().collect::<String>();
            format!("{first}{}.", chars.as_str())
        }
    })
}

/// The sentences about a run, in the order they are read: what it found, then what can be done.
pub fn lines(run: &Run, rec: &Record, st: &Status) -> Vec<String> {
    let mut out = facts(rec);
    out.extend(next(run, rec, st));
    out
}

fn counts_json(c: &Counts) -> Value {
    json!({
        "lines": c.lines, "bytes": c.bytes, "line_limit": c.line_limit, "byte_limit": c.byte_limit,
        "percent": c.percent, "entries": c.entries, "files": c.files,
        "oversized": c.oversized, "long_lines": c.long_lines,
    })
}

fn applied_json(a: &Option<Applied>) -> Value {
    match a {
        Some(a) => json!({"at": a.at, "backup": a.backup, "undone_at": a.undone_at}),
        None => Value::Null,
    }
}

/// The JSON of a run's tidy (`tidy` in a night run, see `docs/api.md`).
pub fn json(run: &Run, rec: &Record, st: &Status) -> Value {
    let o = rec.outcome.as_ref();
    json!({
        "store": rec.title,
        "agent": rec.agent,
        "state": st.state,
        "can_apply": st.can_apply,
        "can_undo": st.can_undo,
        "why_not": st.why_not,
        "before": counts_json(&rec.before),
        "after": o.map(|o| counts_json(&o.after)),
        "moved": o.map(|o| o.moved),
        "reordered": o.map(|o| o.reordered),
        "shortened": o.map(|o| o.shortened),
        "archive": o.and_then(|o| o.archive.clone()),
        "split": o.map(|o| o.split.clone()),
        "merged": o.map(|o| o.merged.clone()),
        "near_duplicates": o.map(|o| o.near_duplicates.clone()),
        "contradictions": o.map(|o| o.contradictions.clone()),
        "problems": o.map(|o| o.problems.iter()
            .map(|p| json!({"file": p.file, "what": broke(&p.kind)})).collect::<Vec<_>>()),
        "applied": applied_json(&rec.applied),
        "text": lines(run, rec, st),
    })
}

#[cfg(test)]
mod tests;
