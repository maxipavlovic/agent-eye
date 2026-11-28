//! Codex rollouts: one JSON object per line, `{"timestamp", "type", "payload"}`, in two dialects.
//! A legacy rollout writes what the user and the agent said as `event_msg` lines (`user_message`,
//! `agent_message`); a paginated one writes them as `event_msg` `item_completed` lines holding a
//! typed item. Both carry the model's own history as `response_item` lines, which holds injected
//! context (`AGENTS.md`, the environment) next to the real tool calls, so prompts are only taken
//! from the first kind of line.
//!
//! A paginated rollout (every line has an `ordinal`) records each tool call twice: as the model's
//! raw `response_item` and as an `item_completed` item (`CommandExecution`, `FileChange`, ...) that
//! holds the command, its output and exit code, or the files changed. Tools run through Codex's
//! code mode there, so the raw call is a JavaScript program. The items are what is read, and the
//! raw calls of such a file are skipped; a legacy rollout has only the raw calls. [`decode`] reads
//! a line in either dialect; [`Reader`] turns the lines of a file into a [`Delta`].

use super::background::Tracker;
use super::results;
use super::script::{self, Call};
use super::turns::Turns;
use super::usage::{limits_of, Steps};
use super::work::work_event;
use crate::agents::append_only::for_each_line;
use crate::agents::outputs::{
    commit_message, commit_sha, dir_ignored, is_git_commit, push_output, scan_jira,
    scan_jira_branch, scan_jira_urls, scan_pr, Seen,
};
use crate::agents::{Delta, ParseOpts, PROMPTS_CAP, REPLIES_CAP};
use crate::model::Tokens;
use crate::util::{head_chars, iso_to_ms, tail_chars, trim_front_bytes};
use anyhow::Result;
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};
use std::sync::LazyLock;

const MSG_CAP: usize = 12_000;
/// The first line of an `apply_patch` text.
pub const PATCH_START: &str = "*** Begin Patch";
/// Tool calls whose result is still to come that are remembered between two reads.
const PENDING_CAP: usize = 64;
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
    pub(super) fn since(&self, before: &Usage) -> Option<Usage> {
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

/// `["/bin/zsh", "-lc", "<script>"]` is the script; any other argv is its words.
fn argv_command(argv: &[Value]) -> String {
    const SHELLS: [&str; 6] = ["sh", "bash", "zsh", "dash", "ksh", "fish"];
    let words: Vec<&str> = argv.iter().filter_map(Value::as_str).collect();
    match words.as_slice() {
        [shell, "-lc" | "-c", script, ..]
            if Path::new(shell)
                .file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| SHELLS.contains(&n)) =>
        {
            (*script).to_string()
        }
        _ => words.join(" "),
    }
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

/// The files an `apply_patch` text adds, changes, deletes or moves to.
pub fn patch_files(patch: &str) -> Vec<&str> {
    const MARKS: [&str; 4] = [
        "*** Add File: ",
        "*** Update File: ",
        "*** Delete File: ",
        "*** Move to: ",
    ];
    patch
        .lines()
        .filter_map(|l| MARKS.iter().find_map(|m| l.strip_prefix(m)))
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .collect()
}

/// `a/b/../c` as `a/c`, without asking the file system.
fn normalized(p: PathBuf) -> PathBuf {
    let mut out = PathBuf::new();
    for c in p.components() {
        match c {
            Component::ParentDir => {
                out.pop();
            }
            Component::CurDir => {}
            c => out.push(c),
        }
    }
    out
}

/// The folders a patch writes in, each once, for a command run in `cwd`.
pub fn patch_dirs(patch: &str, cwd: Option<&str>) -> Vec<String> {
    file_dirs(&patch_files(patch), cwd)
}

/// The folders of `files` (relative ones are taken against `cwd`), each once.
fn file_dirs(files: &[&str], cwd: Option<&str>) -> Vec<String> {
    let mut dirs: Vec<String> = vec![];
    for &f in files {
        let path = match (Path::new(f).is_absolute(), cwd) {
            (true, _) => PathBuf::from(f),
            (false, Some(c)) => Path::new(c).join(f),
            (false, None) => continue,
        };
        let Some(dir) = normalized(path)
            .parent()
            .map(|d| d.to_string_lossy().into_owned())
        else {
            continue;
        };
        if !dir.is_empty() && !dirs.contains(&dir) {
            dirs.push(dir);
        }
    }
    dirs
}

/// What a read hands to the next one: the folder and the token total it ended with, and the
/// `git commit` calls whose result has not been read yet.
#[derive(Debug, Default, Serialize, Deserialize)]
struct Carry {
    cwd: Option<String>,
    total: Option<Usage>,
    /// The model the last turn named, for usage by day.
    #[serde(default)]
    model: Option<String>,
    commits: Vec<(String, Option<String>)>,
    /// The state of the background shells (see `background`).
    #[serde(default)]
    background: Option<Value>,
    /// The open turn and the reasoning total (see `turns`).
    #[serde(default)]
    turns: Option<Value>,
}

/// What reading a file found.
pub struct Parsed {
    pub delta: Delta,
    /// The read went on from an earlier one and met something it cannot add to that (the folder
    /// of the session changed, the token total went down): read the whole file again.
    pub restart: bool,
}

/// Turns the lines of one rollout into a [`Delta`].
pub struct Reader<'a> {
    d: Delta,
    seen: Seen,
    session_id: &'a str,
    ignore_dirs: &'a [String],
    resumed: bool,
    meta_seen: bool,
    cwd: Option<String>,
    before: Option<Usage>,
    total: Option<Usage>,
    steps: Steps,
    commits: HashMap<String, Option<String>>,
    order: Vec<String>,
    background: Tracker,
    turns: Turns,
    restart: bool,
}

