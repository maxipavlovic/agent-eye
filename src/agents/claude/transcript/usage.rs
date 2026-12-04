//! Token use from Claude Code transcripts: per message for usage by day, and for a sub-agent's
//! transcript together with its tool calls.

use super::super::super::append_only::for_each_line;
use super::super::context::ContextReader;
use super::super::tools::Tools;
use super::s;
use crate::model::Tokens;
use crate::usage::UsageMsg;
use crate::util::iso_to_ms;
use anyhow::Result;
use serde_json::Value;
use std::path::Path;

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

/// Token use, tool calls and the skills run in a transcript from `from` on (sub-agent transcripts:
/// nothing else is read). The calls go to `tools`, which holds those still waiting for a result,
/// the skills to `ctx`.
/// Returns the counts, the last message id counted and the offset after the last complete line.
pub fn parse_usage_file(
    path: &Path,
    from: u64,
    last_id: Option<String>,
    tools: &mut Tools,
    ctx: &mut ContextReader,
) -> Result<(Tokens, Option<String>, u64, Vec<UsageMsg>)> {
    let (mut total, mut last) = (Tokens::default(), last_id);
    let mut msgs = vec![];
    let mut seen_ts = 0;
    let offset = for_each_line(path, from, |line| {
        let usage = line.windows(7).any(|w| w == b"\"usage\"");
        let calls = tools.wants(line);
        let skills = ctx.wants(line);
        if !usage && !calls && !skills {
            return;
        }
        let Ok(v) = serde_json::from_slice::<Value>(line) else {
            return;
        };
        let ty = v.get("type").and_then(Value::as_str).unwrap_or("");
        if calls {
            tools.line(&v, ty);
        }
        if skills {
            ctx.line(&v, ty);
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
