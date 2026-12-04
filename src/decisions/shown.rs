//! What the pass found, as the places that show one session say it: `eye show` and the card.

use super::items::{Item, Kind, Status};
use crate::util::{fmt_day, printable};

/// The decisions that stand, newest first: an earlier state of one that was reversed, and a
/// decision that is not one of the three statuses, are not among them.
pub fn decided(items: &[Item]) -> Vec<&Item> {
    let mut out: Vec<&Item> = items
        .iter()
        .filter(|i| {
            i.kind == Kind::Decision
                && matches!(
                    i.status,
                    Status::Accepted | Status::Rejected | Status::Deferred
                )
        })
        .collect();
    out.sort_by_key(|i| std::cmp::Reverse(i.at));
    out
}

/// The questions still open, newest first.
pub fn open(items: &[Item]) -> Vec<&Item> {
    let mut out: Vec<&Item> = items
        .iter()
        .filter(|i| i.kind == Kind::Question && i.status == Status::Open)
        .collect();
    out.sort_by_key(|i| std::cmp::Reverse(i.at));
    out
}

fn many(n: usize, one: &str, more: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { more })
}

/// What a card in Needs you says about its open questions, as part of why it is there: "2
/// questions still open". Only the words; it never moves a card.
pub fn open_text(n: usize) -> String {
    format!("{} still open", many(n, "question", "questions"))
}

/// The lines `eye show` prints for one session: the decisions, then the questions that were open
/// when the session was last read, each with its date.
pub fn lines(items: &[Item], now: i64) -> Vec<String> {
    let (decided, open) = (decided(items), open(items));
    let mut out = vec![];
    if !decided.is_empty() {
        out.push(format!(
            "decided:  {}",
            many(decided.len(), "decision", "decisions")
        ));
        for d in decided {
            out.push(printable(&format!(
                "  {}  {}  {}",
                fmt_day(d.at, now),
                d.status.as_str(),
                d.text
            )));
        }
    }
    if !open.is_empty() {
        out.push(format!(
            "open:     {}",
            many(open.len(), "question", "questions")
        ));
        for q in open {
            out.push(printable(&format!(
                "  open as of {}  {}",
                fmt_day(q.at, now),
                q.text
            )));
        }
    }
    out
}

#[cfg(test)]
mod tests;
