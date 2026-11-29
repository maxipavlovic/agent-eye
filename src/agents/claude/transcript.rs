//! Claude Code transcripts (`projects/<dir>/<session>.jsonl`): a streaming parser that turns
//! `(reader, from_offset)` into a [`Delta`] of what is new.

use super::super::append_only::for_each_line;
use super::super::outputs::{
    cap_str, commit_message, commit_sha, dir_ignored, is_git_commit, push_output, scan_jira,
    scan_jira_branch, scan_jira_urls, scan_pr, Seen, RESULT_SCAN_CAP,
};
use super::super::{Delta, ParseOpts, PROMPTS_CAP, REPLIES_CAP};
use super::asked::Asking;
use super::signals::Tracker;
use super::tools::Tools;
use super::turns::Turns;
use super::work::work_event;
use crate::model::Tokens;
use crate::turns::TurnKind;
use crate::usage::UsageMsg;
use crate::util::{head_chars, iso_to_ms, tail_chars, trim_front_bytes};
use anyhow::{Context, Result};
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Seek, SeekFrom};
use std::path::Path;
use std::sync::LazyLock;

const MSG_CAP: usize = 12_000;
const CHILD_SCAN_CAP: usize = 4_096;
const NO_TYPE_PARSE_MAX: usize = 64 << 20;

static RE_TAGS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?s)<system-reminder>.*?</system-reminder>|<local-command-caveat>.*?</local-command-caveat>|<local-command-stdout>.*?</local-command-stdout>|<local-command-stderr>.*?</local-command-stderr>")
        .expect("static regex")
});
static RE_CMD_NAME: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?s)<command-name>(.*?)</command-name>").expect("static regex"));
static RE_CMD_ARGS: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?s)<command-args>(.*?)</command-args>").expect("static regex"));
static RE_ARTIFACT: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"https://claude\.ai/(?:code/)?artifact/[A-Za-z0-9-]{8,}").expect("static regex")
});
/// The doc a Claude Docs reply is about; links inside the doc come earlier in the reply.
static RE_DOC_URL: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#""artifactUrl":"(https://claude\.ai/(?:code/)?artifact/[A-Za-z0-9-]{8,})""#)
        .expect("static regex")
});
static RE_TOKEN: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\b[0-9a-f]{8}(?:-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12})?\b")
        .expect("static regex")
});

const PENDING_CAP: usize = 64;

/// A tool_use of interest whose tool_result has not been read yet.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum Pending {
    Artifact {
        title: Option<String>,
        input_url: Option<String>,
    },
    Commit {
        message: Option<String>,
    },
    /// A Claude Docs batch: its reply names the doc it wrote.
    Doc {
        title: Option<String>,
    },
}

/// The `entrypoint` of the first lines of the transcript at `path` that have one.
pub fn head_origin(path: &Path) -> Option<String> {
    let f = std::fs::File::open(path).ok()?;
    for line in BufReader::new(f.take(256 * 1024)).split(b'\n').take(60) {
        let line = line.ok()?;
        if !String::from_utf8_lossy(&line).contains("\"entrypoint\"") {
            continue;
        }
        if let Some(e) = serde_json::from_slice::<Value>(&line).ok().and_then(|v| {
            s(&v, "entrypoint")
                .filter(|e| !e.is_empty())
                .map(String::from)
        }) {
            return Some(e);
        }
    }
    None
}

/// Parse the transcript at `path` from byte offset `from`; the marker of the result is the offset
/// after the last complete line.
pub fn parse_file(path: &Path, from: u64, opts: &ParseOpts) -> Result<Delta> {
    let mut f = std::fs::File::open(path).with_context(|| format!("opening {}", path.display()))?;
    f.seek(SeekFrom::Start(from))?;
    parse_reader(BufReader::with_capacity(1 << 20, f), from, opts)
}

