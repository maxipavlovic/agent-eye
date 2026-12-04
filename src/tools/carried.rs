//! CARRIED: what each agent loads into a session before you type, how big it is, and whether it
//! gets used. One flat table for every agent, built on the server and sent as it is (`GET
//! /api/tools`, the `carried` list), with the sentence of each row.
//!
//! Two sources fill it:
//! - what a session's transcript says it loaded (`context_seen`, Claude Code today): MCP servers,
//!   skills and instruction files, in the sessions of the window. Use is counted in those same
//!   sessions: a server by its tool calls (`tool_day`, sub-agents included), a skill by the times
//!   it ran (`skill_used`).
//! - what the agent's settings and files say now (`Agent::carried`): instructions, skills and MCP
//!   server names. These sessions do not list what they loaded, so a row says "configured".
//!
//! A third source, `memory`, adds one row per memory store: how full it is, how long it lasts and how
//! much of it is never opened (`memory::carried`). Memory is loaded in every session, so its use is
//! not a count of sessions and `used` stays null.
//!
//! Where eye cannot see use, a row says so (`used` is null, "not reported"), never 0: an agent whose
//! reader does not name MCP calls (`Agent::names_mcp_calls`) never reads "never used". A size is the
//! characters of the text on disk or in the listing divided by four; it is null for what eye cannot
//! see (an MCP server's tool schemas). The ranking is reliable; the totals are rough.
//!
//! Each fact is said once, and by the server: `size_text` and `used_text` are the cells, and `note`
//! says only what they do not (where the row comes from, why use is not reported). The board and
//! the CLI print them as they are.

use super::report::{commas, server_display};
use crate::agents::{Agents, Carried, CarriedKind};
use crate::db::Db;
use crate::usage::day_of;
use crate::util::fmt_tokens;
use anyhow::Result;
use rusqlite::params;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

const DAY_MS: i64 = 86_400_000;

/// The sentence under the table's title that says what it is and where to switch things off.
const HELP: &str = "What each agent loads into a session before you type. eye only reports it: switch things off in Claude Code with /doctor, and in the other agents in their config file.";

/// What the CARRIED table is, as the board and the CLI print it: [`HELP`], and which agents say what
/// a session loaded and whether it was used (the others say what is configured).
pub fn help(agents: &Agents) -> String {
    let names: Vec<&str> = agents
        .iter()
        .filter(|a| a.lists_context())
        .map(|a| a.name())
        .collect();
    if names.is_empty() {
        return HELP.to_string();
    }
    format!(
        "{HELP} Loaded and used are seen for {}; the other agents say configured.",
        names.join(" and ")
    )
}

/// One thing an agent carries into every session.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    pub agent: String,
    /// `instructions`, `memory`, `mcp` or `skill`.
    pub kind: &'static str,
    /// The server's display name, the skill's name, the instruction file's name.
    pub name: String,
    /// `global`, `project`, `plugin`, `connector`, `built-in`, `config` or `other`.
    pub from: String,
    /// About how many tokens it takes in a session; None when eye cannot see it.
    pub tokens: Option<i64>,
    /// In how many of its sessions it was used; None when eye cannot see use.
    pub used: Option<i64>,
    /// The Used cell: "used in 4 of 98", "not reported", "always loaded".
    pub used_text: String,
    /// The sessions of the window that carried it.
    pub sessions: i64,
    /// What the cells do not say: where the row comes from, or why use is not reported. Empty when
    /// they say it all.
    pub note: String,
}

/// What the Used cell says of something that is loaded in every session it belongs to: nothing is
/// counted.
pub const ALWAYS: &str = "always loaded";

impl Row {
    /// The Size cell: "about 1.7k tokens", or "unknown" for a size eye cannot see (never a 0).
    pub fn size_text(&self) -> String {
        self.tokens.map_or_else(
            || "unknown".to_string(),
            |t| format!("about {} tokens", fmt_tokens(t)),
        )
    }

