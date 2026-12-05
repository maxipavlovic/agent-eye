//! The tool calls of a Codex rollout, for `tool_day`, in the two dialects the rollout files come in
//! (`rollout.rs`). A legacy rollout has the model's raw calls (`function_call`, `custom_tool_call`,
//! `local_shell_call`) and, in a later line, their outputs, which can land in a later read: a call
//! is reported when its output is read, and a call still waiting is carried. A paginated rollout
//! records each call once as a finished item (`CommandExecution`, `FileChange`, `McpToolCall`, ...),
//! and its raw calls are skipped, as everywhere else: never both.
//!
//! How a call ends (`docs/agents.md`, "Tool calls by agent"):
//! - an item: its `status` says `declined` or `failed`, else a non-zero `exit_code` is an error;
//! - a raw call's output begins "exec command rejected by user" or "patch rejected by user":
//!   `declined`; "aborted by user": `interrupted`; "unsupported call" or "unsupported custom tool
//!   call": `unknown`; "Script failed" (code mode), or a non-zero exit code in its header: `error`;
//! - anything else: `ok`.
//!
//! Only the start of an output counts, so a command that printed those words is not a refusal. A
//! rule that refused a call and you who did read the same, `declined`: Codex does not say which, so
//! `blocked` is never reported. The wordings come from the strings of the shipped Codex binary; no
//! rollout on the build machine holds a refusal, an abort or an unsupported call.

use super::rollout::{argv_script, exit_code, read_line, Event, Tool};
use crate::agents::append_only::for_each_line;
use crate::agents::outputs::cap_str;
use crate::tools::programs::{programs, Programs};
use crate::tools::{ToolCall, ToolOutcome};
use crate::util::iso_to_ms;
use anyhow::Result;
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::Path;
use std::sync::LazyLock;

/// The outcomes Codex can report. `blocked` is not one: a rule that refuses a call and you who say
/// no leave the same record, which reads `declined`.
pub(super) const OUTCOMES: [ToolOutcome; 5] = [
    ToolOutcome::Ok,
    ToolOutcome::Error,
    ToolOutcome::Declined,
    ToolOutcome::Interrupted,
    ToolOutcome::Unknown,
];

/// Calls waiting for their output that a read carries to the next one. A call whose output never
/// comes (the session was killed) is the oldest, and is dropped past this.
const OPEN_CAP: usize = 64;
/// The most of an output looked at for its wording.
const WORDING_CAP: usize = 2_000;

/// What the output of a call you said no to begins with.
const REJECTED: [&str; 2] = ["exec command rejected by user", "patch rejected by user"];
/// What the output of a call that is not a tool begins with.
static RE_UNKNOWN: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^unsupported (custom tool )?call: ").expect("static regex"));
/// A call you stopped while it ran: the shell tools put their wall time first.
static RE_ABORTED: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^(Wall time: [0-9.]+ seconds\n)?aborted by user").expect("static regex")
});
/// A code mode program that failed; one that ran says "Script completed".
static RE_SCRIPT_FAILED: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^Script failed").expect("static regex"));

/// A call as it is carried between reads.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct Call {
    ts: i64,
    tool: String,
    programs: Vec<String>,
    #[serde(default)]
    starts: Vec<String>,
}

impl Call {
    fn ended(self, outcome: ToolOutcome, out_bytes: usize) -> ToolCall {
        ToolCall {
            ts: self.ts,
            tool: self.tool,
            outcome,
            programs: self.programs,
            starts: self.starts,
            out_bytes: out_bytes as i64,
            provisional: false,
        }
    }
}

/// What a read of a rollout leaves for the next one.
#[derive(Debug, Default, Serialize, Deserialize)]
struct Carry {
    /// Calls with no output yet, oldest first, by `call_id`.
    open: Vec<(String, Call)>,
}

/// Pairs the calls of the lines it is shown, in file order.
pub(super) struct Tools {
    carry: Carry,
    done: Vec<ToolCall>,
}

impl Tools {
    /// Start from what an earlier read carried (None: nothing waits).
    pub(super) fn resume(carry: Option<&Value>) -> Tools {
        Tools {
            carry: carry
                .and_then(|c| serde_json::from_value(c.clone()).ok())
                .unwrap_or_default(),
            done: vec![],
        }
    }

