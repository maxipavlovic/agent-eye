//! `eye usage --by carried`: what each agent loads into a session, as the report lists it. The
//! rows, their cells and their notes are the server's, printed as they are; nothing here works out
//! a sentence.

use crate::util::printable;
use serde_json::Value;

/// The widest the name column goes.
const NAME_MAX: usize = 28;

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
                text(r, "size_text"),
                text(r, "used_text"),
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

#[cfg(test)]
mod tests;
