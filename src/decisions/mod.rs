//! `eye decisions`: what was decided, and what is still open. One function, [`build`], makes the
//! log: the lines the command prints and the JSON the `/eye` skill reads come from the same items,
//! so nothing else rebuilds either.
//!
//! An item is one line of the log. Its status says where it comes from: `picked` is your answer to
//! a multiple-choice question the agent asked (`crate::asked`); `accepted`, `rejected` and
//! `deferred` are decisions the nightly pass found when it read the whole conversation (`items`,
//! `pass`). An `open` item is a question that got no answer, from either, and it is only ever "open
//! as of" its date: a later session may have settled it. A question you turned down is no decision
//! and is not listed; neither is a decision you reversed, only its final state.

pub mod convo;
pub mod items;
pub mod models;
pub mod pass;
pub mod prompt;
pub mod shown;

use crate::agents::AskedStatus;
use crate::asked::{self, Stored};
use crate::clock::signals::left_out;
use crate::config::Config;
use crate::db::Db;
use crate::model::Session;
use crate::search::query;
use crate::usage::report::project_label;
use crate::util::{fmt_day, home_rel, printable, short_id};
use anyhow::{bail, Result};
use items::{Kind, Status};
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::path::Path;

/// What the log is asked for.
#[derive(Debug, Clone, Default)]
pub struct Options {
    /// Words the text of an item must match; none: the project of the current folder, unless
    /// `everywhere` says every project.
    pub words: Vec<String>,
    /// Only the items of this project (its name, as the board shows it).
    pub project: Option<String>,
    /// Only the questions that are still open.
    pub open: bool,
    /// Archived and hidden sessions too.
    pub all: bool,
    /// Every project, also with no words (the board's view); a named project still narrows it.
    pub everywhere: bool,
    pub limit: usize,
}

/// How many items a log lists when the caller names no limit.
pub const DEFAULT_LIMIT: usize = 30;
/// The most a caller may ask for.
pub const MAX_LIMIT: usize = 5000;

/// The session an item comes from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Source {
    pub id: String,
    pub title: String,
    pub project: String,
    pub agent: String,
}

/// One line of the log.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item {
    /// `picked`, `accepted`, `rejected`, `deferred` or `open`.
    pub status: String,
    /// When it was decided, or for an open question when it was asked, Unix ms.
    pub at: i64,
    pub date: String,
    /// The status as the line words it: `accepted`, `picked`, and for a question `open as of
    /// 17 Nov`.
    pub label: String,
    /// What the line says: the question and the pick, the decision, or the question.
    pub text: String,
    /// The question asked (a decision the pass found has none: its words are `text`).
    pub question: String,
    pub answer: Option<String>,
    pub note: Option<String>,
    /// Where it comes from: `asked` (a multiple-choice question) or `read` (found by reading the
    /// conversation), and for the latter the user's words it rests on.
    pub source: &'static str,
    pub quote: Option<String>,
    pub from: Source,
    /// The line as `eye decisions` prints it.
    pub line: String,
}

/// The log: a header, the items newest first (the open questions after the decisions) and the
/// lines that go with them.
#[derive(Debug, Clone)]
pub struct Log {
    pub header: String,
    /// The project it is about, when it is about one.
    pub project: Option<String>,
    pub words: Vec<String>,
    pub decisions: usize,
    pub open: usize,
    /// Items that matched and are not shown because of `--limit`.
    pub more: usize,
    pub items: Vec<Item>,
    /// What to say when there is nothing to list.
    pub empty: Option<String>,
}

/// An item before it is rendered.
struct Entry {
    /// The project's key (its repo, else its folder): what a scope compares.
    project: String,
    status: &'static str,
    at: i64,
    question: String,
    answer: Option<String>,
    note: Option<String>,
    /// The conversation's own words, for what the pass found.
    quote: Option<String>,
    read: bool,
    from: Source,
}

impl Entry {
    /// A decision or an open question the nightly pass found; None for one that is not listed (a
    /// resolved question, an earlier state of a decision).
    fn read(i: items::Item, key: String, from: Source) -> Option<Entry> {
        let status = match (i.kind, i.status) {
            (Kind::Decision, Status::Accepted) => "accepted",
            (Kind::Decision, Status::Rejected) => "rejected",
            (Kind::Decision, Status::Deferred) => "deferred",
            (Kind::Question, Status::Open) => "open",
            _ => return None,
        };
        Some(Entry {
            project: key,
            status,
            at: i.at,
            question: i.text,
            answer: None,
            note: None,
            quote: Some(i.quote).filter(|q| !q.is_empty()),
            read: true,
            from,
        })
    }

    fn of(q: Stored, key: String, from: Source) -> Option<Entry> {
        let (status, answer) = match q.status {
            AskedStatus::Answered => ("picked", Some(q.answer.clone())),
            AskedStatus::Open => ("open", None),
            AskedStatus::Declined => return None,
        };
        Some(Entry {
            project: key,
            status,
            at: q.at,
            question: q.question,
            answer,
            note: q.note,
            quote: None,
            read: false,
            from,
        })
    }

