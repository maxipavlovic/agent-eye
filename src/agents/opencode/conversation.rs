//! A session of OpenCode as a conversation: your prompts and OpenCode's replies, a turn's replies
//! joined, with the turn's tool-call count.

use super::events::Ev;
use super::store;
use crate::conversation::{Make, Message};
use anyhow::Result;
use std::path::Path;

/// The conversation of the session at `path`, each message cut at the panel's length.
pub fn conversation(path: &Path) -> Result<Vec<Message>> {
    messages(path, Message::new)
}

/// The same messages whole, for the decisions pass, which cuts them itself.
pub fn dialogue(path: &Path) -> Result<Vec<Message>> {
    messages(path, Message::uncut)
}

/// The replies and tool calls since the last prompt.
#[derive(Default)]
struct Turn {
    texts: Vec<String>,
    tools: u32,
    ts: Option<i64>,
}

impl Turn {
    fn flush(&mut self, out: &mut Vec<Message>, make: Make) {
        let t = std::mem::take(self);
        if !t.texts.is_empty() || t.tools > 0 {
            out.push(make("assistant", &t.texts.join("\n\n"), t.ts, t.tools));
        }
    }
}

fn messages(path: &Path, make: Make) -> Result<Vec<Message>> {
    let mut out: Vec<Message> = vec![];
    let mut turn = Turn::default();
    for e in store::events(path)? {
        match e {
            Ev::Prompt { ts, text } => {
                turn.flush(&mut out, make);
                out.push(make("user", &text, Some(ts), 0));
            }
            Ev::Reply { ts, text } => {
                turn.texts.push(text);
                turn.ts = Some(ts);
            }
            Ev::Tool { ts, .. } => {
                turn.tools += 1;
                turn.ts = Some(ts);
            }
            Ev::Usage { .. } => {}
        }
    }
    turn.flush(&mut out, make);
    Ok(out)
}
