//! The tool calls of the last days, as the CLI (`eye usage --by tool`) and the board
//! (`GET /api/tools`) read them: calls per tool and agent with how they ended, how many ran inside
//! sub-agents, and the programs shell lines used. The server writes every sentence; nothing here
//! is recomputed by a reader.
//!
//! Sessions the user's own lists leave out are left out: hidden ones, those of an agent that is
//! switched off, a quiet origin (`[board] quiet`) and a folder `[exclude]` leaves out, however
//! they came to hold rows. Rows of a session that is gone (an older eye forgot it) are in no number.

use super::store::Counts;
use crate::config::Config;
use crate::db::Db;
use crate::quiet::Quiet;
use crate::usage::day_of;
use anyhow::Result;
use rusqlite::params;
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashSet};

const DAY_MS: i64 = 86_400_000;
/// The programs the report lists, most used first.
const MAX_PROGRAMS: usize = 100;

/// The calls of one agent.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AgentRow {
    pub agent: String,
    pub counts: Counts,
    /// How many of the calls ran inside sub-agents.
    pub sub_calls: i64,
}

impl AgentRow {
    /// The part of the calls that ran inside sub-agents, 0 to 1.
    pub fn sub_share(&self) -> f64 {
        if self.counts.calls == 0 {
            0.0
        } else {
            self.sub_calls as f64 / self.counts.calls as f64
        }
    }

    /// "70,456 calls, 74% inside sub-agents. 2.7% failed, 51 blocked."
    pub fn text(&self) -> String {
        let c = &self.counts;
        let mut out = format!("{} call{}", commas(c.calls), plural(c.calls));
        if self.sub_calls > 0 {
            out += &format!(", {}% inside sub-agents", percent(self.sub_calls, c.calls));
        }
        out.push('.');
        let mut parts: Vec<String> = vec![];
        if c.errors > 0 {
            parts.push(format!("{}% failed", rate(c.errors, c.calls)));
        }
        for (n, what) in [
            (c.blocked, "blocked"),
            (c.declined, "declined"),
            (c.interrupted, "stopped by you"),
        ] {
            if n > 0 {
                parts.push(format!("{} {what}", commas(n)));
            }
        }
        if c.unknown > 0 {
            parts.push(format!("{} to tools that do not exist", commas(c.unknown)));
        }
        if !parts.is_empty() {
            out += &format!(" {}.", parts.join(", "));
        }
        out
    }

    fn json(&self) -> Value {
        let mut v = counts_json(&self.counts);
        v["agent"] = json!(self.agent);
        v["sub_calls"] = json!(self.sub_calls);
        v["sub_share"] = json!((self.sub_share() * 1000.0).round() / 1000.0);
        v["text"] = json!(self.text());
        v
    }
}

/// The calls of one tool of one agent.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ToolRow {
    pub agent: String,
    pub tool: String,
    /// `builtin`, `mcp`, or `unknown` for a name that was only ever called and never ran.
    pub kind: &'static str,
    /// The MCP server's display name, for an MCP tool.
    pub server: Option<String>,
    pub counts: Counts,
    pub sub_calls: i64,
}

impl ToolRow {
    fn json(&self) -> Value {
        let mut v = counts_json(&self.counts);
        v["agent"] = json!(self.agent);
        v["tool"] = json!(self.tool);
        v["kind"] = json!(self.kind);
        v["server"] = json!(self.server);
        v["sub_calls"] = json!(self.sub_calls);
        v
    }
}

/// A program and the shell lines that used it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProgramRow {
    pub program: String,
    pub lines: i64,
}

/// Everything the CLI and the API show about tool calls.
#[derive(Debug, Clone, Default)]
pub struct Report {
    pub days: i64,
    pub from: String,
    pub to: String,
    pub agents: Vec<AgentRow>,
    /// Most calls first.
    pub tools: Vec<ToolRow>,
    /// Most lines first.
    pub programs: Vec<ProgramRow>,
    /// Sessions whose tool calls are not counted yet (the background pass is still at it).
    pub backfill_left: usize,
}

