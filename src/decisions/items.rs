//! The decisions and open questions a session's conversation held, as the nightly pass keeps them:
//! one `stream` row per item, of kind `decision` (status `accepted`, `rejected` or `deferred`) or
//! `question` (`open` or `resolved`). The row's layout is written and read here and nowhere else.
//!
//! A read gives the model's whole list again, and this module merges it into what is stored, so
//! reading in several steps gives the items one read would:
//! - **Keys carry over.** An item the model lists again (the same words, else the same quote when
//!   that has 12 characters or more) keeps its key, and so its place and date.
//! - **Nothing is lost silently.** A decision a later read does not list keeps its status. A
//!   question it does not list is no longer open: it is marked `resolved`, never deleted.
//! - **A reversed decision shows only its final state.** When a read lists a decision with another
//!   status, the earlier state stays as a row marked `superseded`, which no list shows.

use crate::model::Stream;
use crate::util::head_chars;
use anyhow::{bail, Result};
use rusqlite::{params, Connection};
use serde_json::{json, Value};

/// The longest text and quote kept of an item, in characters. The model is asked for 100 and 80.
const TEXT_CAP: usize = 200;

/// The two kinds of item, as `stream.kind` names them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Decision,
    Question,
}

impl Kind {
    pub const fn as_str(self) -> &'static str {
        match self {
            Kind::Decision => "decision",
            Kind::Question => "question",
        }
    }
}

/// Where an item stands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Status {
    Accepted,
    Rejected,
    Deferred,
    /// An earlier state of a decision the user reversed.
    Superseded,
    Open,
    Resolved,
}

impl Status {
    pub const fn as_str(self) -> &'static str {
        match self {
            Status::Accepted => "accepted",
            Status::Rejected => "rejected",
            Status::Deferred => "deferred",
            Status::Superseded => "superseded",
            Status::Open => "open",
            Status::Resolved => "resolved",
        }
    }

    pub fn parse(s: &str) -> Option<Status> {
        Some(match s {
            "accepted" => Status::Accepted,
            "rejected" => Status::Rejected,
            "deferred" => Status::Deferred,
            "superseded" => Status::Superseded,
            "open" => Status::Open,
            "resolved" => Status::Resolved,
            _ => return None,
        })
    }

    pub fn kind(self) -> Kind {
        match self {
            Status::Open | Status::Resolved => Kind::Question,
            _ => Kind::Decision,
        }
    }
}

/// One item as it is stored.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    pub kind: Kind,
    /// `d3`, `q2`; an earlier state of a decision is `d3~1`.
    pub key: String,
    pub text: String,
    /// The words the item rests on, copied from the conversation.
    pub quote: String,
    pub status: Status,
    /// A decision: when it was made. A question: when it was last seen open ("open as of").
    pub at: i64,
}

impl Item {
    /// The item of a [`Stream`] row, as [`Item::of_row`] reads its columns.
    pub fn of(s: &Stream) -> Option<Item> {
        Item::of_row(
            &s.kind,
            &s.key,
            s.title.as_deref(),
            s.status.as_deref(),
            s.detail.as_deref(),
            s.updated_at,
        )
    }

    /// The item a `stream` row holds; None for a row of another kind or a status this version does
    /// not know.
    pub fn of_row(
        kind: &str,
        key: &str,
        title: Option<&str>,
        status: Option<&str>,
        detail: Option<&str>,
        at: Option<i64>,
    ) -> Option<Item> {
        let status = Status::parse(status?)?;
        let kind = [Kind::Decision, Kind::Question]
            .into_iter()
            .find(|k| k.as_str() == kind)
            .filter(|k| *k == status.kind())?;
        Some(Item {
            kind,
            key: key.to_string(),
            text: title.unwrap_or("").to_string(),
            quote: detail.unwrap_or("").to_string(),
            status,
            at: at.unwrap_or(0),
        })
    }

