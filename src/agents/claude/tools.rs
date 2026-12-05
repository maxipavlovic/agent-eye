//! The tool calls of a Claude Code transcript, for `tool_day`: every `tool_use` paired with its
//! `tool_result`, which can land in a later read. A call is reported when its result is read, with
//! the time and the programs of the call; a call still waiting is carried (`Tools::finish`).
//!
//! How a result ends the call (counted on real transcripts, `docs/agents.md`):
//! - not an error: `ok`;
//! - "No such tool available": `unknown`;
//! - the permission checker, a built-in rule or a hook refused it before it ran ("Permission for
//!   this action was denied", "Permission to use ... has been denied", the tagged "Blocked: sleep
//!   ..." of a foreground sleep, a `PreToolUse` hook error): `blocked`;
//! - "The user doesn't want to ...": `interrupted` when the interrupt notice follows, else
//!   `declined`. The notice is a line of its own after the result, so the call waits for the next
//!   message of the conversation to say which. A file that ends there has no next message: every
//!   read that ends there reports the call once as `declined` and `provisional` and keeps carrying
//!   it, and the read that settles it reports it again;
//! - any other error: `error`.
//!
//! Only these words, at the start of the result, count: a failed command whose output says
//! "Permission denied" or "rejected" is an `error`, and so is a result of an MCP server that says
//! "denied".

use super::super::outputs::cap_str;
use super::transcript::{line_type, result_text};
use super::turns::is_interrupt;
use crate::agents::append_only::for_each_line;
use crate::tools::programs::{programs, Programs};
use crate::tools::{ToolCall, ToolOutcome};
use crate::util::iso_to_ms;
use anyhow::Result;
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::Path;
use std::sync::LazyLock;

/// Calls waiting for their result that a read carries to the next one. A call whose result never
/// comes (the session was killed) is the oldest, and is dropped past this.
const OPEN_CAP: usize = 64;
/// The most of a result looked at for its wording.
const WORDING_CAP: usize = 2_000;

/// A refusal by the permission checker, a rule or a built-in check: nobody was asked.
static RE_BLOCKED: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?s)^\s*Permission (for this (action|command)|to use .*?) (was|has been) denied")
        .expect("static regex")
});
/// A refusal by a built-in rule of Claude Code, which wraps it in an error tag ("Blocked: sleep 5
/// followed by: ... Foreground sleep is blocked"). Counted on real transcripts: every result that
/// begins this way is such a refusal of a `sleep`.
static RE_RULE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^<tool_use_error>Blocked:").expect("static regex"));
/// A refusal by a `PreToolUse` hook.
static RE_HOOK: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^PreToolUse:\S+ hook error").expect("static regex"));
/// What you said at a prompt ("... doesn't want to proceed with this tool use", "... to take this
/// action right now").
static RE_DECLINED: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^\s*The user doesn't want to").expect("static regex"));
static RE_UNKNOWN: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^<tool_use_error>Error: No such tool available").expect("static regex")
});

/// Did the permission checker or a hook refuse the call before it ran? This is the turn reader's
/// refusal too, which leaves Claude Code's own rules out: a sleep it will not run is no steering.
pub(super) fn is_blocked(text: &str) -> bool {
    let text = cap_str(text, WORDING_CAP);
    RE_BLOCKED.is_match(text) || RE_HOOK.is_match(text)
}

/// Did the call end before it ran because something refused it: the above, or a rule of Claude
/// Code's own?
pub(super) fn is_refused(text: &str) -> bool {
    is_blocked(text) || RE_RULE.is_match(cap_str(text, WORDING_CAP))
}

/// Did you say no at the prompt?
pub(super) fn is_declined(text: &str) -> bool {
    RE_DECLINED.is_match(cap_str(text, WORDING_CAP))
}

/// A call as it is carried between reads.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct Call {
    ts: i64,
    tool: String,
    programs: Vec<String>,
    #[serde(default)]
    starts: Vec<String>,
    out_bytes: i64,
    /// A refusal that was reported as `declined` ahead of its message (`Tools::finish`). A carry
    /// written before that (0.6.0-rc.1) holds refusals that a whole read counts, so they are
    /// reported.
    #[serde(default = "reported_before")]
    reported: bool,
}