impl Report {
    /// The JSON of `GET /api/tools` (without the `carried` part, which another reader adds).
    pub fn json(&self) -> Value {
        json!({
            "days": self.days, "from": self.from, "to": self.to,
            "agents": self.agents.iter().map(AgentRow::json).collect::<Vec<_>>(),
            "tools": self.tools.iter().map(ToolRow::json).collect::<Vec<_>>(),
            "programs": self.programs.iter()
                .map(|p| json!({"program": p.program, "lines": p.lines})).collect::<Vec<_>>(),
            "backfill_left": self.backfill_left,
        })
    }
}

fn counts_json(c: &Counts) -> Value {
    json!({"calls": c.calls, "errors": c.errors, "blocked": c.blocked, "declined": c.declined,
        "interrupted": c.interrupted, "unknown": c.unknown, "out_bytes": c.out_bytes})
}

/// The server a tool of an MCP server belongs to, by its display name: `mcp__claude_ai_Slack__send`
/// is "Slack", `mcp__plugin_slack_slack__x` is "slack". None for a tool that is not an MCP one.
pub fn mcp_server(tool: &str) -> Option<String> {
    let rest = tool.strip_prefix("mcp__")?;
    let server = rest.rsplit_once("__").map_or(rest, |(s, _)| s);
    if let Some(name) = server.strip_prefix("claude_ai_") {
        return Some(name.replace('_', " "));
    }
    if let Some(rest) = server.strip_prefix("plugin_") {
        // `plugin_<plugin>_<server>`: the plugin's name has no underscore
        return Some(rest.split_once('_').map_or(rest, |(_, s)| s).to_string());
    }
    Some(server.to_string())
}

/// Build the report for the last `days` local days ending today (`now`).
pub fn build(
    db: &Db,
    cfg: &Config,
    days: i64,
    now: i64,
    offset: &dyn Fn(i64) -> i64,
) -> Result<Report> {
    let days = days.clamp(1, 366);
    let to = day_of(now, offset);
    let from = day_of(now - (days - 1) * DAY_MS, offset);
    let left_out = left_out(db, cfg)?;

    let mut st = db.conn.prepare(
        "SELECT t.session_id, t.agent, t.tool, t.sub, sum(t.calls), sum(t.errors), sum(t.blocked),
                sum(t.declined), sum(t.interrupted), sum(t.unknown), sum(t.out_bytes)
         FROM tool_day t JOIN session s ON s.id=t.session_id
         WHERE t.day>=?1 AND t.day<=?2
         GROUP BY t.session_id, t.agent, t.tool, t.sub",
    )?;
    let mut agents: BTreeMap<String, AgentRow> = BTreeMap::new();
    let mut tools: BTreeMap<(String, String), ToolRow> = BTreeMap::new();
    let mut rows = st.query(params![from, to])?;
    while let Some(r) = rows.next()? {
        let sid: String = r.get(0)?;
        if left_out.contains(&sid) {
            continue;
        }
        let (agent, tool): (String, String) = (r.get(1)?, r.get(2)?);
        let sub = r.get::<_, i64>(3)? != 0;
        let c = Counts {
            calls: r.get(4)?,
            errors: r.get(5)?,
            blocked: r.get(6)?,
            declined: r.get(7)?,
            interrupted: r.get(8)?,
            unknown: r.get(9)?,
            out_bytes: r.get(10)?,
        };
        let a = agents.entry(agent.clone()).or_insert_with(|| AgentRow {
            agent: agent.clone(),
            ..Default::default()
        });
        a.counts.merge(&c);
        let t = tools
            .entry((agent.clone(), tool.clone()))
            .or_insert_with(|| ToolRow {
                server: mcp_server(&tool),
                agent,
                tool,
                ..Default::default()
            });
        t.counts.merge(&c);
        if sub {
            a.sub_calls += c.calls;
            t.sub_calls += c.calls;
        }
    }
    let mut tools: Vec<ToolRow> = tools.into_values().collect();
    for t in &mut tools {
        t.kind = if t.counts.unknown == t.counts.calls {
            "unknown"
        } else if t.server.is_some() {
            "mcp"
        } else {
            "builtin"
        };
    }
    tools.sort_by(|a, b| {
        b.counts
            .calls
            .cmp(&a.counts.calls)
            .then_with(|| a.tool.cmp(&b.tool))
    });
    Ok(Report {
        days,
        programs: programs(db, &from, &to, &left_out)?,
        from,
        to,
        agents: agents.into_values().collect(),
        tools,
        backfill_left: super::backfill::waiting(db, &crate::agents::enabled(cfg))?,
    })
}

