//! A rollout line read as an [`Event`], in either dialect.

use crate::agents::codex::results;
use crate::agents::codex::script::{self, Call};
use crate::model::Tokens;
use crate::util::head_chars;
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::Path;
use std::sync::LazyLock;

/// The first line of an `apply_patch` text.
pub const PATCH_START: &str = "*** Begin Patch";

/// The words before an IDE-made prompt's own text.
const IDE_MARKER: &str = "## My request for Codex:";

/// What Codex injects as a user message: never something the user typed.
const INJECTED: &[&str] = &[
    "# AGENTS.md instructions for",
    "<environment_context>",
    "<user_shell_command>",
    "<turn_aborted>",
    "<subagent_notification>",
    "<skill>",
    "<model_switch>",
    "<current_time_reminder>",
    "<codex_internal_context",
];

/// A line this long whose type cannot be told from its start is not parsed.
const NO_TYPE_PARSE_MAX: usize = 64 << 20;

/// Lines of these types are read; the rest (`world_state`, `retained_context`, ...) is skipped
/// before it is parsed.
const TYPES: &[&str] = &[
    "session_meta",
    "turn_context",
    "event_msg",
    "response_item",
    "compacted",
    "token_usage_record",
];

static RE_EXIT: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"Process exited with code (-?\d+)").expect("static regex"));

/// The tokens of a thread as Codex counts them. The numbers in a rollout are cumulative for the
/// thread: the newest one is the total, never a sum of them.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Usage {
    /// Input tokens, those served from the cache included.
    pub input: i64,
    pub cached: i64,
    pub cache_write: i64,
    /// Output tokens, reasoning included.
    pub output: i64,
}

impl Usage {
    fn of(v: &Value) -> Usage {
        let n = |k: &str| v.get(k).and_then(Value::as_i64).unwrap_or(0).max(0);
        Usage {
            input: n("input_tokens"),
            cached: n("cached_input_tokens"),
            cache_write: n("cache_write_input_tokens"),
            output: n("output_tokens"),
        }
    }

    /// In eye's terms: input without what came from the cache, which is counted by itself.
    pub fn tokens(&self) -> Tokens {
        Tokens {
            input: (self.input - self.cached).max(0),
            output: self.output,
            cache_write: self.cache_write,
            cache_read: self.cached,
            subagents_total: 0,
        }
    }

    /// What was added since `before`; None when a count went down (the thread was rewound).
    pub(in crate::agents::codex) fn since(&self, before: &Usage) -> Option<Usage> {
        let up = self.input >= before.input
            && self.cached >= before.cached
            && self.cache_write >= before.cache_write
            && self.output >= before.output;
        up.then(|| Usage {
            input: self.input - before.input,
            cached: self.cached - before.cached,
            cache_write: self.cache_write - before.cache_write,
            output: self.output - before.output,
        })
    }
}

/// A tool call of the model that matters to eye.
#[derive(Debug, Clone, PartialEq)]
pub enum Tool {
    /// A shell command.
    Shell(String),
    /// An `apply_patch` edit: the patch text.
    Patch(String),
    /// Files a paginated rollout says were changed, by path.
    Files(Vec<String>),
    /// A code mode program (`exec`): the calls read from its source, none when it cannot be read.
    Script(Vec<Tool>),
    /// A tool that is shown by name only (an MCP tool, a web search).
    Named(String),
    /// Anything else (a plan update).
    Other,
}

/// One line of a rollout, reduced to what eye uses.
#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    /// The thread's own start: its folder and git branch.
    Meta {
        id: Option<String>,
        cwd: Option<String>,
        branch: Option<String>,
        /// `originator/source` of the thread.
        origin: Option<String>,
    },
    /// A turn begins in this folder.
    Turn {
        cwd: Option<String>,
    },
    /// What the user typed.
    Prompt(String),
    /// What the agent said.
    Reply(String),
    Call {
        id: String,
        tool: Tool,
    },
    Output {
        call_id: String,
        text: String,
    },
    /// A tool call and its result as one record (paginated rollouts).
    Done {
        tool: Tool,
        output: String,
        exit: Option<i64>,
    },
    /// The thread's token use so far.
    Total(Usage),
    /// The context was compacted.
    Compacted,
    Other,
}