    /// The number a key counts by: `d3` and `d3~1` are both 3.
    fn number(&self) -> usize {
        let digits = self.key.get(1..).unwrap_or("");
        digits
            .split('~')
            .next()
            .and_then(|n| n.parse().ok())
            .unwrap_or(0)
    }

    /// Is it a state of the item now (not an earlier one)?
    pub fn is_current(&self) -> bool {
        self.status != Status::Superseded
    }
}

/// What the model listed: a decision has a status, a question has none.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Said {
    pub text: String,
    pub status: Option<Status>,
    pub quote: String,
}

/// The model's answer: the decisions it found and the questions it found still open.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Answer {
    pub decisions: Vec<Said>,
    pub questions: Vec<Said>,
}

fn one_line(s: &str) -> String {
    head_chars(
        &s.split_whitespace().collect::<Vec<_>>().join(" "),
        TEXT_CAP,
    )
}

impl Answer {
    /// Read the answer to the schema in `prompt.rs`. An answer with neither list is no answer; an
    /// item with no text, or a decision with a status this version does not know, is left out.
    pub fn parse(output: &Value) -> Result<Answer> {
        let (Some(decisions), Some(questions)) = (
            output.get("decisions").and_then(Value::as_array),
            output.get("open_questions").and_then(Value::as_array),
        ) else {
            bail!("the answer has no decisions and open_questions lists");
        };
        let said = |v: &Value, decision: bool| -> Option<Said> {
            let text = one_line(v.get("text")?.as_str()?);
            let status = if decision {
                Some(
                    Status::parse(v.get("status")?.as_str()?)
                        .filter(|s| s.kind() == Kind::Decision)?,
                )
            } else {
                None
            };
            let quote = v.get("quote").and_then(Value::as_str).unwrap_or("");
            (!text.is_empty()).then(|| Said {
                text,
                status: status.filter(|s| *s != Status::Superseded),
                quote: one_line(quote),
            })
        };
        Ok(Answer {
            decisions: decisions.iter().filter_map(|v| said(v, true)).collect(),
            questions: questions.iter().filter_map(|v| said(v, false)).collect(),
        })
    }
}

/// The words of a text as items are compared: lower case, letters and digits only, one space
/// between words.
pub(super) fn norm(s: &str) -> String {
    let spaced: String = s
        .to_lowercase()
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { ' ' })
        .collect();
    spaced.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// The shortest quote that tells two items apart: "yes" is the quote of many.
pub(super) const QUOTE_MIN: usize = 12;

/// The stored item of `kind` that a listed one stands for, not yet taken by another: the one with
/// the same words, else the one resting on the same quote.
fn find<'a>(stored: &'a [Item], kind: Kind, said: &Said, taken: &[String]) -> Option<&'a Item> {
    let free = |i: &&Item| i.kind == kind && !taken.contains(&i.key) && i.is_current();
    let words = norm(&said.text);
    let quote = norm(&said.quote);
    stored
        .iter()
        .filter(free)
        .find(|i| !words.is_empty() && norm(&i.text) == words)
        .or_else(|| {
            stored
                .iter()
                .filter(free)
                .find(|i| quote.chars().count() >= QUOTE_MIN && norm(&i.quote) == quote)
        })
}

/// What the stored items look like to the model, for a read that goes on from them: the decisions
/// as they stand and the questions still open.
pub fn previous(stored: &[Item]) -> Value {
    let by = |kind: Kind| {
        stored
            .iter()
            .filter(move |i| i.kind == kind && i.is_current())
    };
    json!({
        "decisions": by(Kind::Decision).map(|i| json!({
            "text": i.text, "status": i.status.as_str(), "quote": i.quote,
        })).collect::<Vec<_>>(),
        "open_questions": by(Kind::Question).filter(|i| i.status == Status::Open).map(|i| json!({
            "text": i.text, "quote": i.quote,
        })).collect::<Vec<_>>(),
    })
}