    /// What a search looks in: the line, and the words a decision rests on.
    fn searched(&self) -> String {
        match &self.quote {
            Some(q) => format!("{} {q}", self.text()),
            None => self.text(),
        }
    }

    /// What the line says.
    fn text(&self) -> String {
        match (&self.answer, &self.note) {
            (Some(a), Some(n)) => format!("{} → {a} (note: {n})", self.question),
            (Some(a), None) => format!("{} → {a}", self.question),
            (None, _) => self.question.clone(),
        }
    }
}

/// Every entry the sessions of this machine hold, before the scope and the words choose.
fn entries(db: &Db, cfg: &Config, all: bool) -> Result<Vec<Entry>> {
    let hidden = if all {
        HashSet::new()
    } else {
        crate::hide::hidden_ids(db, cfg)?
    };
    // a program's questions (a script, an app, a night run) are not yours
    let not_yours = left_out(cfg);
    let sessions: HashMap<String, Session> = db
        .all_sessions()?
        .into_iter()
        .filter(|s| !hidden.contains(&s.id) && (all || !s.archived))
        .filter(|s| !s.origin.as_deref().is_some_and(|o| not_yours.contains(&o)))
        .map(|s| (s.id.clone(), s))
        .collect();
    let source = |s: &Session| {
        let (key, label) = project_of(s);
        let from = Source {
            id: s.id.clone(),
            title: crate::pick::session_title(s),
            project: label,
            agent: s.agent.clone(),
        };
        (key, from)
    };
    let mut out = vec![];
    let mut asked: HashMap<String, Vec<Stored>> = HashMap::new();
    for q in asked::store::all(&db.conn)? {
        let Some(s) = sessions.get(&q.session_id) else {
            continue;
        };
        let (key, from) = source(s);
        asked
            .entry(q.session_id.clone())
            .or_default()
            .push(q.clone());
        out.extend(Entry::of(q, key, from));
    }
    for (sid, item) in items::all(&db.conn)? {
        let Some(s) = sessions.get(&sid) else {
            continue;
        };
        // an agent's question nobody answered is listed once, as the question it was asked as
        if shown::repeats_asked(&item, asked.get(&sid).map_or(&[], Vec::as_slice)) {
            continue;
        }
        let (key, from) = source(s);
        out.extend(Entry::read(item, key, from));
    }
    Ok(out)
}

/// The project a session belongs to as the board has it: its repo, else its folder, with the name
/// the board gives it (`other` for a session with no folder, or in a temp one).
fn project_of(s: &Session) -> (String, String) {
    key_and_label(s.repo_root.as_deref().or(s.cwd.as_deref()).unwrap_or(""))
}

/// The project of a folder: its repo, else the folder itself.
fn project_at(dir: &Path) -> (String, String) {
    let dir = dir.to_string_lossy();
    key_and_label(&crate::scan::repo_root(&dir, &mut HashMap::new()).unwrap_or(dir.into_owned()))
}

fn key_and_label(key: &str) -> (String, String) {
    let label = project_label(key).unwrap_or_else(|| "other".to_string());
    (key.to_string(), label)
}

/// Does the project (key and name) answer to what was asked for: its name in any case, or its path?
fn is_project(asked: &str, key: &str, label: &str) -> bool {
    let asked = asked.trim().trim_end_matches('/');
    asked.eq_ignore_ascii_case(label) || asked == key || asked == home_rel(key)
}

/// Make the log. With no words and no project it is the project of `cwd`, unless `everywhere`; with
/// words it looks in every project unless one is named.
pub fn build(db: &Db, cfg: &Config, opts: &Options, cwd: Option<&Path>, now: i64) -> Result<Log> {
    let q = query::parse(&opts.words);
    if !opts.words.is_empty() && q.is_empty() {
        bail!("nothing to search for in those words");
    }
    // the project the log is about: the one named, else the current folder's when nothing was searched
    let here = match (&opts.project, opts.words.is_empty() && !opts.everywhere) {
        (None, true) => cwd.map(project_at),
        _ => None,
    };
    let mut found = entries(db, cfg, opts.all)?;
    found.retain(|e| !opts.open || e.status == "open");
    if let Some(name) = &opts.project {
        found.retain(|e| is_project(name, &e.project, &e.from.project));
    } else if let Some((key, _)) = &here {
        found.retain(|e| &e.project == key);
    }
    if !q.is_empty() {
        found.retain(|e| {
            let text = e.searched().to_lowercase();
            q.units.iter().filter(|u| text.contains(&u.needle)).count() >= q.need()
        });
    }
    // decisions first, newest first; then the open questions, newest first
    found.sort_by_key(|e| (e.status == "open", std::cmp::Reverse(e.at)));
    let decisions = found.iter().filter(|e| e.status != "open").count();
    let open = found.len() - decisions;
    let more = found.len().saturating_sub(opts.limit);
    found.truncate(opts.limit);

    let project = opts
        .project
        .clone()
        .or_else(|| here.as_ref().map(|h| h.1.clone()));
    let items = render(found, now);
    let header = header(&project, &opts.words, opts.open, decisions, open);
    let empty = items.is_empty().then(|| {
        if opts.words.is_empty() && project.is_some() {
            "Nothing logged here yet. `eye decisions <words>` looks in every project.".to_string()
        } else if opts.words.is_empty() && opts.project.is_none() && !opts.open {
            "Nothing logged yet.".to_string()
        } else {
            "Nothing matches.".to_string()
        }
    });
    Ok(Log {
        header,
        project,
        words: opts.words.clone(),
        decisions,
        open,
        more,
        items,
        empty,
    })
}