/// Parse transcript lines from `r`, which starts at byte offset `from` of its file.
pub fn parse_reader<R: BufRead>(mut r: R, from: u64, opts: &ParseOpts) -> Result<Delta> {
    let mut d = Delta {
        last_msg_id: opts.last_msg_id.map(String::from),
        ..Default::default()
    };
    let mut offset = from;
    let (pending_in, signals_in) = split_carry(opts.carry);
    let mut tracker = Tracker::resume(signals_in);
    let mut turns = Turns::resume(opts.carry);
    let mut tools = Tools::resume(opts.carry.and_then(|c| c.get("tools")), false);
    let mut asking = Asking::resume(opts.carry);
    let mut pending: HashMap<String, Pending> = pending_in.iter().cloned().collect();
    let mut order: Vec<String> = pending_in.iter().map(|(k, _)| k.clone()).collect();
    let mut seen = Seen::new();
    let mut buf: Vec<u8> = Vec::new();
    loop {
        buf.clear();
        let n = r.read_until(b'\n', &mut buf)?;
        if n == 0 {
            break;
        }
        if buf.last() != Some(&b'\n') {
            // half-written last line: leave it for the next scan
            break;
        }
        offset += n as u64;
        d.lines += 1;
        let line = &buf[..n - 1];
        let ty = match line_type(line) {
            Some(t) => t,
            None if line.len() <= NO_TYPE_PARSE_MAX => "",
            None => continue,
        };
        // Whitelist: everything else (attachments, api-request*, file-history*, ...) is skipped
        // before JSON parsing. They embed MEMORY.md and tool lists and would give false links. The
        // one attachment that matters is a prompt typed while the agent worked: only the turn
        // events read it.
        if ty == "attachment" {
            if is_queued_prompt(line) {
                if let Ok(v) = serde_json::from_slice::<Value>(line) {
                    turns.line(&v, ty);
                }
            }
            continue;
        }
        if !matches!(
            ty,
            "user"
                | "assistant"
                | "system"
                | "ai-title"
                | "custom-title"
                | "agent-name"
                | "queue-operation"
                | ""
        ) {
            continue;
        }
        let Ok(v) = serde_json::from_slice::<Value>(line) else {
            continue;
        };
        let ty = if ty.is_empty() {
            v.get("type").and_then(Value::as_str).unwrap_or("")
        } else {
            ty
        };
        tracker.line(&v, ty);
        turns.line(&v, ty);
        tools.line(&v, ty);
        asking.line(&v, ty);
        process(&v, ty, &mut d, &mut pending, &mut seen, opts);
        if pending.len() > order.len() || order.len() > PENDING_CAP * 4 {
            order.retain(|k| pending.contains_key(k));
            for k in pending.keys() {
                if !order.contains(k) {
                    order.push(k.clone());
                }
            }
        }
    }
    order.retain(|k| pending.contains_key(k));
    let skip = order.len().saturating_sub(PENDING_CAP);
    let mut pending_out: Vec<(String, Pending)> = vec![];
    for k in order.into_iter().skip(skip) {
        if let Some(p) = pending.remove(&k) {
            pending_out.push((k, p));
        }
    }
    d.signals = Some(tracker.signals());
    let signals_out = tracker.state();
    let (turn_events, turn_out) = turns.finish();
    let (asked, asked_out) = asking.finish();
    d.asked = asked;
    // a prompt is what the turn reader says it is (typed, queued, a comment on a refusal)
    d.prompt_count = turn_events
        .iter()
        .filter(|e| e.kind == TurnKind::Prompt)
        .count() as u32;
    d.turns = turn_events;
    let (tool_calls, tools_out) = tools.finish();
    d.tool_calls = tool_calls;
    if !pending_out.is_empty()
        || signals_out.is_some()
        || turn_out.is_some()
        || tools_out.is_some()
        || asked_out.is_some()
    {
        d.carry = Some(serde_json::json!({
            "pending": pending_out, "signals": signals_out, "turn": turn_out,
            "tools": tools_out, "asked": asked_out
        }));
    }
    trim_front_bytes(&mut d.prompts_text, PROMPTS_CAP);
    trim_front_bytes(&mut d.replies_text, REPLIES_CAP);
    d.marker = offset.to_string();
    d.bytes_read = offset - from;
    Ok(d)
}

/// What an earlier read carried: the tool calls whose result is still to come, and the state of the
/// background tasks and loops. Before the second existed the carry was the list alone.
fn split_carry(carry: Option<&Value>) -> (Vec<(String, Pending)>, Option<&Value>) {
    let pending = |v: &Value| serde_json::from_value(v.clone()).unwrap_or_default();
    match carry {
        Some(v) if v.is_array() => (pending(v), None),
        Some(v) => (
            v.get("pending").map(pending).unwrap_or_default(),
            v.get("signals"),
        ),
        None => (vec![], None),
    }
}

