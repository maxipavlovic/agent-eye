//! A session's conversation as the decisions pass reads it, the same for every agent: what you
//! typed and what the agent replied in words, the agent's multiple-choice questions with your
//! picks, and nothing else. No tool output, and no tool calls (a message only knows how many it
//! made). It is built from what each agent's `read_conversation` and `asked` report.
//!
//! One part is out of the order it happened in: a turn is one message of the conversation, however
//! many times the agent spoke in it, so the questions the agent asked in a turn and your picks come
//! first and its words after them. What it wrote at the end of the turn, where it offers and asks,
//! then follows your picks.

use crate::agents::{Asked, AskedStatus};
use crate::conversation::Message;
use crate::summarize::mask_secrets;
use crate::util::head_chars;

/// The most characters of an agent's reply the model reads; the middle of a longer one is cut.
pub const AGENT_CAP: usize = 1_500;
/// The same, for a conversation so long that the whole of it would be too much to read.
pub const LONG_AGENT_CAP: usize = 600;
/// A conversation longer than this, rendered, has its replies cut to [`LONG_AGENT_CAP`].
pub const LONG_CHARS: usize = 450_000;
/// The most characters of one question or pick shown.
const ASKED_CAP: usize = 300;

/// A question, a pick or a note as the model reads it: cut, and with secrets masked (the
/// conversation's own messages are masked when they are read).
fn shown(text: &str) -> String {
    mask_secrets(&head_chars(text, ASKED_CAP))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Who {
    User,
    Agent,
}

/// One message the model reads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Turn {
    pub who: Who,
    pub text: String,
    /// When it was said, when the agent says.
    pub ts: Option<i64>,
}

/// The conversation: replies cut to [`AGENT_CAP`], or to [`LONG_AGENT_CAP`] when the whole would
/// pass [`LONG_CHARS`].
pub fn conversation(messages: &[Message], asked: &[Asked]) -> Vec<Turn> {
    let turns = build(messages, asked, AGENT_CAP);
    if rendered_len(&turns) > LONG_CHARS {
        return build(messages, asked, LONG_AGENT_CAP);
    }
    turns
}

/// How long the turns are once laid out for the model, the headers of the messages included.
pub fn rendered_len(turns: &[Turn]) -> usize {
    turns.iter().enumerate().map(|(i, t)| len_of(i, t)).sum()
}

/// The part of [`rendered_len`] that one turn, the `i`th, takes: its header, its text and the
/// blank line before it.
pub fn len_of(i: usize, t: &Turn) -> usize {
    let who = match t.who {
        Who::User => "USER",
        Who::Agent => "AGENT",
    };
    // "\n\n" + "### WHO (message N)\n" + text
    2 + format!("### {who} (message {})\n", i + 1).len() + t.text.chars().count()
}

/// The conversation with agent replies cut to `cap` characters.
pub fn build(messages: &[Message], asked: &[Asked], cap: usize) -> Vec<Turn> {
    let mut groups = groups(asked).into_iter().peekable();
    let mut out: Vec<Turn> = vec![];
    let mut now = 0;
    for m in messages {
        let ts = m.ts.unwrap_or(now);
        now = ts;
        if m.role == "user" {
            push(&mut out, Who::User, m.text.trim().to_string(), m.ts);
            continue;
        }
        while let Some(g) = groups.next_if(|g| g.ts <= ts) {
            g.add_to(&mut out);
        }
        push(&mut out, Who::Agent, cut(m.text.trim(), cap), m.ts);
    }
    for g in groups {
        g.add_to(&mut out);
    }
    out
}

/// A message to the model; one with no words is left out, and one agent turn after another is one
/// reply.
fn push(out: &mut Vec<Turn>, who: Who, text: String, ts: Option<i64>) {
    if text.is_empty() {
        return;
    }
    match out.last_mut() {
        Some(last) if who == Who::Agent && last.who == Who::Agent => {
            last.text.push('\n');
            last.text.push_str(&text);
            last.ts = ts.or(last.ts);
        }
        _ => out.push(Turn { who, text, ts }),
    }
}

/// `text` with the middle cut out when it is longer than `cap` characters: its first and its last
/// half-`cap` stay.
fn cut(text: &str, cap: usize) -> String {
    let n = text.chars().count();
    if n <= cap {
        return text.to_string();
    }
    let half = cap / 2;
    let tail: String = text.chars().skip(n - half).collect();
    format!("{}\n[…]\n{tail}", head_chars(text, half))
}

/// The questions of one call of the agent's question tool, which are asked together.
struct Group<'a> {
    ts: i64,
    items: Vec<&'a Asked>,
}

/// The calls the questions came in, oldest first. A call's key is `<call id>:<index>`.
fn groups(asked: &[Asked]) -> Vec<Group<'_>> {
    let mut out: Vec<(&str, Group)> = vec![];
    for a in asked {
        let call = a.key.rsplit_once(':').map_or(a.key.as_str(), |(c, _)| c);
        match out.iter_mut().find(|(c, _)| *c == call) {
            Some((_, g)) => {
                g.ts = g.ts.min(a.ts);
                g.items.push(a);
            }
            None => out.push((
                call,
                Group {
                    ts: a.ts,
                    items: vec![a],
                },
            )),
        }
    }
    let mut groups: Vec<Group> = out.into_iter().map(|(_, g)| g).collect();
    groups.sort_by_key(|g| g.ts);
    groups
}

impl Group<'_> {
    /// The agent's question, then your answer when there is one.
    fn add_to(&self, out: &mut Vec<Turn>) {
        let questions: Vec<String> = self.items.iter().map(|a| shown(&a.question)).collect();
        push(
            out,
            Who::Agent,
            format!("[asks the user] {}", questions.join(" | ")),
            Some(self.ts),
        );
        let answered_at = self.items.iter().filter_map(|a| a.answered_at).max();
        let picks: Vec<String> = self
            .items
            .iter()
            .filter(|a| a.status == AskedStatus::Answered)
            .map(|a| {
                let note = a
                    .note
                    .as_deref()
                    .map_or(String::new(), |n| format!(" user notes: {}", shown(n)));
                format!(
                    "\"{}\"=\"{}\"{note}",
                    shown(&a.question),
                    shown(&a.answers.join("; "))
                )
            })
            .collect();
        let text = if !picks.is_empty() {
            format!(
                "[answer to the agent's question] User has answered your questions: {}.",
                picks.join(", ")
            )
        } else if self.items.iter().any(|a| a.status == AskedStatus::Declined) {
            "[answer to the agent's question] The user turned the question down.".to_string()
        } else {
            return;
        };
        push(out, Who::User, text, answered_at);
    }
}

#[cfg(test)]
mod tests;
