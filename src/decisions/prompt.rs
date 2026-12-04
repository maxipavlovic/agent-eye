//! What the decisions pass asks a model, word for word as it passed the check (`docs/decisions.md`):
//! the system text, the shape of the answer, and how the conversation and the items so far are laid
//! out. The text is agent-neutral, so any agent that passed can run it. A test holds the text as a
//! fixed string: a changed word is a different prompt, and the check has to be run again.

use super::convo::{Turn, Who};
use serde_json::{json, Value};

/// The system text. Kept in a file of its own, like the summary's.
pub const SYSTEM: &str = include_str!("prompt.txt");

/// The shape of the answer.
pub fn schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "decisions": {"type": "array", "items": {
                "type": "object",
                "properties": {
                    "text": {"type": "string"},
                    "status": {"type": "string", "enum": ["accepted", "rejected", "deferred"]},
                    "quote": {"type": "string"},
                },
                "required": ["text", "status", "quote"],
            }},
            "open_questions": {"type": "array", "items": {
                "type": "object",
                "properties": {"text": {"type": "string"}, "quote": {"type": "string"}},
                "required": ["text", "quote"],
            }},
        },
        "required": ["decisions", "open_questions"],
    })
}

/// What the model reads: the session's title, the items so far when this is a later part, and the
/// messages, each numbered from `offset` so a part goes on where the one before it ended.
pub fn input(title: &str, previous: Option<&Value>, turns: &[Turn], offset: usize) -> String {
    let body: Vec<String> = turns
        .iter()
        .enumerate()
        .map(|(i, t)| {
            let who = match t.who {
                Who::User => "USER",
                Who::Agent => "AGENT",
            };
            format!("### {who} (message {})\n{}", offset + i + 1, t.text)
        })
        .collect();
    let (items, part) = match previous {
        Some(p) => (
            format!("PREVIOUS ITEMS (from the earlier part)\n{p}\n\n"),
            " (next part)",
        ),
        None => (String::new(), ""),
    };
    format!(
        "SESSION: {title}\n\n{items}CONVERSATION{part}\n\n{}",
        body.join("\n\n")
    )
}

#[cfg(test)]
mod tests;