    /// The JSON of one item of the `carried` list.
    pub fn json(&self) -> Value {
        json!({"agent": self.agent, "kind": self.kind, "name": self.name, "from": self.from,
            "tokens": self.tokens, "tokens_known": self.tokens.is_some(),
            "size_text": self.size_text(), "used": self.used, "used_text": self.used_text,
            "sessions": self.sessions, "note": self.note})
    }

    /// Carried and never used: the rows the table shows first.
    fn unused(&self) -> bool {
        self.used == Some(0)
    }

    /// What it took over the window: its size in every session that carried it. None when the size
    /// is not known.
    fn total(&self) -> Option<i64> {
        self.tokens.map(|t| t * self.sessions.max(1))
    }
}

/// The table: carried but unused first, then the rest, each by what it took over the window. A
/// size that is not known comes last in its group.
pub fn sort(rows: &mut [Row]) {
    rows.sort_by(|a, b| {
        b.unused()
            .cmp(&a.unused())
            .then_with(|| b.total().cmp(&a.total()))
            .then_with(|| a.agent.cmp(&b.agent))
            .then_with(|| a.name.cmp(&b.name))
    });
}

/// The sessions of the window that the user's own lists leave in.
struct Window {
    /// The agent of each session.
    agent_of: HashMap<String, String>,
    /// How many sessions each agent has.
    per_agent: BTreeMap<String, i64>,
    /// How many sessions each agent has in each of its project folders, for what is loaded for
    /// one project only (a project's own memory).
    per_project: BTreeMap<(String, String), i64>,
}

/// The sessions that could be in a window starting on `from`, as an SQL condition on `session`
/// (`?1` is the earliest time to read, a day before the window's first day so that every time zone
/// is covered): the other scans of this table read only these. The window itself is decided by
/// local day, in [`Window::new`].
const NEAR: &str = "COALESCE(last_activity_at, started_at) >= ?1";

/// The earliest time that can fall on the local day `from` or later: a day before `now - days`.
fn earliest(now: i64, days: i64) -> i64 {
    now - (days + 1) * DAY_MS
}

impl Window {
    fn new(
        db: &Db,
        (from, to): (&str, &str),
        near: i64,
        offset: &dyn Fn(i64) -> i64,
        left_out: &HashSet<String>,
    ) -> Result<Window> {
        let mut w = Window {
            agent_of: HashMap::new(),
            per_agent: BTreeMap::new(),
            per_project: BTreeMap::new(),
        };
        let mut st = db.conn.prepare(&format!(
            "SELECT id, agent, COALESCE(last_activity_at, started_at), project_dir FROM session
             WHERE {NEAR}"
        ))?;
        let mut rows = st.query([near])?;
        while let Some(r) = rows.next()? {
            let (id, agent, at): (String, String, Option<i64>) = (r.get(0)?, r.get(1)?, r.get(2)?);
            let project: Option<String> = r.get(3)?;
            let Some(at) = at else {
                continue;
            };
            let day = day_of(at, offset);
            if left_out.contains(&id) || day.as_str() < from || day.as_str() > to {
                continue;
            }
            *w.per_agent.entry(agent.clone()).or_default() += 1;
            if let Some(p) = project {
                *w.per_project.entry((agent.clone(), p)).or_default() += 1;
            }
            w.agent_of.insert(id, agent);
        }
        Ok(w)
    }
}