fn reported_before() -> bool {
    true
}

impl Call {
    fn ended(self, outcome: ToolOutcome) -> ToolCall {
        ToolCall {
            ts: self.ts,
            tool: self.tool,
            outcome,
            programs: self.programs,
            starts: self.starts,
            out_bytes: self.out_bytes,
            provisional: false,
        }
    }
}

/// What a read of a transcript leaves for the next one.
#[derive(Debug, Default, Serialize, Deserialize)]
struct Carry {
    /// Calls with no result yet, oldest first, by `tool_use` id.
    open: Vec<(String, Call)>,
    /// Calls you said no to, waiting for the message that says whether you interrupted.
    held: Vec<Call>,
}

/// Pairs the calls of the lines it is shown, in file order.
pub(super) struct Tools {
    /// The lines are a sub-agent's, all of them side chains that count. In a session's own
    /// transcript a side chain is the sub-agent's work, read from its own file.
    sub: bool,
    carry: Carry,
    done: Vec<ToolCall>,
    last_ts: i64,
}

impl Tools {
    /// Start from what an earlier read carried (None: nothing waits).
    pub(super) fn resume(carry: Option<&Value>, sub: bool) -> Tools {
        let carry = carry
            .and_then(|c| serde_json::from_value(c.clone()).ok())
            .unwrap_or_default();
        Tools {
            sub,
            carry,
            done: vec![],
            last_ts: 0,
        }
    }

    /// Could this line change anything? Only lines that hold a call or its result, or the
    /// interrupt notice, and, while a refusal waits for the next message, any message.
    pub(super) fn wants(&self, line: &[u8]) -> bool {
        let has = |needle: &[u8]| line.windows(needle.len()).any(|w| w == needle);
        has(b"\"tool_use\"")
            || has(b"\"tool_result\"")
            || has(b"Request interrupted")
            || (!self.carry.held.is_empty()
                && matches!(line_type(line), None | Some("user" | "assistant")))
    }

    /// Take one transcript line of type `ty`.
    pub(super) fn line(&mut self, v: &Value, ty: &str) {
        if !self.sub && v.get("isSidechain").and_then(Value::as_bool) == Some(true) {
            return;
        }
        let ts = v
            .get("timestamp")
            .and_then(Value::as_str)
            .and_then(iso_to_ms);
        if let Some(t) = ts {
            self.last_ts = t;
        }
        match ty {
            "assistant" => self.assistant(v, ts),
            "user" => self.user(v),
            _ => {}
        }
    }

    fn assistant(&mut self, v: &Value, ts: Option<i64>) {
        // the agent went on after a refusal
        self.settle(ToolOutcome::Declined);
        let Some(Value::Array(blocks)) = v.get("message").and_then(|m| m.get("content")) else {
            return;
        };
        let ts = ts.unwrap_or(self.last_ts);
        for b in blocks {
            if b.get("type").and_then(Value::as_str) != Some("tool_use") || ts == 0 {
                continue;
            }
            let (Some(name), Some(id)) = (
                b.get("name").and_then(Value::as_str),
                b.get("id").and_then(Value::as_str),
            ) else {
                continue;
            };
            let ran = match (name, b.pointer("/input/command").and_then(Value::as_str)) {
                ("Bash", Some(cmd)) => programs(cmd),
                _ => Programs::default(),
            };
            self.carry.open.push((
                id.to_string(),
                Call {
                    ts,
                    tool: name.to_string(),
                    programs: ran.all,
                    starts: ran.starts,
                    out_bytes: 0,
                    reported: false,
                },
            ));
            if self.carry.open.len() > OPEN_CAP {
                self.carry.open.remove(0);
            }
        }
    }