    /// Take one decoded line of the rollout, `ts` its time (Unix ms, 0 when it has none).
    pub(super) fn line(&mut self, v: &Value, event: &Event, ts: i64) {
        match event {
            Event::Call { id, tool } => self.call(v, id, tool, ts),
            Event::Output { call_id, text } => self.output(call_id, text),
            Event::Done { tool, output, exit } => self.done(v, tool, output, *exit, ts),
            _ => {}
        }
    }

    /// A raw call: it waits for its output, except a web search, which has none.
    fn call(&mut self, v: &Value, id: &str, tool: &Tool, ts: i64) {
        let Some(name) = call_name(v) else {
            return;
        };
        if ts == 0 {
            return;
        }
        let ran = programs_of(v, tool);
        let call = Call {
            ts,
            tool: name,
            programs: ran.all,
            starts: ran.starts,
        };
        if v.pointer("/payload/type").and_then(Value::as_str) == Some("web_search_call") {
            self.done.push(call.ended(ToolOutcome::Ok, 0));
            return;
        }
        self.carry.open.push((id.to_string(), call));
        if self.carry.open.len() > OPEN_CAP {
            self.carry.open.remove(0);
        }
    }

    /// Pair an output with its call. An output whose call was read before eye kept calls is left
    /// out.
    fn output(&mut self, call_id: &str, text: &str) {
        let Some(at) = self.carry.open.iter().position(|(i, _)| i == call_id) else {
            return;
        };
        let (_, call) = self.carry.open.remove(at);
        self.done.push(call.ended(output_outcome(text), text.len()));
    }

    /// A finished item of a paginated rollout.
    fn done(&mut self, v: &Value, tool: &Tool, output: &str, exit: Option<i64>, ts: i64) {
        let Some(item) = v.pointer("/payload/item") else {
            return;
        };
        // a command you typed yourself with `!` is no call of the model's
        if ts == 0 || item.get("source").and_then(Value::as_str) == Some("user_shell") {
            return;
        }
        let Some(name) = item_name(item) else {
            return;
        };
        let ran = programs_of(v, tool);
        let outcome = match item.get("status").and_then(Value::as_str) {
            Some("declined") => ToolOutcome::Declined,
            Some("failed") => ToolOutcome::Error,
            _ if exit.is_some_and(|c| c != 0) => ToolOutcome::Error,
            _ => ToolOutcome::Ok,
        };
        let call = Call {
            ts,
            tool: name,
            programs: ran.all,
            starts: ran.starts,
        };
        self.done.push(call.ended(outcome, output.len()));
    }

    /// The calls whose output was read, and what to carry to the next read.
    pub(super) fn finish(self) -> (Vec<ToolCall>, Option<Value>) {
        let carry = (!self.carry.open.is_empty())
            .then(|| serde_json::to_value(&self.carry).ok())
            .flatten();
        (self.done, carry)
    }
}

/// How the output of a raw call says it ended.
fn output_outcome(text: &str) -> ToolOutcome {
    let head = cap_str(text.trim_start(), WORDING_CAP);
    if RE_UNKNOWN.is_match(head) {
        ToolOutcome::Unknown
    } else if REJECTED.iter().any(|r| head.starts_with(r)) {
        ToolOutcome::Declined
    } else if RE_ABORTED.is_match(head) {
        ToolOutcome::Interrupted
    } else if RE_SCRIPT_FAILED.is_match(head) || exit_code(text).is_some_and(|c| c != 0) {
        ToolOutcome::Error
    } else {
        ToolOutcome::Ok
    }
}

/// The names a legacy rollout's raw calls give to what a paginated rollout names by its items: the
/// code mode program, the older shell tools and the local shell all ran commands, which is
/// `CommandExecution`, `exec_command`. One tool has one name, whichever dialect a file is in.
const COMMAND_CALLS: [&str; 4] = ["exec", "shell", "container.exec", "local_shell"];

