//! What the pass found, as the places that show one session say it: `eye show` and the card.

use super::items::{norm, Item, Kind, Status, QUOTE_MIN};
use crate::agents::AskedStatus;
use crate::asked::Stored;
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

/// Does `item` repeat a multiple-choice question of the agent that nobody has answered (`asked`,
/// the questions of the same session)? The pass lists every unanswered question of the agent as
/// open, and those are shown with the agent's own questions already, so the places that show both
/// leave this one out. It is the same question when the pass's words are the question's, or when
/// the words it quotes (12 characters or more) are part of the question or hold all of it.
pub fn repeats_asked(item: &Item, asked: &[Stored]) -> bool {
    if item.kind != Kind::Question || item.status != Status::Open {
        return false;
    }
    let (text, quote) = (norm(&item.text), norm(&item.quote));
    let long = |t: &str| t.chars().count() >= QUOTE_MIN;
    asked
        .iter()
        .filter(|a| a.status == AskedStatus::Open)
        .map(|a| norm(&a.question))
        .any(|q| {
            !q.is_empty()
                && (text == q
                    || (long(&quote) && q.contains(&quote))
                    || (long(&quote) && long(&q) && quote.contains(&q)))
        })
}

/// The questions still open, newest first, except those that repeat one of the agent's (`asked`).
pub fn open<'a>(items: &'a [Item], asked: &[Stored]) -> Vec<&'a Item> {
    let mut out: Vec<&Item> = items
        .iter()
        .filter(|i| i.kind == Kind::Question && i.status == Status::Open)
        .filter(|i| !repeats_asked(i, asked))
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
/// when the session was last read, each with its date. `asked` are the agent's questions of the
/// session, which `eye show` lists on their own.
pub fn lines(items: &[Item], asked: &[Stored], now: i64) -> Vec<String> {
    let (decided, open) = (decided(items), open(items, asked));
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