/// When things happened in what was read: a decision is dated by the message that holds its
/// quote, and a question is "open as of" the end of what was read.
pub struct Dates<'a> {
    /// When the user's words in `quote` were said, when they are in what was read.
    pub said_at: &'a dyn Fn(&str) -> Option<i64>,
    /// The time of the last message that was read.
    pub as_of: i64,
}

/// Merge what the model listed into what is stored: the rows to write, new and changed ones only.
/// `stored` is every row of the session, earlier states included.
pub fn merge(stored: &[Item], answer: &Answer, dates: &Dates) -> Vec<Item> {
    let mut next = Numbers::of(stored);
    let mut out: Vec<Item> = vec![];
    let mut taken: Vec<String> = vec![];

    let mut listed: Vec<String> = vec![];
    for said in &answer.decisions {
        let Some(status) = said.status else { continue };
        if repeated(&mut listed, said) {
            continue;
        }
        let current = find(stored, Kind::Decision, said, &taken);
        let at = (dates.said_at)(&said.quote).unwrap_or(dates.as_of);
        match current {
            None => out.push(Item {
                kind: Kind::Decision,
                key: next.key(Kind::Decision),
                text: said.text.clone(),
                quote: said.quote.clone(),
                status,
                at,
            }),
            Some(old) => {
                taken.push(old.key.clone());
                if old.status != status {
                    // the user changed their mind: the earlier state stays, marked
                    out.push(Item {
                        key: format!("{}~{}", old.key, earlier_states(stored, old) + 1),
                        status: Status::Superseded,
                        ..old.clone()
                    });
                    out.push(Item {
                        text: said.text.clone(),
                        quote: said.quote.clone(),
                        status,
                        at,
                        ..old.clone()
                    });
                } else if old.text != said.text || old.quote != said.quote {
                    out.push(Item {
                        text: said.text.clone(),
                        quote: said.quote.clone(),
                        ..old.clone()
                    });
                }
            }
        }
    }

    listed.clear();
    for said in &answer.questions {
        if repeated(&mut listed, said) {
            continue;
        }
        let known = find(stored, Kind::Question, said, &taken);
        match known {
            None => out.push(Item {
                kind: Kind::Question,
                key: next.key(Kind::Question),
                text: said.text.clone(),
                quote: said.quote.clone(),
                status: Status::Open,
                at: dates.as_of,
            }),
            Some(old) => {
                taken.push(old.key.clone());
                out.push(Item {
                    text: said.text.clone(),
                    quote: said.quote.clone(),
                    status: Status::Open,
                    at: dates.as_of,
                    ..old.clone()
                });
            }
        }
    }
    // a question the read no longer lists is not open any more
    for old in stored {
        if old.kind == Kind::Question && old.status == Status::Open && !taken.contains(&old.key) {
            out.push(Item {
                status: Status::Resolved,
                at: dates.as_of,
                ..old.clone()
            });
        }
    }
    out.retain(|w| !stored.contains(w));
    out
}

/// Was this item listed already in the same answer (the same words)? The model is told not to list
/// one twice, and one that does is read once.
fn repeated(listed: &mut Vec<String>, said: &Said) -> bool {
    let words = norm(&said.text);
    if listed.contains(&words) {
        return true;
    }
    listed.push(words);
    false
}

/// How many earlier states a decision has stored.
fn earlier_states(stored: &[Item], of: &Item) -> usize {
    let prefix = format!("{}~", of.key);
    stored.iter().filter(|i| i.key.starts_with(&prefix)).count()
}

/// The next number to give a key of each kind in one session.
struct Numbers {
    decision: usize,
    question: usize,
}

impl Numbers {
    fn of(stored: &[Item]) -> Numbers {
        let top = |kind: Kind| {
            stored
                .iter()
                .filter(|i| i.kind == kind)
                .map(Item::number)
                .max()
                .unwrap_or(0)
        };
        Numbers {
            decision: top(Kind::Decision),
            question: top(Kind::Question),
        }
    }

    fn key(&mut self, kind: Kind) -> String {
        let (n, letter) = match kind {
            Kind::Decision => (&mut self.decision, 'd'),
            Kind::Question => (&mut self.question, 'q'),
        };
        *n += 1;
        format!("{letter}{n}")
    }
}