/// What the sessions of the window say, by agent.
#[derive(Default)]
struct Facts {
    /// What each session listed, by `(agent, kind, name)`: the characters it saw. A server is by
    /// its id (the part of a tool name between `mcp__` and the last `__`), and the listing of its
    /// tools and its instructions add up.
    loaded: BTreeMap<(String, &'static str, String), BTreeMap<String, i64>>,
    /// The sessions a skill or command ran in, by `(agent, name)`.
    ran: BTreeMap<(String, String), BTreeSet<String>>,
    /// The sessions that called a server's tools, by `(agent, server id)`.
    called: BTreeMap<(String, String), BTreeSet<String>>,
    /// The agents whose reader names MCP calls (`Agent::names_mcp_calls`): for the others, use is
    /// not reported, whatever else they did.
    names_calls: BTreeSet<String>,
    /// The agents with a tool call in the window.
    has_calls: BTreeSet<String>,
}

/// What the window says about the use of an MCP server.
enum Use {
    /// In how many sessions its tools were called.
    Seen(i64),
    /// The agent's reader does not name MCP calls.
    NotNamed,
    /// No tool call of the agent is counted in the window (yet).
    NoCalls,
}

impl Use {
    /// The count, None where eye cannot see use.
    fn count(&self) -> Option<i64> {
        match self {
            Use::Seen(n) => Some(*n),
            Use::NotNamed | Use::NoCalls => None,
        }
    }
}

impl Facts {
    /// Read what the sessions of `w` listed and called. Only the sessions that can be in the window
    /// are read (`near`), not every row ever kept.
    fn read(db: &Db, w: &Window, agents: &Agents, near: i64) -> Result<Facts> {
        let mut f = Facts {
            names_calls: agents
                .iter()
                .filter(|a| a.names_mcp_calls())
                .map(|a| a.id().to_string())
                .collect(),
            ..Facts::default()
        };
        let mut st = db.conn.prepare(&format!(
            "SELECT c.session_id, c.kind, c.name, c.items, c.chars FROM context_seen c
             WHERE c.session_id IN (SELECT id FROM session WHERE {NEAR})"
        ))?;
        let mut rows = st.query(params![near])?;
        while let Some(r) = rows.next()? {
            let sid: String = r.get(0)?;
            let Some(agent) = w.agent_of.get(&sid) else {
                continue;
            };
            let (kind, name): (String, String) = (r.get(1)?, r.get(2)?);
            let (items, chars): (i64, i64) = (r.get(3)?, r.get(4)?);
            let kind = match kind.as_str() {
                "server" | "server_notes" => "mcp",
                "skill" => "skill",
                "instructions" => "instructions",
                "skill_used" if items > 0 => {
                    f.ran.entry((agent.clone(), name)).or_default().insert(sid);
                    continue;
                }
                _ => continue,
            };
            *f.loaded
                .entry((agent.clone(), kind, name))
                .or_default()
                .entry(sid)
                .or_default() += chars;
        }
        let mut st = db.conn.prepare(&format!(
            "SELECT DISTINCT session_id, agent, tool FROM tool_day
             WHERE session_id IN (SELECT id FROM session WHERE {NEAR})"
        ))?;
        let mut rows = st.query(params![near])?;
        while let Some(r) = rows.next()? {
            let (sid, agent, tool): (String, String, String) = (r.get(0)?, r.get(1)?, r.get(2)?);
            if !w.agent_of.contains_key(&sid) {
                continue;
            }
            f.has_calls.insert(agent.clone());
            if let Some(server) = server_id(&tool) {
                f.called
                    .entry((agent, server.to_string()))
                    .or_default()
                    .insert(sid);
            }
        }
        Ok(f)
    }

    /// What the window says of the use of a server (of the sessions in `among`, when given).
    fn server_used(&self, agent: &str, id: &str, among: Option<&BTreeMap<String, i64>>) -> Use {
        if !self.names_calls.contains(agent) {
            return Use::NotNamed;
        }
        if !self.has_calls.contains(agent) {
            return Use::NoCalls;
        }
        let called = self.called.get(&(agent.to_string(), id.to_string()));
        Use::Seen(called.map_or(0, |s| {
            s.iter()
                .filter(|sid| among.is_none_or(|m| m.contains_key(*sid)))
                .count() as i64
        }))
    }

