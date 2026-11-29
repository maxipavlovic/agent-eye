//! The multiple-choice questions an agent asked, and what you picked. They are kept in `stream`,
//! one row of kind `asked` per question, and read back for the panel, `eye show`, `eye find` and
//! `eye decisions`. Only an agent that reports them (`Agent::asked`) has any: Claude Code does,
//! see `docs/agents.md`.

pub mod backfill;
pub mod store;

use crate::agents::AskedStatus;
use crate::model::Stream;
use crate::util::{fmt_day, printable};

/// The `stream` kind of a question.
pub const KIND: &str = "asked";

/// A question as it is stored: the row's layout is written and read here and nowhere else.
/// `detail` holds the picks joined by "; " and, on a second line, the note you typed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stored {
    pub session_id: String,
    /// `<tool call id>:<index of the question>`.
    pub key: String,
    pub question: String,
    /// What you picked, on one line; empty when you did not answer.
    pub answer: String,
    pub note: Option<String>,
    pub status: AskedStatus,
    /// When you answered or turned it down; when it was asked while it is open. Unix ms.
    pub at: i64,
}

impl Stored {
    /// The question a `stream` row holds; None for a row of another kind, or with a status this
    /// version does not know.
    pub fn of(s: &Stream) -> Option<Stored> {
        Stored::from_parts(
            &s.session_id,
            &s.kind,
            &s.key,
            s.title.as_deref(),
            s.status.as_deref(),
            s.detail.as_deref(),
            s.updated_at,
        )
    }

    pub(crate) fn from_parts(
        session_id: &str,
        kind: &str,
        key: &str,
        title: Option<&str>,
        status: Option<&str>,
        detail: Option<&str>,
        at: Option<i64>,
    ) -> Option<Stored> {
        if kind != KIND {
            return None;
        }
        let (answer, note) = detail.unwrap_or("").split_once('\n').map_or_else(
            || (detail.unwrap_or(""), None),
            |(a, n)| (a, Some(n).filter(|n| !n.is_empty())),
        );
        Some(Stored {
            session_id: session_id.to_string(),
            key: key.to_string(),
            question: title.unwrap_or("").to_string(),
            answer: answer.to_string(),
            note: note.map(String::from),
            status: AskedStatus::parse(status?)?,
            at: at.unwrap_or(0),
        })
    }

    /// What the question came to, in words: your pick, or that you turned it down, or that nobody
    /// answered it yet. The panel and `eye show` both say it this way.
    pub fn pick(&self) -> String {
        match self.status {
            AskedStatus::Answered => self.answer.clone(),
            AskedStatus::Declined => "turned down".to_string(),
            AskedStatus::Open => "no answer yet".to_string(),
        }
    }

    /// The question, its answer and its note as one text: what a search looks in.
    pub fn text(&self) -> String {
        let mut t = self.question.clone();
        for part in [Some(self.answer.as_str()), self.note.as_deref()]
            .into_iter()
            .flatten()
            .filter(|p| !p.is_empty())
        {
            t.push(' ');
            t.push_str(part);
        }
        t
    }
}

/// The lines `eye show` prints for the questions of one session, newest first: how many ended each
/// way, then each question with what it came to.
pub fn lines(items: &[Stored], now: i64) -> Vec<String> {
    if items.is_empty() {
        return vec![];
    }
    let n = |s: AskedStatus| items.iter().filter(|q| q.status == s).count();
    let ended: Vec<String> = [
        (n(AskedStatus::Answered), "answered"),
        (n(AskedStatus::Declined), "turned down"),
        (n(AskedStatus::Open), "open"),
    ]
    .into_iter()
    .filter(|(n, _)| *n > 0)
    .map(|(n, what)| format!("{n} {what}"))
    .collect();
    let many = if items.len() == 1 {
        "question"
    } else {
        "questions"
    };
    let mut out = vec![format!(
        "asked:    {} {many}: {}",
        items.len(),
        ended.join(", ")
    )];
    for q in items.iter().rev() {
        let note = q
            .note
            .as_deref()
            .map_or(String::new(), |n| format!(" (note: {n})"));
        out.push(printable(&format!(
            "  {}  {} → {}{note}",
            fmt_day(q.at, now),
            q.question,
            q.pick()
        )));
    }
    out
}

#[cfg(test)]
mod tests;
