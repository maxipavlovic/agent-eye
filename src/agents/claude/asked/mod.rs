//! The multiple-choice questions of a Claude Code transcript, and what you answered. Claude asks
//! them with the `AskUserQuestion` tool. A `tool_use` line holds the questions and their options.
//! The answer comes back on a `user` line, as a `tool_result` whose `toolUseResult` holds the
//! answers (an object from each question to what you picked) and any note you typed. The two lines
//! are paired by the call's id. A read can end between them, so a call with no result yet goes in
//! the carry, and the read that goes on settles it.
//!
//! These records are Claude Code's own and not documented: they are read defensively, and a
//! shape that is not there is "no answer", never an empty pick.

use super::super::append_only::for_each_line;
use crate::agents::{Asked, AskedStatus};
use crate::util::iso_to_ms;
use anyhow::Result;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::Path;

/// The tool's name in the transcript.
const TOOL: &str = "AskUserQuestion";
/// How many calls without a result a read hands on. An older one stays open in what is stored.
const PENDING_CAP: usize = 32;

/// One call: when it was made, and its questions.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct Call {
    ts: i64,
    questions: Vec<Question>,
}

/// One question of a call, with what is needed to read its answer.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct Question {
    text: String,
    header: String,
    multi: bool,
    /// The labels of its options: a pick that allowed several comes back as one string, and the
    /// labels tell where one pick ends.
    labels: Vec<String>,
}

fn s<'a>(v: &'a Value, k: &str) -> Option<&'a str> {
    v.get(k).and_then(Value::as_str)
}

impl Call {
    /// The questions of an `input` (a `tool_use`) or of a `toolUseResult`: both hold the same
    /// list. None when it is not a list of questions.
    fn of(ts: i64, holder: &Value) -> Option<Call> {
        let list = holder.get("questions")?.as_array()?;
        let questions: Vec<Question> = list
            .iter()
            .map(|q| Question {
                text: s(q, "question").unwrap_or("").trim().to_string(),
                header: s(q, "header").unwrap_or("").trim().to_string(),
                multi: q.get("multiSelect").and_then(Value::as_bool) == Some(true),
                labels: q
                    .get("options")
                    .and_then(Value::as_array)
                    .map(|o| {
                        o.iter()
                            .filter_map(|o| s(o, "label"))
                            .map(String::from)
                            .collect()
                    })
                    .unwrap_or_default(),
            })
            .collect();
        (!questions.is_empty()).then_some(Call { ts, questions })
    }
}

impl Call {
    /// Each question as an open item, with the question it came from. A question with no text
    /// cannot be told from its answer (the answers are keyed by text), so it is left out.
    fn items<'a>(&'a self, id: &'a str) -> impl Iterator<Item = (Asked, &'a Question)> + 'a {
        self.questions
            .iter()
            .enumerate()
            .filter(|(_, q)| !q.text.is_empty())
            .map(move |(i, q)| {
                let item = Asked {
                    key: format!("{id}:{i}"),
                    ts: self.ts,
                    answered_at: None,
                    question: q.text.clone(),
                    header: q.header.clone(),
                    answers: vec![],
                    note: None,
                    status: AskedStatus::Open,
                };
                (item, q)
            })
    }
}

impl Question {
    /// What you picked, from the answer the result holds for the question: one text, or a list.
    /// A question that allowed several comes back as its labels joined by ", ", then whatever you
    /// typed. Nothing for an empty answer.
    fn picks(&self, answer: &Value) -> Vec<String> {
        let picks: Vec<String> = match answer {
            Value::String(text) if self.multi => self.split(text.trim()),
            Value::String(text) => vec![text.trim().to_string()],
            Value::Array(list) => list
                .iter()
                .filter_map(Value::as_str)
                .map(|p| p.trim().to_string())
                .collect(),
            _ => vec![],
        };
        picks.into_iter().filter(|p| !p.is_empty()).collect()
    }

    /// The labels at the start of `text` (the longest that fits first, so a label with a comma in
    /// it stays whole), and the rest as one pick: what was typed beside them.
    fn split(&self, text: &str) -> Vec<String> {
        let mut rest = text;
        let mut picks = vec![];
        while let Some(label) = self
            .labels
            .iter()
            .filter(|l| !l.is_empty() && (rest == l.as_str() || starts_with_label(rest, l)))
            .max_by_key(|l| l.len())
        {
            picks.push(label.clone());
            rest = rest[label.len()..].strip_prefix(", ").unwrap_or("");
        }
        picks.push(rest.to_string());
        picks
    }
}

/// Does `text` start with `label` followed by ", "?
fn starts_with_label(text: &str, label: &str) -> bool {
    text.strip_prefix(label)
        .is_some_and(|r| r.starts_with(", "))
}

/// Collects the questions of the lines it is shown, in file order, and the calls still waiting for
/// their answer.
pub(super) struct Asking {
    pending: Vec<(String, Call)>,
    found: Vec<Asked>,
    /// Calls settled in this read: a line that repeats one of them (a transcript can) asks nothing.
    settled: Vec<String>,
}

impl Asking {
    /// Start from the calls an earlier read left in its carry, under `asked` (None: nothing waits).
    pub(super) fn resume(carry: Option<&Value>) -> Asking {
        let pending = carry
            .and_then(|c| c.get("asked"))
            .and_then(|v| serde_json::from_value(v.clone()).ok())
            .unwrap_or_default();
        Asking {
            pending,
            found: vec![],
            settled: vec![],
        }
    }

