//! The tool calls of the last days, as the CLI (`eye usage --by tool`) and the board
//! (`GET /api/tools`) read them: calls per tool and agent with how they ended, how many ran inside
//! sub-agents, and the programs shell lines used, ranked by how often each starts a command. The
//! server writes every sentence; nothing here is recomputed by a reader.
//!
//! Sessions the user's own lists leave out are left out (`gates::left_out`), however they came to
//! hold rows. Rows of a session that is gone (an older eye forgot it) are in no number.

use super::store::Counts;
use super::ToolOutcome;
use crate::config::Config;
use crate::db::Db;
use crate::gates::{self, Purpose};
use crate::usage::day_of;
use anyhow::Result;
use rusqlite::params;
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashSet};

const DAY_MS: i64 = 86_400_000;
/// The programs the report ranks, the ones that start most commands first.
const MAX_PROGRAMS: usize = 100;
/// The filters the report lists, the most piped first.
const MAX_FILTERS: usize = 20;
/// The filters the sentence names.
const FILTER_NAMES: usize = 4;
/// What the program table's columns mean, for the CLI to print under it.
pub const PROGRAMS_NOTE: &str = "starts: lines where the program began a command, after && || ; & or a new line. lines: every line that used it.";

/// The calls of one agent.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct AgentRow {
    pub agent: String,
    pub counts: Counts,
    /// How many of the calls ran inside sub-agents.
    pub sub_calls: i64,
    /// The ways a call can end that the agent's records show (`Agent::tool_outcomes`). A count of
    /// one outside the list is "not reported", never 0.
    pub outcomes: Vec<ToolOutcome>,
    /// What else its counts cannot say (`Agent::tool_caveat`).
    pub caveat: Option<&'static str>,
}

impl AgentRow {
    /// Does the agent's record show this outcome?
    pub fn reports(&self, outcome: ToolOutcome) -> bool {
        self.outcomes.contains(&outcome)
    }

    /// The outcomes the agent cannot show, as the sentences name them: "failed", "blocked".
    fn not_reported(&self) -> Vec<&'static str> {
        [
            (ToolOutcome::Error, "failed"),
            (ToolOutcome::Blocked, "blocked"),
            (ToolOutcome::Declined, "declined"),
            (ToolOutcome::Interrupted, "stopped by you"),
            (ToolOutcome::Unknown, "tools that do not exist"),
        ]
        .into_iter()
        .filter(|(o, _)| !self.reports(*o))
        .map(|(_, what)| what)
        .collect()
    }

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
        let missing = self.not_reported();
        if !missing.is_empty() {
            out += &format!(" Not reported by the agent: {}.", missing.join(", "));
        }
        if let Some(caveat) = self.caveat {
            out += &format!(" {caveat}");
        }
        out
    }

    fn json(&self) -> Value {
        let mut v = counts_json(&self.counts);
        v["agent"] = json!(self.agent);
        v["sub_calls"] = json!(self.sub_calls);
        v["sub_share"] = json!((self.sub_share() * 1000.0).round() / 1000.0);
        v["outcomes"] = json!(self.outcomes.iter().map(|o| o.as_str()).collect::<Vec<_>>());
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

/// The calls of one MCP server of one agent: the counts of every tool of it, added up here so that
/// no reader has to.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ServerRow {
    pub agent: String,
    /// The server's display name (`ToolRow::server`).
    pub server: String,
    /// How many of its tools were called.
    pub tools: i64,
    pub counts: Counts,
    pub sub_calls: i64,
}

impl ServerRow {
    /// "MCP, 3 tools": the small label after the name.
    pub fn mark(&self) -> String {
        format!("MCP, {} tool{}", self.tools, plural(self.tools))
    }

    fn json(&self) -> Value {
        let mut v = counts_json(&self.counts);
        v["agent"] = json!(self.agent);
        v["server"] = json!(self.server);
        v["tools"] = json!(self.tools);
        v["mark"] = json!(self.mark());
        v["sub_calls"] = json!(self.sub_calls);
        v
    }
}

