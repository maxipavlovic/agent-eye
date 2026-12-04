//! A session's conversation as the decisions pass reads it, the same for every agent: what you
//! typed, what the agent replied in words, and what its reader (`Agent::read_dialogue`) adds to
//! them, such as the multiple-choice questions it asked with your picks. No tool output, and no
//! tool calls. The reader gives the order things happened in; this module cuts the messages and
//! joins the agent's lines into the replies the model reads, the way the decisions check did.

use crate::conversation::Message;
use crate::util::head_chars;

/// The most characters of an agent's reply the model reads; the middle of a longer one is cut.
pub const AGENT_CAP: usize = 1_500;
/// The same, for a conversation so long that the whole of it would be too much to read.
pub const LONG_AGENT_CAP: usize = 600;
/// A conversation longer than this, rendered, has its replies cut to [`LONG_AGENT_CAP`].
pub const LONG_CHARS: usize = 450_000;
/// The most characters of one message of yours the model reads.
pub const USER_CAP: usize = 6_000;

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
    /// How long it was before it was cut, in characters. An agent's reply grows while the agent
    /// goes on speaking after a task ends with no prompt of yours between, and this is how a read
    /// that stopped inside it knows (`pass`).
    pub full: usize,
}

/// The conversation: replies cut to [`AGENT_CAP`], or to [`LONG_AGENT_CAP`] when the whole would
/// pass [`LONG_CHARS`].
pub fn conversation(messages: &[Message]) -> Vec<Turn> {
    let turns = build(messages, AGENT_CAP);
    if rendered_len(&turns) > LONG_CHARS {
        return build(messages, LONG_AGENT_CAP);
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

/// The conversation with each message of the agent cut to `cap` characters and yours to
/// [`USER_CAP`].
pub fn build(messages: &[Message], cap: usize) -> Vec<Turn> {
    let mut out: Vec<Turn> = vec![];
    for m in messages {
        let text = &m.text;
        let full = text.chars().count();
        if m.role == "user" {
            push(&mut out, Who::User, head_chars(text, USER_CAP), full, m.ts);
        } else {
            push(&mut out, Who::Agent, cut(text, cap), full, m.ts);
        }
    }
    out
}

/// A message to the model; one with no words is left out, and one agent message after another is
/// one reply.
fn push(out: &mut Vec<Turn>, who: Who, text: String, full: usize, ts: Option<i64>) {
    if text.is_empty() {
        return;
    }
    match out.last_mut() {
        Some(last) if who == Who::Agent && last.who == Who::Agent => {
            last.text.push('\n');
            last.text.push_str(&text);
            // the join is one character
            last.full += 1 + full;
            last.ts = ts.or(last.ts);
        }
        _ => out.push(Turn {
            who,
            text,
            ts,
            full,
        }),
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

#[cfg(test)]
mod tests;