    /// Take one transcript line of type `ty`. Sub-agent lines and lines without a time are left
    /// out, as the turn reader leaves them.
    pub(super) fn line(&mut self, v: &Value, ty: &str) {
        if v.get("isSidechain").and_then(Value::as_bool) == Some(true) {
            return;
        }
        let Some(ts) = s(v, "timestamp").and_then(iso_to_ms) else {
            return;
        };
        let Some(Value::Array(blocks)) = v.get("message").and_then(|m| m.get("content")) else {
            return;
        };
        for b in blocks {
            match (ty, s(b, "type")) {
                ("assistant", Some("tool_use")) if s(b, "name") == Some(TOOL) => self.ask(b, ts),
                ("user", Some("tool_result")) => self.answer(v, b, ts),
                _ => {}
            }
        }
    }

    fn ask(&mut self, b: &Value, ts: i64) {
        let Some(id) = s(b, "id") else { return };
        let known =
            self.pending.iter().any(|(p, _)| p == id) || self.settled.iter().any(|p| p == id);
        if known {
            return;
        }
        if let Some(call) = b.get("input").and_then(|i| Call::of(ts, i)) {
            self.pending.push((id.to_string(), call));
        }
    }

    /// A tool result: the answer to a call that waits, or the answer to one whose line an earlier
    /// read passed before eye kept the carry (it names its questions itself).
    fn answer(&mut self, line: &Value, b: &Value, ts: i64) {
        let Some(id) = s(b, "tool_use_id") else {
            return;
        };
        let error = b.get("is_error").and_then(Value::as_bool) == Some(true);
        let tur = line.get("toolUseResult");
        let answered = tur
            .and_then(|t| t.get("answers"))
            .is_some_and(Value::is_object);
        match self.pending.iter().position(|(p, _)| p == id) {
            Some(i) if error => {
                let (id, call) = self.pending.remove(i);
                self.turned_down(&id, &call, ts, s(line, "userFeedback"));
            }
            Some(i) if answered => {
                let (id, call) = self.pending.remove(i);
                self.settle(&id, &call, tur, ts);
            }
            // a repeat of the result without the answers: the call is still waiting
            Some(_) => {}
            None if answered && !error && !self.settled.iter().any(|p| p == id) => {
                if let Some(call) = tur.and_then(|t| Call::of(ts, t)) {
                    self.settle(id, &call, tur, ts);
                }
            }
            None => {}
        }
    }

    /// The call's questions with what `toolUseResult` says about each. A question with no answer
    /// in it is turned down.
    fn settle(&mut self, id: &str, call: &Call, tur: Option<&Value>, ts: i64) {
        let answers = tur.and_then(|t| t.get("answers"));
        let notes = tur.and_then(|t| t.get("annotations"));
        for (mut item, q) in call.items(id) {
            item.answers = answers
                .and_then(|a| a.get(&q.text))
                .map(|a| q.picks(a))
                .unwrap_or_default();
            item.note = notes
                .and_then(|n| n.get(&q.text))
                .and_then(|n| s(n, "notes"))
                .map(str::trim)
                .filter(|n| !n.is_empty())
                .map(String::from);
            item.status = if item.answers.is_empty() {
                AskedStatus::Declined
            } else {
                AskedStatus::Answered
            };
            item.answered_at = Some(ts);
            self.found.push(item);
        }
        self.settled.push(id.to_string());
    }

    /// An error result: you turned the call down. What you typed when you did goes on its first
    /// question.
    fn turned_down(&mut self, id: &str, call: &Call, ts: i64, feedback: Option<&str>) {
        for (n, (mut item, _)) in call.items(id).enumerate() {
            item.note = feedback
                .filter(|_| n == 0)
                .map(str::trim)
                .filter(|f| !f.is_empty())
                .map(String::from);
            item.status = AskedStatus::Declined;
            item.answered_at = Some(ts);
            self.found.push(item);
        }
        self.settled.push(id.to_string());
    }

    /// The questions settled, and those still open (one list: a question comes once), in the order
    /// they were first found; and the calls to carry to the next read.
    pub(super) fn finish(mut self) -> (Vec<Asked>, Option<Value>) {
        for (id, call) in &self.pending {
            self.found.extend(call.items(id).map(|(item, _)| item));
        }
        let mut out: Vec<Asked> = vec![];
        for item in self.found {
            match out.iter_mut().find(|o| o.key == item.key) {
                Some(o) if item.status != AskedStatus::Open => *o = item,
                Some(_) => {}
                None => out.push(item),
            }
        }
        let keep = self.pending.len().saturating_sub(PENDING_CAP);
        let carry = &self.pending[keep..];
        let carry = (!carry.is_empty()).then(|| serde_json::json!(carry));
        (out, carry)
    }

    /// Could this raw line matter, so that it is worth parsing? A question, an answer (it holds
    /// `answers`), or the result of a call that waits.
    fn may_matter(&self, line: &[u8]) -> bool {
        let has = |needle: &[u8]| line.windows(needle.len()).any(|w| w == needle);
        has(TOOL.as_bytes())
            || has(b"\"answers\"")
            || self.pending.iter().any(|(id, _)| has(id.as_bytes()))
    }
}

/// The questions of the whole transcript at `path`, each with its answer: what `Agent::asked`
/// reports. Only the lines that can matter are parsed.
pub(super) fn read(path: &Path) -> Result<Vec<Asked>> {
    let mut asking = Asking::resume(None);
    for_each_line(path, 0, |line| {
        if !asking.may_matter(line) {
            return;
        }
        let Ok(v) = serde_json::from_slice::<Value>(line) else {
            return;
        };
        if let Some(ty) = s(&v, "type") {
            asking.line(&v, ty);
        }
    })?;
    Ok(asking.finish().0)
}

#[cfg(test)]
mod tests;