fn programs(db: &Db, from: &str, to: &str, left_out: &HashSet<String>) -> Result<Vec<ProgramRow>> {
    let mut st = db.conn.prepare(
        "SELECT p.session_id, p.program, sum(p.lines)
         FROM program_day p JOIN session s ON s.id=p.session_id
         WHERE p.day>=?1 AND p.day<=?2 GROUP BY p.session_id, p.program",
    )?;
    let mut by: BTreeMap<String, i64> = BTreeMap::new();
    let mut rows = st.query(params![from, to])?;
    while let Some(r) = rows.next()? {
        if !left_out.contains(&r.get::<_, String>(0)?) {
            *by.entry(r.get(1)?).or_default() += r.get::<_, i64>(2)?;
        }
    }
    let mut out: Vec<ProgramRow> = by
        .into_iter()
        .map(|(program, lines)| ProgramRow { program, lines })
        .collect();
    out.sort_by(|a, b| {
        b.lines
            .cmp(&a.lines)
            .then_with(|| a.program.cmp(&b.program))
    });
    out.truncate(MAX_PROGRAMS);
    Ok(out)
}

/// The sessions no number counts: hidden ones (and those of an agent that is off), those of a quiet
/// origin, and those in a folder `[exclude]` leaves out.
fn left_out(db: &Db, cfg: &Config) -> Result<HashSet<String>> {
    let mut out = crate::hide::hidden_ids(db, cfg)?;
    let quiet = Quiet::of(cfg);
    for s in db.all_sessions()? {
        if quiet.holds(s.origin.as_deref()) || s.cwd.as_deref().is_some_and(|c| cfg.is_excluded(c))
        {
            out.insert(s.id);
        }
    }
    Ok(out)
}

fn plural(n: i64) -> &'static str {
    if n == 1 {
        ""
    } else {
        "s"
    }
}

/// 70456 as "70,456".
pub fn commas(n: i64) -> String {
    let digits = n.unsigned_abs().to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i) % 3 == 0 {
            out.push(',');
        }
        out.push(c);
    }
    if n < 0 {
        out.insert(0, '-');
    }
    out
}

/// `part` of `whole` as a whole percent.
fn percent(part: i64, whole: i64) -> i64 {
    (part as f64 * 100.0 / whole.max(1) as f64).round() as i64
}

/// `part` of `whole` as a percent with one decimal ("2.7"), "0.1" at least for anything.
fn rate(part: i64, whole: i64) -> String {
    let p = part as f64 * 100.0 / whole.max(1) as f64;
    format!("{:.1}", if part > 0 { p.max(0.1) } else { p })
}

/// 2048 as "2 KB", 5_400_000 as "5.2 MB".
pub fn bytes_text(n: i64) -> String {
    let n = n.max(0) as f64;
    match n {
        n if n < 1024.0 => format!("{n:.0} B"),
        n if n < 1024.0 * 1024.0 => format!("{:.0} KB", n / 1024.0),
        n if n < 1024.0 * 1024.0 * 1024.0 => format!("{:.1} MB", n / 1024.0 / 1024.0),
        n => format!("{:.1} GB", n / 1024.0 / 1024.0 / 1024.0),
    }
}

#[cfg(test)]
mod tests;