fn non_empty(s: Option<&str>) -> Option<String> {
    s.map(str::trim).filter(|s| !s.is_empty()).map(String::from)
}

/// The text of a content list: `[{"type": "text" | "input_text" | "output_text", "text"}]`.
fn joined(content: Option<&Value>) -> String {
    match content {
        Some(Value::String(t)) => t.clone(),
        Some(Value::Array(a)) => a
            .iter()
            .filter_map(|b| b.get("text").and_then(Value::as_str))
            .collect::<Vec<_>>()
            .join("\n"),
        _ => String::new(),
    }
}

/// A user message as a prompt: what an IDE put before the user's own text is taken off, and what
/// Codex injected (`AGENTS.md`, the environment, a notification) is not a prompt at all.
pub fn prompt_text(raw: &str) -> Option<String> {
    let t = raw
        .split_once(IDE_MARKER)
        .map_or(raw, |(_, rest)| rest)
        .trim();
    (!t.is_empty() && !INJECTED.iter().any(|p| t.starts_with(p))).then(|| t.to_string())
}

/// The exit code a command's output reports: the `Process exited with code N` header of the
/// unified exec tool, or `metadata.exit_code` of an older shell tool's JSON.
pub fn exit_code(text: &str) -> Option<i64> {
    let head = text
        .split_once("Output:")
        .map_or_else(|| head_chars(text, 500), |(head, _)| head_chars(head, 500));
    if let Some(c) = RE_EXIT.captures(&head) {
        return c[1].parse().ok();
    }
    serde_json::from_str::<Value>(text.trim())
        .ok()?
        .pointer("/metadata/exit_code")?
        .as_i64()
}

/// The script of `["/bin/zsh", "-lc", "<script>"]`; None for any other argv.
pub fn argv_script<'a>(words: &[&'a str]) -> Option<&'a str> {
    const SHELLS: [&str; 6] = ["sh", "bash", "zsh", "dash", "ksh", "fish"];
    match words {
        [shell, "-lc" | "-c", script, ..]
            if Path::new(shell)
                .file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| SHELLS.contains(&n)) =>
        {
            Some(script)
        }
        _ => None,
    }
}

/// `["/bin/zsh", "-lc", "<script>"]` is the script; any other argv is its words.
pub(super) fn argv_command(argv: &[Value]) -> String {
    let words: Vec<&str> = argv.iter().filter_map(Value::as_str).collect();
    argv_script(&words).map_or_else(|| words.join(" "), String::from)
}

/// A shell command that applies a patch (`apply_patch <<'EOF' ...`) is a patch.
fn shell_or_patch(cmd: String) -> Tool {
    match cmd.find(PATCH_START) {
        Some(i) => Tool::Patch(cmd[i..].to_string()),
        None => Tool::Shell(cmd),
    }
}

fn tool_of(name: &str, namespace: Option<&str>, args: &Value) -> Tool {
    let text = |k: &str| args.get(k).and_then(Value::as_str).map(String::from);
    if namespace.is_some_and(|n| !n.is_empty()) {
        return Tool::Other;
    }
    match name {
        "exec_command" => text("cmd").map_or(Tool::Other, shell_or_patch),
        "shell_command" => text("command").map_or(Tool::Other, shell_or_patch),
        "shell" | "container.exec" => args
            .get("command")
            .and_then(Value::as_array)
            .map_or(Tool::Other, |a| shell_or_patch(argv_command(a))),
        "apply_patch" => text("input")
            .or_else(|| text("patch"))
            .or_else(|| text("command"))
            .map_or(Tool::Other, Tool::Patch),
        _ => Tool::Other,
    }
}

