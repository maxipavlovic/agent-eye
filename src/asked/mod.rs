//! The multiple-choice questions an agent asked, and what you picked. They are kept in `stream`,
//! one row of kind `asked` per question, and read back for the panel, `eye show`, `eye find` and
//! `eye decisions`. Only an agent that reports them (`Agent::asked`) has any: Claude Code does,
//! see `docs/agents.md`.

pub mod backfill;
pub mod store;

use crate::agents::AskedStatus;
use crate::model::Stream;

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

#[cfg(test)]
mod tests;