/// Every call of every agent, added up here so that no reader has to.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Totals {
    pub counts: Counts,
    pub sub_calls: i64,
}

impl Totals {
    fn json(&self) -> Value {
        let mut v = counts_json(&self.counts);
        v["sub_calls"] = json!(self.sub_calls);
        v
    }
}

/// A program, the shell lines in which it started a command and every line that used it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProgramRow {
    pub program: String,
    pub starts: i64,
    pub lines: i64,
}

/// A program that is used mostly after a pipe, as `head` is, with the lines that used it only there.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FilterRow {
    pub program: String,
    pub piped: i64,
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
    /// One row for each MCP server with the counts of its tools, most calls first.
    pub servers: Vec<ServerRow>,
    /// The calls of every agent added up.
    pub totals: Totals,
    /// The programs that start commands, the ones that start most first. The filters are not here.
    pub programs: Vec<ProgramRow>,
    /// The programs used mostly after a pipe, the most piped first.
    pub filters: Vec<FilterRow>,
    /// What each agent carries into a session, carried-but-unused first (`carried`).
    pub carried: Vec<super::carried::Row>,
    /// What the CARRIED table is, in a sentence or two, for the board and the CLI to print as it is.
    pub carried_text: String,
    /// Sessions whose tool calls are not counted yet (the background pass is still at it).
    pub backfill_left: usize,
}

impl Report {
    /// "Used as filters after a pipe: head (24,000), grep (9,800)." Empty when no program is used
    /// mostly after a pipe.
    pub fn filters_text(&self) -> String {
        if self.filters.is_empty() {
            return String::new();
        }
        let names: Vec<String> = self
            .filters
            .iter()
            .take(FILTER_NAMES)
            .map(|f| format!("{} ({})", f.program, commas(f.piped)))
            .collect();
        format!("Used as filters after a pipe: {}.", names.join(", "))
    }