fn event_msg(p: &Value) -> Event {
    let kind = p.get("type").and_then(Value::as_str);
    let reply = |t: String| match non_empty(Some(&t)) {
        Some(t) => Event::Reply(t),
        None => Event::Other,
    };
    let prompt = |t: &str| prompt_text(t).map_or(Event::Other, Event::Prompt);
    match kind {
        Some("user_message") => prompt(p.get("message").and_then(Value::as_str).unwrap_or("")),
        Some("agent_message") => reply(joined(p.get("message"))),
        Some("item_completed") => {
            let item = p.get("item").unwrap_or(&Value::Null);
            let content = item.get("content");
            match item.get("type").and_then(Value::as_str) {
                Some("UserMessage") => prompt(&joined(content)),
                Some("AgentMessage") => reply(joined(content)),
                Some(kind) => tool_item(kind, item),
                None => Event::Other,
            }
        }
        Some("token_count") => p
            .pointer("/info/total_token_usage")
            .map_or(Event::Other, |u| Event::Total(Usage::of(u))),
        Some("context_compacted") => Event::Compacted,
        _ => Event::Other,
    }
}

/// A finished tool call of a paginated rollout.
fn tool_item(kind: &str, item: &Value) -> Event {
    let s = |k: &str| item.get(k).and_then(Value::as_str);
    let done = |tool, output: &str, exit| Event::Done {
        tool,
        output: output.to_string(),
        exit,
    };
    match kind {
        "CommandExecution" => {
            let cmd = match item.get("command") {
                Some(Value::Array(argv)) => argv_command(argv),
                Some(Value::String(cmd)) => cmd.clone(),
                _ => return Event::Other,
            };
            if cmd.trim().is_empty() {
                return Event::Other;
            }
            let exit = item.get("exit_code").and_then(Value::as_i64);
            done(Tool::Shell(cmd), s("aggregated_output").unwrap_or(""), exit)
        }
        "FileChange" => {
            let mut files = vec![];
            // a patch that failed or was declined changed nothing
            if !matches!(s("status"), Some("failed" | "declined")) {
                for (path, change) in item
                    .get("changes")
                    .and_then(Value::as_object)
                    .into_iter()
                    .flatten()
                {
                    files.push(path.clone());
                    files.extend(
                        change
                            .get("move_path")
                            .and_then(Value::as_str)
                            .map(String::from),
                    );
                }
            }
            done(Tool::Files(files), "", None)
        }
        "McpToolCall" => match (s("server"), s("tool")) {
            (Some(server), Some(tool)) => done(
                Tool::Named(format!("mcp {server}.{tool}")),
                &results::text(item, &["result"]),
                None,
            ),
            _ => Event::Other,
        },
        "WebSearch" => done(
            Tool::Named(format!("web search {}", s("query").unwrap_or(""))),
            "",
            None,
        ),
        "DynamicToolCall" => s("tool").map_or(Event::Other, |t| {
            let said = results::text(item, &["content_items", "contentItems"]);
            done(Tool::Named(t.into()), &said, None)
        }),
        _ => Event::Other,
    }
}

fn response_item(p: &Value) -> Event {
    let s = |k: &str| p.get(k).and_then(Value::as_str);
    let call_id = || s("call_id").unwrap_or("").to_string();
    match s("type") {
        Some("function_call") => {
            let args: Value = s("arguments")
                .and_then(|a| serde_json::from_str(a).ok())
                .unwrap_or(Value::Null);
            Event::Call {
                id: call_id(),
                tool: tool_of(s("name").unwrap_or(""), s("namespace"), &args),
            }
        }
        Some("custom_tool_call") => Event::Call {
            id: call_id(),
            tool: match (s("name"), s("input")) {
                (Some("apply_patch"), Some(patch)) => Tool::Patch(patch.to_string()),
                (Some("exec"), Some(js)) => Tool::Script(
                    script::calls(js)
                        .into_iter()
                        .map(|c| match c {
                            Call::Command(cmd) => shell_or_patch(cmd),
                            Call::Patch(patch) => Tool::Patch(patch),
                        })
                        .collect(),
                ),
                _ => Tool::Other,
            },
        },
        Some("local_shell_call") => Event::Call {
            id: call_id(),
            tool: p
                .pointer("/action/command")
                .and_then(Value::as_array)
                .map_or(Tool::Other, |a| shell_or_patch(argv_command(a))),
        },
        Some("web_search_call") => Event::Call {
            id: call_id(),
            tool: Tool::Other,
        },
        Some("function_call_output" | "custom_tool_call_output") => Event::Output {
            call_id: call_id(),
            text: joined(p.get("output")),
        },
        _ => Event::Other,
    }
}