/// The name a raw call has: its own, behind its namespace when it has one (an MCP tool is
/// `mcp__<server>__<tool>`, as for Claude Code), and an item's name for a call of the kinds an item
/// stands for ([`COMMAND_CALLS`]).
fn call_name(v: &Value) -> Option<String> {
    let p = v.get("payload")?;
    let s = |k: &str| p.get(k).and_then(Value::as_str);
    let command = || "exec_command".to_string();
    match s("type")? {
        "function_call" | "custom_tool_call" => {
            let name = s("name")?;
            let namespace = s("namespace").filter(|n| !n.is_empty());
            Some(match namespace {
                Some(ns) => format!("{}__{name}", ns.trim_end_matches('_')),
                None if COMMAND_CALLS.contains(&name) => command(),
                None => name.to_string(),
            })
        }
        "local_shell_call" => Some(command()),
        "web_search_call" => Some("web_search".into()),
        _ => None,
    }
}

/// The name of the tool a finished item stands for, Codex's own for the tools that have one.
fn item_name(item: &Value) -> Option<String> {
    let s = |k: &str| item.get(k).and_then(Value::as_str);
    Some(match s("type")? {
        "CommandExecution" => "exec_command".into(),
        "FileChange" => "apply_patch".into(),
        "WebSearch" => "web_search".into(),
        "McpToolCall" => format!("mcp__{}__{}", s("server")?, s("tool")?),
        "DynamicToolCall" => s("tool")?.to_string(),
        _ => return None,
    })
}

/// The programs a call ran: those of a shell line, or of every command a code mode program holds.
/// A command that is an argv array is its script when it is `bash -lc`, else its first word: the
/// other words are arguments, which may hold anything.
fn programs_of(v: &Value, tool: &Tool) -> Programs {
    match tool {
        Tool::Shell(cmd) => match argv(v) {
            Some(argv) => argv_programs(&argv),
            None => programs(cmd),
        },
        Tool::Script(calls) => {
            let mut out = Programs::default();
            for p in calls.iter().filter_map(|t| match t {
                Tool::Shell(cmd) => Some(programs(cmd)),
                _ => None,
            }) {
                for name in p.all {
                    if !out.all.contains(&name) {
                        out.all.push(name);
                    }
                }
                for name in p.starts {
                    if !out.starts.contains(&name) {
                        out.starts.push(name);
                    }
                }
            }
            out
        }
        _ => Programs::default(),
    }
}

fn argv_programs(argv: &[String]) -> Programs {
    let words: Vec<&str> = argv.iter().map(String::as_str).collect();
    match (argv_script(&words), words.first()) {
        (Some(script), _) => programs(script),
        (None, Some(first)) => programs(first),
        (None, None) => Programs::default(),
    }
}

/// The command array of a call or an item, when its command is one.
fn argv(v: &Value) -> Option<Vec<String>> {
    let p = v.get("payload")?;
    let list = |a: &Value| -> Option<Vec<String>> {
        Some(
            a.as_array()?
                .iter()
                .filter_map(Value::as_str)
                .map(String::from)
                .collect(),
        )
    };
    if let Some(a) = p
        .pointer("/item/command")
        .or_else(|| p.pointer("/action/command"))
    {
        return list(a);
    }
    let args: Value = serde_json::from_str(p.get("arguments")?.as_str()?).ok()?;
    list(args.get("command")?)
}

/// The calls of the whole rollout at `path`. Those with no output in the file are left out: the
/// read that goes on from the file's end pairs them.
pub(super) fn read_calls(path: &Path) -> Result<Vec<ToolCall>> {
    let mut tools = Tools::resume(None);
    for_each_line(path, 0, |line| {
        // a call, its output and an item all have one of these in them
        let has = |needle: &[u8]| line.windows(needle.len()).any(|w| w == needle);
        if !has(b"_call") && !has(b"item_completed") {
            return;
        }
        let Some((v, event)) = read_line(line) else {
            return;
        };
        let ts = v
            .get("timestamp")
            .and_then(Value::as_str)
            .and_then(iso_to_ms)
            .unwrap_or(0);
        tools.line(&v, &event, ts);
    })?;
    Ok(tools.finish().0)
}

#[cfg(test)]
mod tests;
