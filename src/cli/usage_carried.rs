//! `eye usage --by carried`: what each agent loads into a session, as the report lists it. The
//! rows and their notes are the server's, printed as they are; nothing here works out a sentence.

use crate::util::{fmt_tokens, printable};
use serde_json::Value;

/// The widest the name column goes.
const NAME_MAX: usize = 28;

/// Where to switch what is carried off, since eye only reports it.
pub const HELP: &str = "eye only reports this. Switch things off in Claude Code with /doctor, and in the other agents in their config file.";

/// The table: a header, then a line for each of `rows` (the report's `carried` list, in its order,
/// carried but unused first). `agent_name` turns an agent id into the name shown.
pub fn lines(rows: &[Value], agent_name: &dyn Fn(&str) -> String) -> Vec<String> {
    let text = |r: &Value, key: &str| printable(r[key].as_str().unwrap_or("")).replace('\n', " ");
    let cells: Vec<[String; 7]> = rows
        .iter()
        .map(|r| {
            [
                agent_name(r["agent"].as_str().unwrap_or("")),
                text(r, "kind"),
                text(r, "name"),
                text(r, "from"),
                size(r),
                used(r),
                text(r, "note"),
            ]
        })
        .collect();
    let head = ["agent", "kind", "name", "from", "size", "used", "note"].map(String::from);
    let mut width = [0usize; 6];
    for row in std::iter::once(&head).chain(&cells) {
        for (w, cell) in width.iter_mut().zip(row) {
            *w = (*w).max(cell.chars().count());
        }
    }
    width[2] = width[2].min(NAME_MAX);
    let line = |row: &[String; 7]| {
        let mut out = String::new();
        for (cell, w) in row.iter().zip(width) {
            out += &format!("{:<w$}  ", crate::util::head_chars(cell, w));
        }
        out += &row[6];
        out.trim_end().to_string()
    };
    std::iter::once(&head).chain(&cells).map(line).collect()
}

/// "about 1.7k tokens", or "unknown" when eye cannot see the size (never 0).
fn size(r: &Value) -> String {
    match (r["tokens"].as_i64(), r["tokens_known"].as_bool()) {
        (Some(t), Some(true) | None) => format!("about {} tokens", fmt_tokens(t)),
        _ => "unknown".into(),
    }
}

/// "4 of 98": in how many of its sessions it was used. "not reported" when eye cannot see use,
/// which is not the same as 0.
fn used(r: &Value) -> String {
    match r["used"].as_i64() {
        Some(n) => format!("{n} of {}", r["sessions"].as_i64().unwrap_or(0)),
        None => "not reported".into(),
    }
}

#[cfg(test)]
mod tests;