impl<'a> Reader<'a> {
    /// A reader for the rollout of `session_id`. With `resumed` the earlier read's `carry` is
    /// what this one goes on from.
    pub fn new(session_id: &'a str, opts: &'a ParseOpts, resumed: bool) -> Reader<'a> {
        let carry: Carry = opts
            .carry
            .filter(|_| resumed)
            .and_then(|v| serde_json::from_value(v.clone()).ok())
            .unwrap_or_default();
        let background = Tracker::resume(carry.background.as_ref());
        Reader {
            d: Delta::default(),
            seen: Seen::new(),
            session_id,
            ignore_dirs: opts.ignore_dirs,
            resumed,
            meta_seen: false,
            cwd: carry.cwd,
            before: carry.total,
            total: None,
            steps: Steps::resume(carry.total, carry.model),
            order: carry.commits.iter().map(|(k, _)| k.clone()).collect(),
            commits: carry.commits.into_iter().collect(),
            background,
            turns: Turns::resume(carry.turns.as_ref()),
            restart: false,
        }
    }

    /// Take in one line of the file.
    pub fn line(&mut self, line: &[u8]) {
        self.d.lines += 1;
        let Some((v, event)) = read_line(line) else {
            return;
        };
        let ts = v
            .get("timestamp")
            .and_then(Value::as_str)
            .and_then(iso_to_ms);
        if let Some(t) = ts {
            self.d.first_ts = Some(self.d.first_ts.map_or(t, |x| x.min(t)));
            self.d.last_ts = Some(self.d.last_ts.map_or(t, |x| x.max(t)));
        }
        if let Some(e) = ts.and_then(|t| work_event(&event, t)) {
            self.d.events.push(e);
        }
        if let Some(t) = ts {
            self.turns.line(&v, &event, t);
        }
        let ts = ts.unwrap_or(0);
        self.background.line(&v);
        self.steps.context(&v);
        if let Some(l) = limits_of(&v, ts) {
            self.d.limits = Some(l);
        }
        match event {
            Event::Meta {
                id,
                cwd,
                branch,
                origin,
            } => self.meta(id, cwd, branch, origin),
            Event::Turn { cwd: Some(c) } => {
                if self.resumed && self.cwd.as_deref().is_some_and(|x| x != c) {
                    self.restart = true;
                }
                self.cwd = Some(c);
            }
            Event::Prompt(p) => self.prompt(&p, ts),
            Event::Reply(t) => self.reply(&t, ts),
            Event::Call { id, tool } => self.call(id, tool, ts),
            Event::Output { call_id, text } => self.output(&call_id, &text, ts),
            Event::Done { tool, output, exit } => self.done(tool, &output, exit, ts),
            Event::Total(u) => {
                self.total = Some(u);
                self.d.usage_msgs.extend(self.steps.step(u, ts));
            }
            Event::Turn { cwd: None } | Event::Compacted | Event::Other => {}
        }
    }

    /// The session's own meta line (a legacy fork can carry its parent's too).
    fn meta(
        &mut self,
        id: Option<String>,
        cwd: Option<String>,
        branch: Option<String>,
        origin: Option<String>,
    ) {
        if self.meta_seen || id.is_some_and(|i| i != self.session_id) {
            return;
        }
        self.meta_seen = true;
        self.d.origin_raw = origin;
        if self.cwd.is_none() {
            self.cwd = cwd;
        }
        if let Some(b) = branch {
            scan_jira_branch(&mut self.d, &b);
            self.d.branch = Some(b);
        }
    }

    fn prompt(&mut self, p: &str, ts: i64) {
        let d = &mut self.d;
        d.prompt_count += 1;
        for pre in scan_jira(d, &mut self.seen, p, ts) {
            d.jira_prompt_prefixes.insert(pre);
        }
        let p = head_chars(p, MSG_CAP);
        if d.first_prompt.is_none() {
            d.first_prompt = Some(head_chars(&p, 2_000));
        }
        d.last_user_text = Some(head_chars(&p, 1_500));
        d.prompts_text.push_str(&p);
        d.prompts_text.push('\n');
        if d.prompts_text.len() > PROMPTS_CAP * 2 {
            trim_front_bytes(&mut d.prompts_text, PROMPTS_CAP);
        }
    }

    fn reply(&mut self, t: &str, ts: i64) {
        let d = &mut self.d;
        d.reply_count += 1;
        scan_jira(d, &mut self.seen, t, ts);
        scan_pr(d, &mut self.seen, t, ts);
        d.last_assistant_text = Some(tail_chars(t, 1_500));
        d.replies_text.push_str(&head_chars(t, MSG_CAP));
        d.replies_text.push('\n');
        if d.replies_text.len() > REPLIES_CAP * 2 {
            trim_front_bytes(&mut d.replies_text, REPLIES_CAP);
        }
    }

    /// A tool call whose result is still to come.
    fn call(&mut self, id: String, tool: Tool, ts: i64) {
        match tool {
            Tool::Shell(cmd) => {
                self.scan_command(&cmd, ts);
                if is_git_commit(&cmd) {
                    self.commits.insert(id.clone(), commit_message(&cmd));
                    self.order.push(id);
                }
            }
            Tool::Patch(patch) => self.touched(patch_dirs(&patch, self.cwd.as_deref())),
            Tool::Script(calls) => {
                for tool in calls {
                    self.call(id.clone(), tool, ts);
                }
            }
            Tool::Files(_) | Tool::Named(_) | Tool::Other => {}
        }
    }

    fn output(&mut self, call_id: &str, text: &str, ts: i64) {
        if let Some(message) = self.commits.remove(call_id) {
            self.committed(message, text, exit_code(text), ts);
        }
        self.scan_result(text, ts);
    }

    /// A tool call that comes with its result.
    fn done(&mut self, tool: Tool, output: &str, exit: Option<i64>, ts: i64) {
        match tool {
            Tool::Shell(cmd) => {
                self.scan_command(&cmd, ts);
                if is_git_commit(&cmd) {
                    self.committed(commit_message(&cmd), output, exit, ts);
                }
                self.scan_result(output, ts);
            }
            Tool::Files(files) => {
                let files: Vec<&str> = files.iter().map(String::as_str).collect();
                self.touched(file_dirs(&files, self.cwd.as_deref()));
            }
            Tool::Named(_) => self.scan_result(output, ts),
            Tool::Patch(_) | Tool::Script(_) | Tool::Other => {}
        }
    }

    /// What a command line mentions: Jira keys and sites.
    fn scan_command(&mut self, cmd: &str, ts: i64) {
        scan_jira(&mut self.d, &mut self.seen, cmd, ts);
        scan_jira_urls(&mut self.d, cmd);
    }

    /// What a command printed: pull requests and Jira sites.
    fn scan_result(&mut self, text: &str, ts: i64) {
        scan_pr(&mut self.d, &mut self.seen, text, ts);
        scan_jira_urls(&mut self.d, text);
    }

    /// A `git commit` that ended with `exit` (None: not said) and printed `text`.
    fn committed(&mut self, message: Option<String>, text: &str, exit: Option<i64>, ts: i64) {
        // Without a summary line (`git commit -q`) a command that exited 0 still committed.
        let sha = commit_sha(text);
        let committed = match exit {
            Some(code) => code == 0,
            None => sha.is_some(),
        };
        if committed {
            let value = sha.unwrap_or_else(|| message.clone().unwrap_or("commit".into()));
            push_output(
                &mut self.d,
                &mut self.seen,
                "commit",
                value,
                None,
                message,
                ts,
            );
        }
    }

    /// Folders a tool call wrote in.
    fn touched(&mut self, dirs: Vec<String>) {
        for dir in dirs {
            if !dir_ignored(&dir, self.ignore_dirs) {
                *self.d.folders.entry(dir).or_insert(0) += 1;
            }
        }
    }

    /// The delta of what was read; the file was read from `from` up to `end`.
    pub fn finish(mut self, from: u64, end: u64) -> Parsed {
        let mut restart = self.restart;
        self.d.usage = match (self.total, self.before) {
            (Some(now), Some(before)) => now.since(&before).map_or_else(
                || {
                    restart = true;
                    Tokens::default()
                },
                |added| added.tokens(),
            ),
            (Some(now), None) => now.tokens(),
            (None, _) => Tokens::default(),
        };
        self.order.retain(|k| self.commits.contains_key(k));
        let skip = self.order.len().saturating_sub(PENDING_CAP);
        self.d.signals = Some(self.background.signals());
        let (turn_events, turns_carry) = self.turns.finish();
        self.d.turns = turn_events;
        let carry = Carry {
            turns: turns_carry,
            cwd: self.cwd.clone(),
            background: self.background.state(),
            total: self.total.or(self.before),
            model: self.steps.model.clone(),
            commits: self
                .order
                .iter()
                .skip(skip)
                .filter_map(|k| Some((k.clone(), self.commits.get(k)?.clone())))
                .collect(),
        };
        let d = &mut self.d;
        d.carry = serde_json::to_value(carry).ok();
        d.session_id = Some(self.session_id.to_string());
        d.cwd = self.cwd;
        trim_front_bytes(&mut d.prompts_text, PROMPTS_CAP);
        trim_front_bytes(&mut d.replies_text, REPLIES_CAP);
        d.marker = end.to_string();
        d.bytes_read = end - from;
        Parsed {
            delta: self.d,
            restart,
        }
    }
}

/// Read the rollout at `path` from byte offset `from`. `resumed` says the read goes on from an
/// earlier one.
pub fn parse_file(
    path: &Path,
    from: u64,
    session_id: &str,
    opts: &ParseOpts,
    resumed: bool,
) -> Result<Parsed> {
    let mut r = Reader::new(session_id, opts, resumed);
    let end = for_each_line(path, from, |l| r.line(l))?;
    Ok(r.finish(from, end))
}

/// The thread's token total at the end of the rollout at `path` (a sub-agent's: nothing else is
/// read from it).
pub fn last_total(path: &Path) -> Result<Usage> {
    let mut total = Usage::default();
    for_each_line(path, 0, |line| {
        if !line.windows(11).any(|w| w == b"token_usage") {
            return;
        }
        if let Some((_, Event::Total(u))) = read_line(line) {
            total = u;
        }
    })?;
    Ok(total)
}

#[cfg(test)]
mod tests;