/// Where a thread was started, from its `session_meta` payload: `originator/source`, either part
/// alone when the other is missing (`codex-tui/vscode`, `codex_exec/exec`, `x/custom:atlas`).
pub fn origin_of_meta(p: &Value) -> Option<String> {
    let originator = non_empty(p.get("originator").and_then(Value::as_str));
    let source = match p.get("source") {
        Some(Value::String(s)) => non_empty(Some(s)),
        Some(o @ Value::Object(_)) => {
            non_empty(o.get("custom").and_then(Value::as_str)).map(|c| format!("custom:{c}"))
        }
        _ => None,
    };
    match (originator, source) {
        (Some(o), Some(s)) => Some(format!("{o}/{s}")),
        (Some(o), None) => Some(o),
        (None, Some(s)) => Some(format!("/{s}")),
        (None, None) => None,
    }
}

/// Read one line of a rollout, whichever dialect it is in.
pub fn decode(v: &Value) -> Event {
    let null = Value::Null;
    let p = v.get("payload").unwrap_or(&null);
    match v.get("type").and_then(Value::as_str) {
        Some("session_meta") => Event::Meta {
            origin: origin_of_meta(p),
            id: non_empty(p.get("id").and_then(Value::as_str)).map(|i| i.to_ascii_lowercase()),
            cwd: non_empty(p.get("cwd").and_then(Value::as_str)),
            branch: non_empty(p.pointer("/git/branch").and_then(Value::as_str))
                .filter(|b| b != "HEAD"),
        },
        Some("turn_context") => Event::Turn {
            cwd: non_empty(p.get("cwd").and_then(Value::as_str)),
        },
        Some("compacted") => Event::Compacted,
        Some("event_msg") => event_msg(p),
        // the item of a paginated rollout's tool call is its record; this is the model's raw copy
        Some("response_item") if v.get("ordinal").is_none_or(Value::is_null) => response_item(p),
        Some("token_usage_record") => p
            .get("thread_token_usage")
            .map_or(Event::Other, |u| Event::Total(Usage::of(u))),
        _ => Event::Other,
    }
}

/// The type of a line, read from its start before the line is parsed: the envelope has the
/// timestamp (and an ordinal) before `"type"`.
pub fn line_type(line: &[u8]) -> Option<&str> {
    const KEY: &[u8] = b"\"type\":\"";
    let head = &line[..line.len().min(200)];
    let at = head.windows(KEY.len()).position(|w| w == KEY)? + KEY.len();
    // a `"type"` after the payload begins is the payload's own, not the line's
    if head[..at].windows(9).any(|w| w == b"\"payload\"") {
        return None;
    }
    let rest = &head[at..];
    let end = rest.iter().position(|&b| b == b'"')?;
    std::str::from_utf8(&rest[..end]).ok()
}

/// The decoded line, None for one that is not a line of a kind eye reads.
pub fn read_line(line: &[u8]) -> Option<(Value, Event)> {
    match line_type(line) {
        Some(t) if !TYPES.contains(&t) => return None,
        None if line.len() > NO_TYPE_PARSE_MAX => return None,
        _ => {}
    }
    let v: Value = serde_json::from_slice(line).ok()?;
    let e = decode(&v);
    Some((v, e))
}