    /// The JSON of `GET /api/tools`.
    pub fn json(&self) -> Value {
        json!({
            "days": self.days, "from": self.from, "to": self.to,
            "agents": self.agents.iter().map(AgentRow::json).collect::<Vec<_>>(),
            "tools": self.tools.iter().map(ToolRow::json).collect::<Vec<_>>(),
            "servers": self.servers.iter().map(ServerRow::json).collect::<Vec<_>>(),
            "totals": self.totals.json(),
            "programs": self.programs.iter()
                .map(|p| json!({"program": p.program, "starts": p.starts, "lines": p.lines}))
                .collect::<Vec<_>>(),
            "filters": {
                "programs": self.filters.iter()
                    .map(|f| json!({"program": f.program, "piped": f.piped})).collect::<Vec<_>>(),
                "text": self.filters_text(),
            },
            "carried": self.carried.iter().map(super::carried::Row::json).collect::<Vec<_>>(),
            "carried_text": self.carried_text,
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
    Some(server_display(
        rest.rsplit_once("__").map_or(rest, |(s, _)| s),
    ))
}

/// The display name of the server with this id (the part of its tools' names between `mcp__` and the
/// last `__`): `claude_ai_Slack` is "Slack", `plugin_slack_slack` is "slack".
pub fn server_display(id: &str) -> String {
    if let Some(name) = id.strip_prefix("claude_ai_") {
        return name.replace('_', " ");
    }
    if let Some(rest) = id.strip_prefix("plugin_") {
        // `plugin_<plugin>_<server>`: the plugin's name has no underscore
        return rest.split_once('_').map_or(rest, |(_, s)| s).to_string();
    }
    id.to_string()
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
    let enabled = crate::agents::enabled(cfg);
    let left_out = gates::left_out(db, cfg, Purpose::Counts)?;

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
    // what each agent's record can show, from the adapter; an agent that is not set up any more
    // (its sessions are left out anyway) is taken to show everything
    for a in agents.values_mut() {
        let known = enabled.get(&a.agent);
        a.outcomes = known
            .map_or(ToolOutcome::ALL.as_slice(), |k| k.tool_outcomes())
            .to_vec();
        a.caveat = known.and_then(|k| k.tool_caveat());
    }
    let mut totals = Totals::default();
    for a in agents.values() {
        totals.counts.merge(&a.counts);
        totals.sub_calls += a.sub_calls;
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
    let carried = super::carried::build(db, &enabled, days, (&from, &to), now, offset, &left_out)?;
    let (programs, filters) = programs(db, &from, &to, &left_out)?;
    Ok(Report {
        days,
        carried,
        carried_text: super::carried::help(&enabled),
        programs,
        filters,
        from,
        to,
        agents: agents.into_values().collect(),
        servers: servers_of(&tools),
        tools,
        totals,
        backfill_left: super::backfill::waiting(db, &enabled)?,
    })
}

/// One row for each MCP server of each agent, from the rows of its tools, most calls first.
fn servers_of(tools: &[ToolRow]) -> Vec<ServerRow> {
    let mut by: BTreeMap<(&str, &str), ServerRow> = BTreeMap::new();
    for t in tools {
        // a name that only ever failed to run is no server's tool, whatever its name looks like
        let (true, Some(server)) = (t.kind == "mcp", &t.server) else {
            continue;
        };
        let row = by.entry((&t.agent, server)).or_insert_with(|| ServerRow {
            agent: t.agent.clone(),
            server: server.clone(),
            ..Default::default()
        });
        row.tools += 1;
        row.counts.merge(&t.counts);
        row.sub_calls += t.sub_calls;
    }
    let mut rows: Vec<ServerRow> = by.into_values().collect();
    rows.sort_by(|a, b| {
        b.counts
            .calls
            .cmp(&a.counts.calls)
            .then_with(|| a.server.cmp(&b.server))
    });
    rows
}

/// The programs of the window, split into those that start commands (ranked by how often) and the
/// filters: a program whose lines mostly have it only after a pipe (`lines - starts > starts`).
fn programs(
    db: &Db,
    from: &str,
    to: &str,
    left_out: &HashSet<String>,
) -> Result<(Vec<ProgramRow>, Vec<FilterRow>)> {
    let mut st = db.conn.prepare(
        "SELECT p.session_id, p.program, sum(p.lines), sum(p.starts)
         FROM program_day p JOIN session s ON s.id=p.session_id
         WHERE p.day>=?1 AND p.day<=?2 GROUP BY p.session_id, p.program",
    )?;
    let mut by: BTreeMap<String, (i64, i64)> = BTreeMap::new();
    let mut rows = st.query(params![from, to])?;
    while let Some(r) = rows.next()? {
        if !left_out.contains(&r.get::<_, String>(0)?) {
            let n = by.entry(r.get(1)?).or_default();
            n.0 += r.get::<_, i64>(2)?;
            n.1 += r.get::<_, i64>(3)?;
        }
    }
    let (mut programs, mut filters) = (vec![], vec![]);
    for (program, (lines, starts)) in by {
        if lines - starts > starts {
            filters.push(FilterRow {
                program,
                piped: lines - starts,
            });
        } else {
            programs.push(ProgramRow {
                program,
                starts,
                lines,
            });
        }
    }
    programs.sort_by(|a, b| {
        b.starts
            .cmp(&a.starts)
            .then_with(|| b.lines.cmp(&a.lines))
            .then_with(|| a.program.cmp(&b.program))
    });
    programs.truncate(MAX_PROGRAMS);
    filters.sort_by(|a, b| {
        b.piped
            .cmp(&a.piped)
            .then_with(|| a.program.cmp(&b.program))
    });
    filters.truncate(MAX_FILTERS);
    Ok((programs, filters))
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
    let groups: Vec<&str> = digits
        .as_bytes()
        .rchunks(3)
        .rev()
        .map(|g| std::str::from_utf8(g).unwrap_or(""))
        .collect();
    format!("{}{}", if n < 0 { "-" } else { "" }, groups.join(","))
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
