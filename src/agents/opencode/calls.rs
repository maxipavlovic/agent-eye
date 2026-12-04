//! The tool calls of an OpenCode session, for `tool_day`, from the same messages and parts `events`
//! and `turns` read, in either layout. A `tool` part holds its call and its result together, so
//! nothing is paired: a part that has finished (status `completed` or `error`) is a call, and one
//! that has not (`pending`, `running`, `streaming`) is left out; the session is read whole again
//! when it changes.
//!
//! How a part ends its call (`docs/agents.md`, "Tool calls by agent"):
//! - `completed`: `ok`, or `error` when the command's `metadata.exit` is not 0;
//! - `error` whose error begins "The user rejected permission": `declined`; "The user has specified
//!   a rule which prevents you": `blocked`; any other: `error`.
//!
//! Those two wordings are OpenCode 1.x's own, as the turn events read them, and no session on the
//! build machine holds either. OpenCode 2.3.2 keeps the error of a part as an object with a
//! `message`, and its permission errors have other messages (a `Permission.BlockedError` says
//! "Permission denied: <permission>" or its reason; a declined one says nothing of its own), which
//! no record shows: a refusal in the newer layout reads as an `error`.

use super::events::{n, s};
use crate::tools::programs::programs;
use crate::tools::{ToolCall, ToolOutcome};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::path::Path;

/// The outcomes OpenCode can report. `interrupted` is not one: a stopped message is an abort of the
/// message, not a result of its tool part. `unknown` is not either: a call to a tool that does not
/// exist becomes a call to OpenCode's `invalid` tool, which is also what bad arguments become.
pub(super) const OUTCOMES: [ToolOutcome; 4] = [
    ToolOutcome::Ok,
    ToolOutcome::Error,
    ToolOutcome::Blocked,
    ToolOutcome::Declined,
];

/// What OpenCode's message for a refusal by you begins with.
const REJECTED: &str = "The user rejected permission";
/// What its message for a refusal by a rule begins with.
const RULE: &str = "The user has specified a rule which prevents you";

/// One finished tool call, as the archive keeps it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Call {
    pub ts: i64,
    /// The tool's name as OpenCode writes it (`bash`, `read`, `<server>_<tool>`).
    pub tool: String,
    pub outcome: ToolOutcome,
    pub programs: Vec<String>,
    pub starts: Vec<String>,
    pub out_bytes: i64,
}

/// The text of an error: the string older layouts keep, or the `message` of the newer object.
fn error_text(state: &Value) -> &str {
    match state.get("error") {
        Some(Value::String(t)) => t,
        Some(e @ Value::Object(_)) => s(e, "message"),
        _ => "",
    }
}

/// The size of the result a part put back into the context: the output of the older layout, the
/// text blocks of the newer.
fn result_bytes(state: &Value) -> i64 {
    match (state.get("output"), state.get("content")) {
        (Some(Value::String(t)), _) => t.len() as i64,
        (_, Some(Value::Array(blocks))) => blocks.iter().map(|b| s(b, "text").len() as i64).sum(),
        _ => 0,
    }
}

/// How a finished part ended. None for a part that has not finished.
fn outcome(state: &Value) -> Option<ToolOutcome> {
    match s(state, "status") {
        "completed" => {
            let exit = state.get("metadata").and_then(|m| m.get("exit"));
            Some(if exit.and_then(Value::as_i64).is_some_and(|c| c != 0) {
                ToolOutcome::Error
            } else {
                ToolOutcome::Ok
            })
        }
        "error" => {
            let said = error_text(state).trim_start();
            Some(if said.starts_with(REJECTED) {
                ToolOutcome::Declined
            } else if said.starts_with(RULE) {
                ToolOutcome::Blocked
            } else {
                ToolOutcome::Error
            })
        }
        _ => None,
    }
}

/// The call a `tool` part holds, `name` its tool and `at` when it began (0: say it was with its
/// message, at `ts`).
fn call(name: &str, at: i64, ts: i64, p: &Value) -> Option<Call> {
    let state = p.get("state")?;
    let outcome = outcome(state)?;
    let ran = match (
        name,
        state
            .get("input")
            .and_then(|i| i.get("command"))
            .and_then(Value::as_str),
    ) {
        ("bash" | "shell", Some(line)) => programs(line),
        _ => Default::default(),
    };
    Some(Call {
        ts: if at > 0 { at } else { ts },
        tool: name.to_string(),
        outcome,
        programs: ran.all,
        starts: ran.starts,
        out_bytes: result_bytes(state),
    })
}

