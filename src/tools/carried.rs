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
//! Where eye cannot see use, a row says so (`used` is null, "not reported"), never 0. A size is the
//! characters of the text on disk or in the listing divided by four; it is null for what eye cannot
//! see (an MCP server's tool schemas). The ranking is reliable; the totals are rough.

use super::report::{commas, mcp_server};
use crate::agents::{Carried, CarriedKind};
use crate::config::Config;
use crate::db::Db;
use crate::usage::day_of;
use anyhow::Result;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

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
    /// The sessions of the window that carried it.
    pub sessions: i64,
    pub note: String,
}

impl Row {
    /// The JSON of one item of the `carried` list.
    pub fn json(&self) -> Value {
        json!({"agent": self.agent, "kind": self.kind, "name": self.name, "from": self.from,
            "tokens": self.tokens, "tokens_known": self.tokens.is_some(), "used": self.used,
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

impl Window {
    fn new(
        db: &Db,
        (from, to): (&str, &str),
        offset: &dyn Fn(i64) -> i64,
        left_out: &HashSet<String>,
    ) -> Result<Window> {
        let mut w = Window {
            agent_of: HashMap::new(),
            per_agent: BTreeMap::new(),
            per_project: BTreeMap::new(),
        };
        let mut st = db.conn.prepare(
            "SELECT id, agent, COALESCE(last_activity_at, started_at), project_dir FROM session",
        )?;
        let mut rows = st.query([])?;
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
    /// The agents whose tool calls are in the window: for the others, use is not reported.
    reports_calls: BTreeSet<String>,
}

impl Facts {
    fn read(db: &Db, w: &Window) -> Result<Facts> {
        let mut f = Facts::default();
        let mut st = db
            .conn
            .prepare("SELECT session_id, kind, name, items, chars FROM context_seen")?;
        let mut rows = st.query([])?;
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
        let mut st = db
            .conn
            .prepare("SELECT DISTINCT session_id, agent, tool FROM tool_day")?;
        let mut rows = st.query([])?;
        while let Some(r) = rows.next()? {
            let (sid, agent, tool): (String, String, String) = (r.get(0)?, r.get(1)?, r.get(2)?);
            if !w.agent_of.contains_key(&sid) {
                continue;
            }
            f.reports_calls.insert(agent.clone());
            if let Some(server) = server_id(&tool) {
                f.called
                    .entry((agent, server.to_string()))
                    .or_default()
                    .insert(sid);
            }
        }
        Ok(f)
    }

    /// In how many sessions a server was called (of those in `among`, when given), when the
    /// agent's calls are reported.
    fn server_used(
        &self,
        agent: &str,
        id: &str,
        among: Option<&BTreeMap<String, i64>>,
    ) -> Option<i64> {
        if !self.reports_calls.contains(agent) {
            return None;
        }
        let called = self.called.get(&(agent.to_string(), id.to_string()));
        Some(called.map_or(0, |s| {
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

/// `(agent, kind, name or server id)`.
type Key = (String, &'static str, String);

/// The rows for what the sessions of the window listed.
fn loaded_rows(f: &Facts, configured: &[(String, Carried)]) -> BTreeMap<Key, Row> {
    let mut rows = BTreeMap::new();
    for ((agent, kind, key), chars) in &f.loaded {
        let sessions = chars.len() as i64;
        let (name, from, used) = match *kind {
            "mcp" => (
                mcp_server(&format!("mcp__{key}__x")).unwrap_or_else(|| key.clone()),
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
                (key.clone(), from, Some(f.skill_used(agent, key, chars)))
            }
            _ => match key.strip_suffix(" (project)") {
                Some(file) => (file.to_string(), "project".to_string(), None),
                None => (key.clone(), "global".to_string(), None),
            },
        };
        let loaded = format!("Loaded in {}", sessions_text(sessions));
        let note = match (*kind, used) {
            ("instructions", _) => format!("{loaded}."),
            (_, Some(0)) => format!("{loaded}, never used."),
            (_, Some(n)) => format!("{loaded}, used in {n}."),
            (_, None) => format!("{loaded}. Use is not reported."),
        };
        rows.insert(
            (agent.clone(), *kind, key.clone()),
            Row {
                agent: agent.clone(),
                kind,
                name,
                from,
                tokens: tokens(median(chars.values().copied())),
                used,
                sessions,
                note,
            },
        );
    }
    rows
}

/// Build the rows for the sessions of the window `from` to `to` (local days, `days` of them).
pub fn build(
    db: &Db,
    cfg: &Config,
    days: i64,
    window: (&str, &str),
    offset: &dyn Fn(i64) -> i64,
    left_out: &HashSet<String>,
) -> Result<Vec<Row>> {
    let agents = crate::agents::enabled(cfg);
    let w = Window::new(db, window, offset, left_out)?;
    let f = Facts::read(db, &w)?;
    let configured: Vec<(String, Carried)> = agents
        .iter()
        .flat_map(|a| a.carried().into_iter().map(|c| (a.id().to_string(), c)))
        .collect();
    let mut rows = loaded_rows(&f, &configured);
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
        let sessions = w.per_agent.get(agent).copied().unwrap_or(0);
        let short = agents
            .iter()
            .find(|a| a.id() == agent)
            .map_or(agent.as_str(), |a| a.short_name());
        let (sessions, used, note) = if lists.contains(agent) {
            (
                0,
                None,
                format!("Not listed in any session in the last {days} days."),
            )
        } else {
            let used = (kind == "mcp")
                .then(|| f.server_used(agent, &c.name, None))
                .flatten();
            let note = match (kind, used) {
                ("instructions", _) => "Loaded at the start of every session.".to_string(),
                (_, Some(0)) => format!("Configured, never used in {days} days."),
                (_, Some(n)) => format!("Configured, used in {n} of {}.", sessions_text(sessions)),
                (_, None) => format!("Configured. Use is not reported for {short}."),
            };
            (sessions, used, note)
        };
        rows.insert(
            key,
            Row {
                agent: agent.clone(),
                kind,
                name: c.name.clone(),
                from: c.from.clone(),
                tokens: c.chars.and_then(tokens),
                used,
                sessions,
                note,
            },
        );
    }
    // what the agents' memory loads: the health of each store says what to tell
    let memory = crate::memory::build(
        db,
        &agents,
        crate::util::now_ms(),
        crate::memory::Options { refresh: false },
    )?;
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