/// The type of lines that start with `{"type":"..."` (attachments, titles, api-request, ...).
/// user/assistant/system lines start with other keys (the type sits after the message), so
/// they return `None` and are parsed.
pub(super) fn line_type(line: &[u8]) -> Option<&str> {
    let rest = line.strip_prefix(b"{\"type\":\"")?;
    let end = rest.iter().take(64).position(|&b| b == b'"')?;
    std::str::from_utf8(&rest[..end]).ok()
}

fn s<'a>(v: &'a Value, k: &str) -> Option<&'a str> {
    v.get(k).and_then(Value::as_str)
}

fn process(
    v: &Value,
    ty: &str,
    d: &mut Delta,
    pending: &mut HashMap<String, Pending>,
    seen: &mut Seen,
    opts: &ParseOpts,
) {
    match ty {
        "queue-operation" => return,
        "ai-title" => {
            d.ai_title = s(v, "aiTitle")
                .map(|t| t.trim().to_string())
                .filter(|t| !t.is_empty());
            return;
        }
        "custom-title" => {
            d.custom_title = s(v, "customTitle")
                .map(|t| {
                    t.trim_matches(|c: char| c == '"' || c == '\'' || c.is_whitespace())
                        .to_string()
                })
                .filter(|t| !t.is_empty());
            return;
        }
        "agent-name" => {
            d.agent_title = s(v, "agentName")
                .map(|t| t.trim().to_string())
                .filter(|t| !t.is_empty());
            return;
        }
        _ => {}
    }
    if v.get("isSidechain").and_then(Value::as_bool) == Some(true) {
        return;
    }
    let ts = s(v, "timestamp").and_then(iso_to_ms);
    if let Some(t) = ts {
        d.first_ts = Some(d.first_ts.map_or(t, |x| x.min(t)));
        d.last_ts = Some(d.last_ts.map_or(t, |x| x.max(t)));
    }
    if let Some(e) = ts.and_then(|t| work_event(v, ty, t)) {
        d.events.push(e);
    }
    let ts = ts.unwrap_or(0);
    if d.session_id.is_none() {
        d.session_id = s(v, "sessionId").map(String::from);
    }
    if d.cwd.is_none() {
        d.cwd = s(v, "cwd").filter(|c| !c.is_empty()).map(String::from);
    }
    if d.origin_raw.is_none() {
        d.origin_raw = s(v, "entrypoint")
            .filter(|e| !e.is_empty())
            .map(String::from);
    }
    if let Some(b) = s(v, "gitBranch") {
        if !b.is_empty() && b != "HEAD" {
            d.branch = Some(b.to_string());
            scan_jira_branch(d, b);
        }
    }
    match ty {
        "system" => {
            if s(v, "sessionKind") == Some("bg") {
                d.bg = true;
            }
            if s(v, "subtype") == Some("away_summary") {
                if let Some(c) = s(v, "content").filter(|c| !c.trim().is_empty()) {
                    if d.recap.as_ref().is_none_or(|(t, _)| ts >= *t) {
                        d.recap = Some((ts, c.trim().to_string()));
                    }
                }
            }
        }
        "user" => process_user(v, d, pending, seen, opts, ts),
        "assistant" => process_assistant(v, d, pending, seen, opts, ts),
        _ => {}
    }
}

/// The text of a user line as a prompt: injected tags removed, commands as `/name args`; None when
/// the line is not a prompt (task notifications, empty text).
pub fn clean_prompt(raw: &str) -> Option<String> {
    // Claude Code delivers background-task results as user lines; they are not prompts.
    if raw.trim_start().starts_with("<task-notification>") {
        return None;
    }
    if let Some(c) = RE_CMD_NAME.captures(raw) {
        let name = c.get(1).map_or("", |m| m.as_str()).trim();
        let args = RE_CMD_ARGS
            .captures(raw)
            .and_then(|a| a.get(1).map(|m| m.as_str().trim().to_string()))
            .unwrap_or_default();
        if name.is_empty() {
            return None;
        }
        return Some(format!("{name} {args}").trim().to_string());
    }
    let t = RE_TAGS.replace_all(raw, "");
    let t = t.trim();
    if t.is_empty() || t.starts_with("[Request interrupted") {
        return None;
    }
    Some(t.to_string())
}