pub(crate) fn plural(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

fn header(
    project: &Option<String>,
    words: &[String],
    open: bool,
    decisions: usize,
    n: usize,
) -> String {
    let scope = match (project, words.is_empty()) {
        (Some(p), true) => p.clone(),
        (Some(p), false) => format!("{p} matching \"{}\"", words.join(" ")),
        (None, false) => format!("matching \"{}\"", words.join(" ")),
        (None, true) => "all projects".to_string(),
    };
    let questions = plural(n, "open question", "open questions");
    if open {
        format!("{scope} · {questions}")
    } else {
        format!(
            "{scope} · {}, {questions}",
            plural(decisions, "decision", "decisions")
        )
    }
}

const TEXT_WIDTH: usize = 60;
const TITLE_WIDTH: usize = 28;

fn cut(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        return s.to_string();
    }
    let head: String = s.chars().take(max.saturating_sub(1)).collect();
    format!("{head}…")
}

/// The items with their lines, columns lined up: the date, the status, the text, then the session.
fn render(entries: Vec<Entry>, now: i64) -> Vec<Item> {
    let dates: Vec<String> = entries.iter().map(|e| fmt_day(e.at, now)).collect();
    let date_w = dates.iter().map(|d| d.chars().count()).max().unwrap_or(0);
    let status_w = entries
        .iter()
        .filter(|e| e.status != "open")
        .map(|e| e.status.len())
        .max()
        .unwrap_or(0);
    // "27 Nov  picked   " and "open as of 27 Nov: " start their text in the same column
    let dated = 1 + date_w + 2 + status_w + 2;
    let open = 1 + "open as of ".len() + date_w + 2;
    let prefix_w = dated.max(open);
    let texts: Vec<String> = entries.iter().map(|e| cut(&e.text(), TEXT_WIDTH)).collect();
    let text_w = texts.iter().map(|t| t.chars().count()).max().unwrap_or(0);
    entries
        .into_iter()
        .zip(dates)
        .zip(texts)
        .map(|((e, date), shown)| {
            let prefix = if e.status == "open" {
                format!(" open as of {date:>date_w$}: ")
            } else {
                format!(" {date:>date_w$}  {:<status_w$}  ", e.status)
            };
            let line = format!(
                "{prefix:<prefix_w$}{shown:<text_w$}  \"{}\" · {}",
                cut(&e.from.title, TITLE_WIDTH),
                short_id(&e.from.id)
            );
            let text = e.text();
            let label = if e.status == "open" {
                format!("open as of {date}")
            } else {
                e.status.to_string()
            };
            Item {
                status: e.status.to_string(),
                at: e.at,
                date,
                label,
                text,
                question: e.question,
                answer: e.answer,
                note: e.note,
                source: if e.read { "read" } else { "asked" },
                quote: e.quote,
                from: e.from,
                line: printable(&line),
            }
        })
        .collect()
}

impl Log {
    /// What `eye decisions` prints: the header, then a line per item, then what was left out.
    pub fn lines(&self) -> Vec<String> {
        let mut out = vec![printable(&self.header)];
        out.extend(self.items.iter().map(|i| i.line.clone()));
        if let Some(e) = &self.empty {
            out.push(e.clone());
        }
        if self.more > 0 {
            out.push(format!("… and {} more (--limit)", self.more));
        }
        out
    }

    /// What `--json` prints, and what the `/eye` skill reads.
    pub fn to_json(&self) -> Value {
        json!({
            "header": self.header,
            "project": self.project,
            "words": self.words,
            "decisions": self.decisions,
            "open": self.open,
            "more": self.more,
            "items": self.items.iter().map(|i| json!({
                "status": i.status,
                "at": i.at,
                "date": i.date,
                "label": i.label,
                "text": i.text,
                "question": i.question,
                "answer": i.answer,
                "note": i.note,
                "source": i.source,
                "quote": i.quote,
                "session": {
                    "id": i.from.id,
                    "short_id": short_id(&i.from.id),
                    "title": i.from.title,
                    "project": i.from.project,
                    "agent": i.from.agent,
                },
                "line": i.line,
            })).collect::<Vec<_>>(),
        })
    }
}

#[cfg(test)]
mod tests;
#[cfg(test)]
mod tests_everywhere;