/// Write rows: a new item is added, a changed one replaces its row.
pub fn put(conn: &Connection, sid: &str, items: &[Item]) -> Result<()> {
    let mut st = conn.prepare_cached(
        "INSERT INTO stream(session_id, kind, key, title, status, detail, sort, updated_at)
         VALUES(?1,?2,?3,?4,?5,?6,?7,?8)
         ON CONFLICT(session_id, kind, key) DO UPDATE SET title=excluded.title,
           status=excluded.status, detail=excluded.detail, sort=excluded.sort,
           updated_at=excluded.updated_at",
    )?;
    for i in items {
        st.execute(params![
            sid,
            i.kind.as_str(),
            i.key,
            i.text,
            i.status.as_str(),
            i.quote,
            i.number() as i64,
            i.at
        ])?;
    }
    Ok(())
}

const SELECT: &str = "SELECT session_id, kind, key, title, status, detail, updated_at FROM stream
     WHERE kind IN ('decision','question') AND (?1 IS NULL OR session_id=?1) ORDER BY sort, id";

fn query(conn: &Connection, sid: Option<&str>) -> Result<Vec<(String, Item)>> {
    let mut st = conn.prepare(SELECT)?;
    let rows = st.query_map([sid], |r| {
        Ok((
            r.get::<_, String>(0)?,
            Item::of_row(
                &r.get::<_, String>(1)?,
                &r.get::<_, String>(2)?,
                r.get::<_, Option<String>>(3)?.as_deref(),
                r.get::<_, Option<String>>(4)?.as_deref(),
                r.get::<_, Option<String>>(5)?.as_deref(),
                r.get::<_, Option<i64>>(6)?,
            ),
        ))
    })?;
    Ok(rows
        .collect::<rusqlite::Result<Vec<_>>>()?
        .into_iter()
        .filter_map(|(sid, item)| item.map(|i| (sid, i)))
        .collect())
}

/// Every item of one session, earlier states included, in the order they were found.
pub fn of_session(conn: &Connection, sid: &str) -> Result<Vec<Item>> {
    Ok(query(conn, Some(sid))?
        .into_iter()
        .map(|(_, i)| i)
        .collect())
}

/// Every item of every session, with the session's id.
pub fn all(conn: &Connection) -> Result<Vec<(String, Item)>> {
    query(conn, None)
}

/// How far the pass has read a session: the turns it has taken, how long the last of them was
/// (a turn grows while the agent goes on speaking after a task ends), and the session's last
/// activity when it took the last turn (0 while some wait for the next night).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Marker {
    pub messages: usize,
    /// The length of turn `messages`, before it was cut (`Turn::full`); 0 when it is not known, as
    /// for a marker an earlier build made.
    pub last_chars: usize,
    pub at: i64,
}

pub fn marker(conn: &Connection, sid: &str) -> Result<Option<Marker>> {
    let mut st = conn.prepare_cached(
        "SELECT messages, last_chars, at FROM decision_state WHERE session_id=?1",
    )?;
    let mut rows = st.query([sid])?;
    let count = |n: i64| usize::try_from(n).unwrap_or(0);
    Ok(match rows.next()? {
        Some(r) => Some(Marker {
            messages: count(r.get(0)?),
            last_chars: count(r.get(1)?),
            at: r.get(2)?,
        }),
        None => None,
    })
}

pub fn set_marker(conn: &Connection, sid: &str, m: Marker) -> Result<()> {
    conn.execute(
        "INSERT INTO decision_state(session_id, messages, last_chars, at) VALUES(?1,?2,?3,?4)
         ON CONFLICT(session_id) DO UPDATE SET messages=excluded.messages,
           last_chars=excluded.last_chars, at=excluded.at",
        params![sid, m.messages as i64, m.last_chars as i64, m.at],
    )?;
    Ok(())
}

#[cfg(test)]
mod tests;