/// Is this an `attachment` line that records a prompt typed while the agent worked? Attachments are
/// skipped before parsing, as they embed memory files and tool lists, so only these are let in.
pub(super) fn is_queued_prompt(line: &[u8]) -> bool {
    line.windows(16).any(|w| w == b"\"queued_command\"")
}

pub(super) fn result_text(content: Option<&Value>) -> String {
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

fn process_user(
    v: &Value,
    d: &mut Delta,
    pending: &mut HashMap<String, Pending>,
    seen: &mut Seen,
    opts: &ParseOpts,
    ts: i64,
) {
    let Some(content) = v.get("message").and_then(|m| m.get("content")) else {
        return;
    };
    let is_meta = v.get("isMeta").and_then(Value::as_bool) == Some(true)
        || v.get("isCompactSummary").and_then(Value::as_bool) == Some(true);
    let mut texts: Vec<&str> = Vec::new();
    match content {
        Value::String(t) => texts.push(t),
        Value::Array(blocks) => {
            for b in blocks {
                match s(b, "type") {
                    Some("tool_result") => handle_result(b, d, pending, seen, opts, ts),
                    Some("text") => {
                        if let Some(t) = s(b, "text") {
                            texts.push(t);
                        }
                    }
                    _ => {}
                }
            }
        }
        _ => {}
    }
    if is_meta || texts.is_empty() {
        return;
    }
    let Some(p) = clean_prompt(&texts.join("\n")) else {
        return;
    };
    for pre in scan_jira(d, seen, &p, ts) {
        d.jira_prompt_prefixes.insert(pre);
    }
    let p = head_chars(&p, MSG_CAP);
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

fn handle_result(
    b: &Value,
    d: &mut Delta,
    pending: &mut HashMap<String, Pending>,
    seen: &mut Seen,
    opts: &ParseOpts,
    ts: i64,
) {
    let text = result_text(b.get("content"));
    let is_err = b.get("is_error").and_then(Value::as_bool) == Some(true);
    if let Some(p) = s(b, "tool_use_id").and_then(|id| pending.remove(id)) {
        if !is_err {
            match p {
                Pending::Artifact { title, input_url } => {
                    let url = RE_ARTIFACT
                        .find(cap_str(&text, RESULT_SCAN_CAP))
                        .map(|m| m.as_str().to_string())
                        .or(input_url);
                    if let Some(u) = url {
                        push_output(d, seen, "artifact", u.clone(), Some(u), title, ts);
                    }
                }
                Pending::Doc { title } => {
                    let text = cap_str(&text, RESULT_SCAN_CAP);
                    let url = RE_DOC_URL
                        .captures(text)
                        .map(|c| c[1].to_string())
                        .or_else(|| RE_ARTIFACT.find(text).map(|m| m.as_str().to_string()));
                    if let Some(u) = url {
                        push_output(d, seen, "artifact", u.clone(), Some(u), title, ts);
                    }
                }
                Pending::Commit { message } => {
                    // RTK rewrites the output to "ok 1 file changed", so the sha is optional.
                    let sha = commit_sha(&text);
                    let value = sha.unwrap_or_else(|| message.clone().unwrap_or("commit".into()));
                    push_output(d, seen, "commit", value, None, message, ts);
                }
            }
        }
    }
    scan_pr(d, seen, &text, ts);
    scan_jira_urls(d, &text);
    if !opts.job_tokens.is_empty() {
        for m in RE_TOKEN.find_iter(cap_str(&text, CHILD_SCAN_CAP)) {
            if opts.job_tokens.contains(m.as_str()) {
                d.child_hits.insert(m.as_str().to_string());
            }
        }
    }
}

/// Add the usage of an assistant line. Claude Code writes one line per content block of a
/// message and repeats the same usage on each, so a message id counts once.
/// Returns the message as usage by day, at `ts`; None for a line that counts nothing.
pub fn add_usage(
    v: &Value,
    ts: i64,
    total: &mut Tokens,
    last_id: &mut Option<String>,
) -> Option<UsageMsg> {
    let m = v.get("message")?;
    let u = m.get("usage")?;
    if let Some(id) = s(m, "id") {
        if last_id.as_deref() == Some(id) {
            return None;
        }
        *last_id = Some(id.to_string());
    }
    let n = |k: &str| u.get(k).and_then(Value::as_i64).unwrap_or(0).max(0);
    let msg = UsageMsg {
        ts,
        model: s(m, "model").unwrap_or("").to_string(),
        input: n("input_tokens"),
        output: n("output_tokens"),
        cache_write: n("cache_creation_input_tokens"),
        cache_read: n("cache_read_input_tokens"),
    };
    total.input += msg.input;
    total.output += msg.output;
    total.cache_write += msg.cache_write;
    total.cache_read += msg.cache_read;
    Some(msg)
}

/// Token use and tool calls of a transcript from `from` on (sub-agent transcripts: nothing else is
/// read). The calls go to `tools`, which holds those still waiting for a result.
/// Returns the counts, the last message id counted and the offset after the last complete line.
pub fn parse_usage_file(
    path: &Path,
    from: u64,
    last_id: Option<String>,
    tools: &mut Tools,
) -> Result<(Tokens, Option<String>, u64, Vec<UsageMsg>)> {
    let (mut total, mut last) = (Tokens::default(), last_id);
    let mut msgs = vec![];
    let mut seen_ts = 0;
    let offset = for_each_line(path, from, |line| {
        let usage = line.windows(7).any(|w| w == b"\"usage\"");
        let calls = tools.wants(line);
        if !usage && !calls {
            return;
        }
        let Ok(v) = serde_json::from_slice::<Value>(line) else {
            return;
        };
        let ty = v.get("type").and_then(Value::as_str).unwrap_or("");
        if calls {
            tools.line(&v, ty);
        }
        if usage && ty == "assistant" {
            let ts = s(&v, "timestamp").and_then(iso_to_ms).unwrap_or(seen_ts);
            seen_ts = ts;
            msgs.extend(add_usage(&v, ts, &mut total, &mut last));
        }
    })?;
    Ok((total, last, offset, msgs))
}

/// The token use of every message of a transcript, for usage by day. A sub-agent's transcript
/// (a file under `subagents/`) marks its own lines as side chains, which count there; in a
/// session's own transcript a side chain is not the session's own work and is left out.
pub fn usage_msgs(path: &Path) -> Result<Vec<UsageMsg>> {
    let sub = path.components().any(|c| c.as_os_str() == "subagents");
    let (mut total, mut last) = (Tokens::default(), None);
    let mut msgs = vec![];
    let mut seen_ts = 0;
    for_each_line(path, 0, |line| {
        if !line.windows(7).any(|w| w == b"\"usage\"") {
            return;
        }
        let Ok(v) = serde_json::from_slice::<Value>(line) else {
            return;
        };
        if v.get("type").and_then(Value::as_str) != Some("assistant")
            || (!sub && v.get("isSidechain").and_then(Value::as_bool) == Some(true))
        {
            return;
        }
        let ts = s(&v, "timestamp").and_then(iso_to_ms).unwrap_or(seen_ts);
        seen_ts = ts;
        msgs.extend(add_usage(&v, ts, &mut total, &mut last));
    })?;
    Ok(msgs)
}

fn process_assistant(
    v: &Value,
    d: &mut Delta,
    pending: &mut HashMap<String, Pending>,
    seen: &mut Seen,
    opts: &ParseOpts,
    ts: i64,
) {
    let at = if ts > 0 { ts } else { d.last_ts.unwrap_or(0) };
    d.usage_msgs
        .extend(add_usage(v, at, &mut d.usage, &mut d.last_msg_id));
    let Some(Value::Array(blocks)) = v.get("message").and_then(|m| m.get("content")) else {
        return;
    };
    let mut texts: Vec<&str> = Vec::new();
    for b in blocks {
        match s(b, "type") {
            Some("text") => {
                if let Some(t) = s(b, "text").filter(|t| !t.trim().is_empty()) {
                    texts.push(t);
                }
            }
            Some("tool_use") => handle_tool_use(b, d, pending, seen, opts, ts),
            _ => {}
        }
    }
    if texts.is_empty() {
        return;
    }
    let t = texts.join("\n");
    d.reply_count += 1;
    scan_jira(d, seen, &t, ts);
    scan_pr(d, seen, &t, ts);
    d.last_assistant_text = Some(tail_chars(&t, 1_500));
    let t = head_chars(&t, MSG_CAP);
    d.replies_text.push_str(&t);
    d.replies_text.push('\n');
    if d.replies_text.len() > REPLIES_CAP * 2 {
        trim_front_bytes(&mut d.replies_text, REPLIES_CAP);
    }
}

/// File stems that say nothing about the content; the folder name is used instead.
const GENERIC_STEMS: &[&str] = &[
    "index",
    "main",
    "page",
    "app",
    "artifact",
    "report",
    "draft",
    "doc",
    "document",
    "output",
    "result",
    "readme",
    "new",
    "untitled",
    "test",
    "tmp",
    "temp",
    "dashboard",
    "slides",
    "deck",
];

/// A title from an artifact file path: the file stem, or the parent folder when the stem is
/// generic ("…/proposal/index.html" gives "proposal").
fn path_title(p: &str) -> Option<String> {
    let path = Path::new(p);
    let stem = path.file_stem()?.to_string_lossy().into_owned();
    if !GENERIC_STEMS.contains(&stem.to_lowercase().as_str()) {
        return Some(stem);
    }
    let parent = path
        .parent()
        .and_then(Path::file_name)
        .map(|x| x.to_string_lossy().into_owned())
        .filter(|x| !x.is_empty() && x != "~");
    Some(parent.unwrap_or(stem))
}

/// The Claude Docs connector's batch tool, whatever the server is called
/// (`mcp__claude_ai_Claude_Docs__batch`).
fn is_docs_batch(name: &str) -> bool {
    name.strip_prefix("mcp__")
        .and_then(|r| r.rsplit_once("__"))
        .is_some_and(|(server, tool)| tool == "batch" && server.ends_with("Claude_Docs"))
}

fn handle_tool_use(
    b: &Value,
    d: &mut Delta,
    pending: &mut HashMap<String, Pending>,
    seen: &mut Seen,
    opts: &ParseOpts,
    ts: i64,
) {
    let (Some(name), Some(id)) = (s(b, "name"), s(b, "id")) else {
        return;
    };
    let input = b.get("input").cloned().unwrap_or(Value::Null);
    match name {
        "Artifact" => {
            // Only a publish makes an artifact; quickstart, read and list replies name other ones.
            if !matches!(s(&input, "action"), None | Some("publish")) {
                return;
            }
            let title = s(&input, "title")
                .filter(|t| !t.trim().is_empty())
                .map(String::from)
                .or_else(|| s(&input, "file_path").and_then(path_title));
            let input_url = s(&input, "url")
                .filter(|u| RE_ARTIFACT.is_match(u))
                .map(String::from);
            pending.insert(id.to_string(), Pending::Artifact { title, input_url });
        }
        "Bash" => {
            if let Some(cmd) = s(&input, "command") {
                scan_jira(d, seen, cmd, ts);
                scan_jira_urls(d, cmd);
                if is_git_commit(cmd) {
                    pending.insert(
                        id.to_string(),
                        Pending::Commit {
                            message: commit_message(cmd),
                        },
                    );
                }
            }
        }
        n if is_docs_batch(n) => {
            // A batch writes a Claude Docs doc, a new one with `container.create`; the reply
            // names the doc.
            let title = input
                .pointer("/container/create/name")
                .and_then(Value::as_str)
                .filter(|t| !t.trim().is_empty())
                .map(String::from);
            pending.insert(id.to_string(), Pending::Doc { title });
        }
        "Write" | "Edit" | "NotebookEdit" => {
            let p = s(&input, "file_path").or_else(|| s(&input, "notebook_path"));
            if let Some(dir) = p.and_then(|p| Path::new(p).parent()) {
                let dir = dir.to_string_lossy();
                if !dir.is_empty() && !dir_ignored(&dir, opts.ignore_dirs) {
                    *d.folders.entry(dir.into_owned()).or_insert(0) += 1;
                }
            }
        }
        _ => {}
    }
}

#[cfg(test)]
mod tests;