    /// In how many of the sessions in `among` a skill ran.
    fn skill_used(&self, agent: &str, name: &str, among: &BTreeMap<String, i64>) -> i64 {
        self.ran
            .get(&(agent.to_string(), name.to_string()))
            .map_or(0, |s| {
                s.iter().filter(|sid| among.contains_key(*sid)).count() as i64
            })
    }
}

/// The server of an MCP tool name: `mcp__claude_ai_Slack__send` is `claude_ai_Slack`.
fn server_id(tool: &str) -> Option<&str> {
    let rest = tool.strip_prefix("mcp__")?;
    rest.rsplit_once("__").map(|(s, _)| s)
}

/// Where a server a session listed comes from, by the id its tools carry.
fn server_from(id: &str) -> &'static str {
    if id.starts_with("claude_ai_") {
        "connector"
    } else if id.starts_with("plugin_") {
        "plugin"
    } else {
        "config"
    }
}

/// The middle value.
fn median(values: impl Iterator<Item = i64>) -> i64 {
    let mut v: Vec<i64> = values.collect();
    v.sort_unstable();
    v.get(v.len() / 2).copied().unwrap_or(0)
}

/// About how many tokens `chars` characters are: a quarter of them. None for none seen.
fn tokens(chars: i64) -> Option<i64> {
    (chars > 0).then_some((chars + 2) / 4)
}

fn sessions_text(n: i64) -> String {
    format!("{} session{}", commas(n), if n == 1 { "" } else { "s" })
}

/// The Used cell of something whose use is counted: "used in 4 of 98".
fn used_in(n: i64, of: i64) -> String {
    format!("used in {} of {}", commas(n), commas(of))
}

/// The Used cell where use cannot be seen.
const NOT_REPORTED: &str = "not reported";