    fn user(&mut self, v: &Value) {
        if v.get("isMeta").and_then(Value::as_bool) == Some(true) {
            return;
        }
        let Some(content) = v.get("message").and_then(|m| m.get("content")) else {
            return;
        };
        let mut results: Vec<&Value> = vec![];
        let (mut notice, mut typed) = (false, false);
        match content {
            Value::String(t) => {
                notice = is_interrupt(t);
                typed = !notice;
            }
            Value::Array(blocks) => {
                for b in blocks {
                    match b.get("type").and_then(Value::as_str) {
                        Some("tool_result") => results.push(b),
                        Some("text") => {
                            let interrupt = b
                                .get("text")
                                .and_then(Value::as_str)
                                .is_some_and(is_interrupt);
                            notice |= interrupt;
                            typed |= !interrupt;
                        }
                        Some("image") => typed = true,
                        _ => {}
                    }
                }
            }
            _ => return,
        }
        // The notice or a typed message answers the refusals that wait; a line of results alone
        // does not (a refusal of several calls at once is followed by one notice).
        let ended = if notice {
            Some(ToolOutcome::Interrupted)
        } else if typed {
            Some(ToolOutcome::Declined)
        } else {
            None
        };
        if let Some(outcome) = ended {
            self.settle(outcome);
        }
        for r in results {
            self.result(r, ended);
        }
    }

    /// End every call that waits on a refusal.
    fn settle(&mut self, outcome: ToolOutcome) {
        for c in std::mem::take(&mut self.carry.held) {
            self.done.push(c.ended(outcome));
        }
    }

    /// Pair a result with its call. A result whose call was read before eye kept calls is left out.
    fn result(&mut self, b: &Value, ended: Option<ToolOutcome>) {
        let Some(at) = b
            .get("tool_use_id")
            .and_then(Value::as_str)
            .and_then(|id| self.carry.open.iter().position(|(i, _)| i == id))
        else {
            return;
        };
        let (_, mut call) = self.carry.open.remove(at);
        let text = result_text(b.get("content"));
        call.out_bytes = text.len() as i64;
        if b.get("is_error").and_then(Value::as_bool) != Some(true) {
            self.done.push(call.ended(ToolOutcome::Ok));
        } else if RE_UNKNOWN.is_match(cap_str(&text, WORDING_CAP)) {
            self.done.push(call.ended(ToolOutcome::Unknown));
        } else if is_refused(&text) {
            self.done.push(call.ended(ToolOutcome::Blocked));
        } else if is_declined(&text) {
            match ended {
                Some(outcome) => self.done.push(call.ended(outcome)),
                None => {
                    call.reported = false;
                    self.carry.held.push(call);
                }
            }
        } else {
            self.done.push(call.ended(ToolOutcome::Error));
        }
    }

    /// The calls whose result was read, and what to carry to the next read. A refusal of yours that
    /// nothing has followed yet stays in the carry, and is reported once as `declined` meanwhile
    /// (`ToolCall::provisional`): a session that ends there has no message to say more. The read
    /// that settles it reports it again, and the store counts the call once.
    pub(super) fn finish(mut self) -> (Vec<ToolCall>, Option<Value>) {
        for c in self.carry.held.iter_mut().filter(|c| !c.reported) {
            c.reported = true;
            let mut call = c.clone().ended(ToolOutcome::Declined);
            call.provisional = true;
            self.done.push(call);
        }
        let carry = (!self.carry.open.is_empty() || !self.carry.held.is_empty())
            .then(|| serde_json::to_value(&self.carry).ok())
            .flatten();
        (self.done, carry)
    }
}

/// The calls of the whole transcript at `path`, a session's own or a sub-agent's. Those with no
/// result in the file are left out: the read that goes on from the file's end pairs them. A refusal
/// of yours that the file ends on is `declined` and `provisional`, as in a read that goes on (`Tools::finish`).
/// A real transcript puts the interrupt notice right after the refusal, so this is a session that
/// ended on it (none of 1,452 on the build machine did).
pub(super) fn read_calls(path: &Path) -> Result<Vec<ToolCall>> {
    let sub = path.components().any(|c| c.as_os_str() == "subagents");
    let mut tools = Tools::resume(None, sub);
    for_each_line(path, 0, |line| feed(&mut tools, line))?;
    Ok(tools.finish().0)
}

/// Give a line to `tools` when it can matter.
pub(super) fn feed(tools: &mut Tools, line: &[u8]) {
    if !tools.wants(line) {
        return;
    }
    if let Ok(v) = serde_json::from_slice::<Value>(line) {
        if let Some(ty) = v.get("type").and_then(Value::as_str) {
            tools.line(&v, ty);
        }
    }
}

#[cfg(test)]
mod tests;