/// Calls of the older layout: `messages` are (id, time created in ms, `data`) in order, `parts` the
/// `data` of each message's parts in order.
pub fn from_v1(
    messages: &[(String, i64, Value)],
    parts: &HashMap<String, Vec<Value>>,
) -> Vec<Call> {
    let mut out = vec![];
    for (id, created, m) in messages {
        if s(m, "role") != "assistant" {
            continue;
        }
        let ts = m.get("time").map_or(*created, |t| n(t, "created")).max(0);
        let ts = if ts == 0 { *created } else { ts };
        for p in parts
            .get(id)
            .into_iter()
            .flatten()
            .filter(|p| s(p, "type") == "tool")
        {
            let at = p
                .pointer("/state/time/start")
                .and_then(Value::as_i64)
                .unwrap_or(0);
            out.extend(call(s(p, "tool"), at, ts, p));
        }
    }
    out
}

/// Calls of `session_v2`: `messages` are (id, type, time created, `data`) in `seq` order and `parts`
/// the `data` of each assistant message's `session_part` rows in `ordinal` order.
pub fn from_v2(
    messages: &[(String, String, i64, Value)],
    parts: &HashMap<String, Vec<Value>>,
) -> Vec<Call> {
    let mut out = vec![];
    for (id, kind, ts, m) in messages {
        if kind != "assistant" {
            continue;
        }
        let inline = m.get("content").and_then(Value::as_array);
        let content = match inline {
            Some(c) if !c.is_empty() => c.as_slice(),
            _ => parts.get(id).map_or(&[][..], Vec::as_slice),
        };
        for p in content.iter().filter(|p| s(p, "type") == "tool") {
            let at = p
                .pointer("/time/created")
                .and_then(Value::as_i64)
                .unwrap_or(0);
            out.extend(call(s(p, "name"), at, *ts, p));
        }
    }
    out
}

/// Calls of what `opencode session export` printed: messages with `info` and `parts` each (the
/// older layout), or the newer messages with their `content`. None when it is neither.
pub fn from_native(native: &Value) -> Option<Vec<Call>> {
    let mut v1 = vec![];
    let mut v2 = vec![];
    let mut parts = HashMap::new();
    for m in native.get("messages")?.as_array()? {
        if let Some(info) = m.get("info") {
            let id = s(info, "id");
            if id.is_empty() || s(info, "role").is_empty() {
                return None;
            }
            let created = info.get("time").map_or(0, |t| n(t, "created"));
            v1.push((id.to_string(), created, info.clone()));
            let ps = m.get("parts").and_then(Value::as_array).cloned();
            parts.insert(id.to_string(), ps.unwrap_or_default());
        } else {
            if s(m, "type").is_empty() {
                return None;
            }
            let created = m.get("time").map_or(0, |t| n(t, "created"));
            v2.push((
                s(m, "id").to_string(),
                s(m, "type").to_string(),
                created,
                m.clone(),
            ));
        }
    }
    match (v1.is_empty(), v2.is_empty()) {
        (false, true) => Some(from_v1(&v1, &parts)),
        (true, false) => Some(from_v2(&v2, &HashMap::new())),
        _ => None,
    }
}

/// The calls as the core counts them. A tool named `<server>_<tool>` for one of the MCP `servers`
/// that were set up is `mcp__<server>__<tool>`, the name every agent's MCP calls go by.
pub fn to_tool_calls(calls: &[Call], servers: &[String]) -> Vec<ToolCall> {
    calls
        .iter()
        .map(|c| ToolCall {
            ts: c.ts,
            tool: mcp_name(&c.tool, servers),
            outcome: c.outcome,
            programs: c.programs.clone(),
            starts: c.starts.clone(),
            out_bytes: c.out_bytes,
        })
        .collect()
}

/// The names of the MCP servers set up in the config of each folder, in the order met, each once.
pub fn configured_servers(dirs: &[&Path]) -> Vec<String> {
    let mut out: Vec<String> = vec![];
    for name in dirs.iter().flat_map(|d| super::carried::server_names(d)) {
        if !out.contains(&name) {
            out.push(name);
        }
    }
    out
}

/// OpenCode names an MCP tool after its server and the tool, both with anything but letters,
/// digits, `_` and `-` turned into `_`: nothing in a record says where the server's name ends, so
/// the servers that were set up say. The longest name that fits wins.
fn mcp_name(tool: &str, servers: &[String]) -> String {
    let sane = |t: &str| -> String {
        t.chars()
            .map(|c| {
                if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                    c
                } else {
                    '_'
                }
            })
            .collect()
    };
    servers
        .iter()
        .filter_map(|server| {
            let rest = tool.strip_prefix(&format!("{}_", sane(server)))?;
            Some((server, rest))
        })
        .max_by_key(|(server, _)| sane(server).len())
        .map_or_else(
            || tool.to_string(),
            |(server, rest)| format!("mcp__{server}__{rest}"),
        )
}

#[cfg(test)]
mod tests;