/// `(agent, kind, name or server id)`.
type Key = (String, &'static str, String);

/// The Used cell and the note of something a session listed, in `sessions` of the window.
fn loaded_texts(kind: &str, used: &Use, sessions: i64, days: i64, short: &str) -> (String, String) {
    let loaded = format!("Loaded in {}.", sessions_text(sessions));
    match (kind, used) {
        ("instructions", _) => (ALWAYS.to_string(), loaded),
        (_, Use::Seen(n)) => (used_in(*n, sessions), String::new()),
        (_, other) => (
            NOT_REPORTED.to_string(),
            format!("{loaded} {}", why(other, days, short)),
        ),
    }
}

/// Why use cannot be seen.
fn why(used: &Use, days: i64, short: &str) -> String {
    match used {
        Use::NotNamed => format!("{short} does not name MCP calls, so use cannot be seen."),
        _ => format!("No tool call of {short} was counted in the last {days} days."),
    }
}

/// The rows for what the sessions of the window listed.
fn loaded_rows(
    f: &Facts,
    configured: &[(String, Carried)],
    agents: &Agents,
    days: i64,
) -> BTreeMap<Key, Row> {
    let mut rows = BTreeMap::new();
    for ((agent, kind, key), chars) in &f.loaded {
        let sessions = chars.len() as i64;
        let short = agents.short_name(agent).to_string();
        let (name, from, used) = match *kind {
            "mcp" => (
                server_display(key),
                server_from(key).to_string(),
                f.server_used(agent, key, Some(chars)),
            ),
            "skill" => {
                let from = configured
                    .iter()
                    .find(|(a, c)| a == agent && c.kind == CarriedKind::Skill && &c.name == key)
                    .map_or_else(
                        || if key.contains(':') { "plugin" } else { "other" }.to_string(),
                        |(_, c)| c.from.clone(),
                    );
                (
                    key.clone(),
                    from,
                    Use::Seen(f.skill_used(agent, key, chars)),
                )
            }
            _ => match key.strip_suffix(" (project)") {
                Some(file) => (file.to_string(), "project".to_string(), Use::NotNamed),
                None => (key.clone(), "global".to_string(), Use::NotNamed),
            },
        };
        let (used_text, note) = loaded_texts(kind, &used, sessions, days, &short);
        rows.insert(
            (agent.clone(), *kind, key.clone()),
            Row {
                agent: agent.clone(),
                kind,
                name,
                from,
                tokens: tokens(median(chars.values().copied())),
                used: used.count(),
                used_text,
                sessions,
                note,
            },
        );
    }
    rows
}

/// The row of something configured that no session listed, for an agent whose sessions do not
/// list what they loaded: what is known is that it is set up.
fn configured_row(
    agent: &str,
    kind: &'static str,
    c: &Carried,
    used: &Use,
    sessions: i64,
    days: i64,
    short: &str,
) -> Row {
    let (used_text, note) = match (kind, used) {
        ("instructions", _) => (ALWAYS.to_string(), "Configured.".to_string()),
        ("mcp", Use::Seen(n)) => (used_in(*n, sessions), "Configured.".to_string()),
        ("mcp", other) => (
            NOT_REPORTED.to_string(),
            format!("Configured. {}", why(other, days, short)),
        ),
        _ => (
            NOT_REPORTED.to_string(),
            format!("Configured. {short} does not report which skills ran."),
        ),
    };
    Row {
        agent: agent.to_string(),
        kind,
        name: c.name.clone(),
        from: c.from.clone(),
        tokens: c.chars.and_then(tokens),
        used: used.count().filter(|_| kind == "mcp"),
        used_text,
        sessions,
        note,
    }
}

/// Build the rows for the sessions of the window `from` to `to` (local days, `days` of them, the
/// last one the day of `now`).
pub fn build(
    db: &Db,
    agents: &Agents,
    days: i64,
    window: (&str, &str),
    now: i64,
    offset: &dyn Fn(i64) -> i64,
    left_out: &HashSet<String>,
) -> Result<Vec<Row>> {
    let near = earliest(now, days);
    let w = Window::new(db, window, near, offset, left_out)?;
    let f = Facts::read(db, &w, agents, near)?;
    let configured: Vec<(String, Carried)> = agents
        .iter()
        .flat_map(|a| a.carried().into_iter().map(|c| (a.id().to_string(), c)))
        .collect();
    let mut rows = loaded_rows(&f, &configured, agents, days);
    // an agent whose sessions list what they loaded says whether a configured thing was there
    let lists: BTreeSet<&String> = f.loaded.keys().map(|(a, _, _)| a).collect();
    for (agent, c) in &configured {
        let kind = match c.kind {
            CarriedKind::Instructions => "instructions",
            // the memory rows come from the memory report, not from what the files say
            CarriedKind::Memory => continue,
            CarriedKind::Mcp => "mcp",
            CarriedKind::Skill => "skill",
        };
        let key = (agent.clone(), kind, c.name.clone());
        if let Some(row) = rows.get_mut(&key) {
            // what is on disk now is the size to go by
            row.tokens = c.chars.and_then(tokens).or(row.tokens);
            continue;
        }
        let short = agents.short_name(agent);
        let row = if lists.contains(agent) {
            Row {
                agent: agent.clone(),
                kind,
                name: c.name.clone(),
                from: c.from.clone(),
                tokens: c.chars.and_then(tokens),
                used: None,
                used_text: "not loaded".to_string(),
                sessions: 0,
                note: format!("Configured, but no session in the last {days} days listed it."),
            }
        } else {
            let sessions = w.per_agent.get(agent).copied().unwrap_or(0);
            let used = if kind == "mcp" {
                f.server_used(agent, &c.name, None)
            } else {
                Use::NotNamed
            };
            configured_row(agent, kind, c, &used, sessions, days, &short)
        };
        rows.insert(key, row);
    }
    // what the agents' memory loads: the health of each store says what to tell
    let memory = crate::memory::build(db, agents, now, crate::memory::Options { refresh: false })?;
    let sessions = |h: &crate::memory::Health| match &h.project_dir {
        None => w.per_agent.get(&h.agent).copied().unwrap_or(0),
        Some(p) => w
            .per_project
            .get(&(h.agent.clone(), p.clone()))
            .copied()
            .unwrap_or(0),
    };
    for row in crate::memory::carried::rows(&memory, &sessions) {
        rows.insert((row.agent.clone(), row.kind, row.name.clone()), row);
    }
    let mut out: Vec<Row> = rows.into_values().collect();
    sort(&mut out);
    Ok(out)
}

#[cfg(test)]
mod tests;
