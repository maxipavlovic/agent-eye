//! A Claude Code transcript as the decisions pass reads it (`Agent::read_dialogue`): your words,
//! each thing the agent said in words, the multiple-choice questions it put to you, what came
//! back for them, and the plans it proposed, in the order the lines were written. Tool calls and
//! tool output are left out.
//!
//! It is the conversation of `read_conversation` with two differences. A turn is not one message:
//! the agent's lines stay apart, so a question sits between the words before it and the words
//! after your answer, and the pass cuts each line on its own. And nothing is cut here but the
//! plan and the record of an answer, which have the evaluation's limits.
//!
//! What a prompt is stays `typed_prompt`'s rule, so the dialogue holds the same prompts as the
//! conversation. The question tool's records are Claude Code's own and not documented: a shape that
//! is not there leaves the line out.

use super::conversation::contains;
use super::prompt::typed_prompt;
use super::transcript::{is_queued_prompt, result_text};
use crate::conversation::{Message, ANSWER, ASKS, PLAN};
use crate::util::{head_chars, iso_to_ms};
use serde_json::Value;
use std::collections::HashSet;
use std::io::BufRead;

/// The tools whose calls the dialogue keeps, by their names in the transcript.
const ASK_TOOL: &str = "AskUserQuestion";
const PLAN_TOOL: &str = "ExitPlanMode";
/// The most characters of a plan and of the record of an answer: the limits the decisions check
/// was run with.
const PLAN_CAP: usize = 1_500;
const ANSWER_CAP: usize = 1_500;

/// The dialogue of the transcript `r` reads.
pub fn dialogue(r: &mut dyn BufRead) -> Vec<Message> {
    let mut out: Vec<Message> = vec![];
    // the question calls still waiting for the line that answers them
    let mut waiting: HashSet<String> = HashSet::new();
    let mut buf: Vec<u8> = vec![];
    loop {
        buf.clear();
        match r.read_until(b'\n', &mut buf) {
            Ok(0) | Err(_) => break,
            Ok(_) => {}
        }
        let line = buf.strip_suffix(b"\n").unwrap_or(&buf);
        let user = contains(line, b"\"type\":\"user\"");
        let queued =
            !user && line.starts_with(b"{\"type\":\"attachment\"") && is_queued_prompt(line);
        let assistant = !user && !queued && contains(line, b"\"type\":\"assistant\"");
        if !user && !queued && !assistant {
            continue;
        }
        // A tool result is the bulk of a transcript and no prompt, unless it answers a question or
        // carries the user's comment on a refused call.
        if user
            && contains(line, b"\"type\":\"tool_result\"")
            && !contains(line, b"\"type\":\"text\"")
            && !contains(line, b"the user said:")
            && !waiting.iter().any(|id| contains(line, id.as_bytes()))
        {
            continue;
        }
        let Ok(v) = serde_json::from_slice::<Value>(line) else {
            continue;
        };
        if v.get("isSidechain").and_then(Value::as_bool) == Some(true) {
            continue;
        }
        let ts = v
            .get("timestamp")
            .and_then(Value::as_str)
            .and_then(iso_to_ms);
        match v.get("type").and_then(Value::as_str) {
            Some("user" | "attachment") => {
                let answers = answers(&v, &mut waiting);
                if answers.is_empty() {
                    if let Some(text) = typed_prompt(&v) {
                        out.push(Message::whole("user", &text, ts, 0));
                    }
                }
                // what you typed with a refused question is in its record already
                for a in answers {
                    let text = format!("{ANSWER}{}", head_chars(&a, ANSWER_CAP));
                    out.push(Message::whole("user", &text, ts, 0));
                }
            }
            Some("assistant") => {
                if let Some((text, tools)) = said(&v, &mut waiting) {
                    out.push(Message::whole("assistant", &text, ts, tools));
                }
            }
            _ => {}
        }
    }
    out
}

/// The records of the answers a `user` line holds, for the question calls that waited for one.
fn answers(v: &Value, waiting: &mut HashSet<String>) -> Vec<String> {
    let Some(Value::Array(blocks)) = v.get("message").and_then(|m| m.get("content")) else {
        return vec![];
    };
    blocks
        .iter()
        .filter(|b| b.get("type").and_then(Value::as_str) == Some("tool_result"))
        .filter(|b| {
            b.get("tool_use_id")
                .and_then(Value::as_str)
                .is_some_and(|id| waiting.remove(id))
        })
        .map(|b| result_text(b.get("content")))
        .collect()
}

/// What one `assistant` line says: its words, its questions and its plan, in the order they come
/// in the line, and how many tool calls it made. None when it says nothing in words.
fn said(v: &Value, waiting: &mut HashSet<String>) -> Option<(String, u32)> {
    let Some(Value::Array(blocks)) = v.get("message").and_then(|m| m.get("content")) else {
        return None;
    };
    let mut parts: Vec<String> = vec![];
    let mut tools = 0;
    for b in blocks {
        match b.get("type").and_then(Value::as_str) {
            Some("text") => {
                let text = b.get("text").and_then(Value::as_str).unwrap_or("").trim();
                if !text.is_empty() {
                    parts.push(text.to_string());
                }
            }
            Some("tool_use") => {
                tools += 1;
                let input = b.get("input");
                match b.get("name").and_then(Value::as_str) {
                    Some(ASK_TOOL) => {
                        if let Some(id) = b.get("id").and_then(Value::as_str) {
                            waiting.insert(id.to_string());
                        }
                        parts.extend(input.and_then(questions).map(|q| format!("{ASKS}{q}")));
                    }
                    Some(PLAN_TOOL) => {
                        let plan = input.and_then(|i| i.get("plan")).and_then(Value::as_str);
                        parts.extend(plan.map(|p| format!("{PLAN}{}", head_chars(p, PLAN_CAP))));
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }
    (!parts.is_empty()).then(|| (parts.join("\n"), tools))
}

/// The questions of a call's input, each with the labels of its options in brackets, joined by
/// " | ". None when the input holds no question.
fn questions(input: &Value) -> Option<String> {
    let list = input.get("questions")?.as_array()?;
    let asked: Vec<String> = list
        .iter()
        .map(|q| {
            let text = q.get("question").and_then(Value::as_str).unwrap_or("");
            let labels: Vec<&str> = q
                .get("options")
                .and_then(Value::as_array)
                .map(|o| {
                    o.iter()
                        .map(|o| o.get("label").and_then(Value::as_str).unwrap_or(""))
                        .collect()
                })
                .unwrap_or_default();
            if labels.is_empty() {
                text.to_string()
            } else {
                format!("{text} ({})", labels.join(", "))
            }
        })
        .collect();
    (!asked.is_empty()).then(|| asked.join(" | "))
}

#[cfg(test)]
mod tests;
