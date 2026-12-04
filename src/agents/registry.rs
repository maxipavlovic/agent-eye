//! The registry of agent adapters: which ids are known, the list of enabled agents in order, and
//! the questions that list answers (which agent owns a session, which writes summaries, what to
//! run to resume one).

use super::{agy, claude, codex, opencode, plain_prompt, Agent, AgentRef};
use crate::config::{AgentCfg, Config};
use crate::model::Session;
use crate::util::valid_session_id;
use std::ops::Deref;
use std::path::PathBuf;
use std::sync::Mutex;

/// Builds an adapter from its `[agents.<id>]` settings.
pub type Factory = fn(&AgentCfg) -> AgentRef;

/// The id of the agent eye assumes when none is named: hooks without `--agent` and rows from
/// before eye knew several agents.
pub const LEGACY_ID: &str = "claude";

/// The agents that wrote summaries before 0.5. Their runs stay allowed whether or not their
/// lock-down is proven, so an update never turns summaries off.
const SUMMARY_AGENTS_BEFORE_0_5: [&str; 4] = ["claude", "codex", "agy", "opencode"];

/// May this agent write summaries? When its run is proven locked down, or it did before 0.5.
pub fn may_summarize(agent: &dyn Agent) -> bool {
    agent.judging_locked_down() || SUMMARY_AGENTS_BEFORE_0_5.contains(&agent.id())
}

/// The model names an agent takes for summaries: its default first (when it names one), then the
/// ones it lists, each once.
pub fn summary_choices(agent: &dyn Agent) -> Vec<&'static str> {
    let mut out: Vec<&'static str> = Vec::new();
    let all = std::iter::once(agent.default_summary_model())
        .chain(agent.summary_models().iter().copied());
    for m in all {
        if !m.is_empty() && !out.contains(&m) {
            out.push(m);
        }
    }
    out
}

static EXTRA: Mutex<Vec<(String, Factory)>> = Mutex::new(Vec::new());

/// Add an agent to the registry (or replace one with the same id). It is used only when the config
/// enables it. This is how tests bring a second agent; a program that embeds eye can do the same.
pub fn register(id: &str, factory: Factory) {
    let mut extra = EXTRA.lock().unwrap_or_else(|e| e.into_inner());
    extra.retain(|(i, _)| i != id);
    extra.push((id.to_string(), factory));
}

fn factory(id: &str) -> Option<Factory> {
    let extra = EXTRA.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((_, f)) = extra.iter().find(|(i, _)| i == id) {
        return Some(*f);
    }
    match id {
        claude::ID => Some(claude::build),
        codex::ID => Some(codex::build),
        agy::ID => Some(agy::build),
        opencode::ID => Some(opencode::build),
        _ => None,
    }
}

fn registered_ids() -> Vec<String> {
    let extra = EXTRA.lock().unwrap_or_else(|e| e.into_inner());
    let mut ids = vec![
        claude::ID.to_string(),
        codex::ID.to_string(),
        agy::ID.to_string(),
        opencode::ID.to_string(),
    ];
    ids.extend(
        extra
            .iter()
            .map(|(i, _)| i.clone())
            .filter(|i| i != claude::ID && i != codex::ID && i != agy::ID && i != opencode::ID),
    );
    ids
}

/// A list of agents in order; the first is the default.
#[derive(Clone, Default)]
pub struct Agents(Vec<AgentRef>);

impl Deref for Agents {
    type Target = [AgentRef];
    fn deref(&self) -> &[AgentRef] {
        &self.0
    }
}

impl Agents {
    /// A list of agents in the given order; the first is the default.
    pub fn from_vec(list: Vec<AgentRef>) -> Agents {
        Agents(list)
    }

    /// The agent with this id.
    pub fn get(&self, id: &str) -> Option<&AgentRef> {
        self.0.iter().find(|a| a.id() == id)
    }

    /// The first agent: used when a row or a request names none.
    pub fn default_agent(&self) -> Option<&AgentRef> {
        self.0.first()
    }

    /// The agent of a stored id; a missing or empty id means the default agent.
    pub fn resolve(&self, id: Option<&str>) -> Option<&AgentRef> {
        match id.filter(|i| !i.is_empty()) {
            Some(i) => self.get(i),
            None => self.default_agent(),
        }
    }

    /// The agent that owns a session.
    pub fn of_session(&self, s: &Session) -> Option<&AgentRef> {
        self.resolve(Some(s.agent.as_str()))
    }

    /// The agent that writes summaries: `[summary] agent`, else the default agent, when it may
    /// (`may_summarize`).
    pub fn summary_agent(&self, cfg: &Config) -> Option<&AgentRef> {
        match cfg.summary.agent.trim() {
            "" => self.default_agent(),
            id => self.get(id),
        }
        .filter(|a| may_summarize(a.as_ref()))
    }

    /// The short name for an agent id, for text shown to people (an empty id is the default
    /// agent; the id itself when the agent is off).
    pub fn short_name<'a>(&'a self, id: &'a str) -> &'a str {
        self.resolve(Some(id)).map_or(id, |a| a.short_name())
    }

    /// The names of the agents for a sentence: "Claude Code", "A or B", "A, B or C", or "your
    /// coding agent" when none is enabled.
    pub fn names_or(&self) -> String {
        let names: Vec<&str> = self.0.iter().map(|a| a.name()).collect();
        match names.as_slice() {
            [] => "your coding agent".into(),
            [only] => (*only).into(),
            [init @ .., last] => format!("{} or {last}", init.join(", ")),
        }
    }

    /// A line of a session's prompt text as people should read it (see [`Agent::display_prompt`]).
    /// A session of an agent that is off gets the plain reading.
    pub fn display_prompt(&self, s: &Session, raw: &str) -> Option<String> {
        match self.of_session(s) {
            Some(a) => a.display_prompt(raw),
            None => plain_prompt(raw),
        }
    }

    /// The agent and the folder to run a session's commands with, or why eye will not: the agent is
    /// off, the folder is unknown or has control characters in its name (a command line is typed
    /// into a terminal), or the id could be read as an option or a path.
    pub fn runnable<'a>(&'a self, s: &'a Session) -> Result<(&'a AgentRef, &'a str), String> {
        let agent = self
            .of_session(s)
            .ok_or_else(|| format!("the agent of this session ({}) is not enabled", s.agent))?;
        let cwd = match s.cwd.as_deref() {
            None | Some("") => return Err("this session has no known folder".into()),
            Some(c) if c.chars().any(char::is_control) => {
                return Err("the folder of this session has control characters in its name; eye will not put it in a command".into());
            }
            Some(c) => c,
        };
        if !valid_session_id(&s.id) {
            return Err("the id of this session is not one eye will put in a command".into());
        }
        Ok((agent, cwd))
    }

    /// The `resume` line of a session: `cd '<folder>' && <agent> --resume <id>`. None when
    /// [`Agents::runnable`] says no.
    pub fn resume_line(&self, s: &Session) -> Option<String> {
        let (agent, cwd) = self.runnable(s).ok()?;
        Some(agent.resume(&s.id).shell_line(cwd))
    }

    /// The resume line with a first message for the agent: `cd '<folder>' && claude --resume <id>
    /// '<message>'`. The message is quoted like any other argument. None when
    /// [`Agents::runnable`] says no.
    pub fn resume_line_with(&self, s: &Session, message: &str) -> Option<String> {
        let (agent, cwd) = self.runnable(s).ok()?;
        let mut inv = agent.resume(&s.id);
        inv.args.push(message.to_string());
        Some(inv.shell_line(cwd))
    }

    /// Where every enabled agent keeps scratch files (see `Agent::scratch_roots`).
    pub fn scratch_roots(&self) -> Vec<PathBuf> {
        self.0.iter().flat_map(|a| a.scratch_roots()).collect()
    }

    /// The same for a fork (None too when the agent cannot fork).
    pub fn fork_line(&self, s: &Session) -> Option<String> {
        let (agent, cwd) = self.runnable(s).ok()?;
        Some(agent.fork(&s.id)?.shell_line(cwd))
    }
}

/// The agents the config turns on, in order. `[agents] enabled` not set means Claude Code; ids
/// nobody registered are left out (`eye doctor` names them).
pub fn enabled(cfg: &Config) -> Agents {
    Agents(
        cfg.enabled_agent_ids()
            .iter()
            .filter_map(|id| factory(id).map(|f| f(&cfg.agent_cfg(id))))
            .collect(),
    )
}

/// Every registered agent, enabled or not: uninstall must clean up after all of them.
pub fn known(cfg: &Config) -> Agents {
    Agents(
        registered_ids()
            .iter()
            .filter_map(|id| factory(id).map(|f| f(&cfg.agent_cfg(id))))
            .collect(),
    )
}

/// Ids in `[agents] enabled` that no adapter is registered for.
pub fn unknown_ids(cfg: &Config) -> Vec<String> {
    cfg.enabled_agent_ids()
        .into_iter()
        .filter(|id| factory(id).is_none())
        .collect()
}

/// The adapter for a hook call (`hook <Event> [--agent <id>]`); no id means Claude Code. A hook
/// needs no config: reading the payload does not depend on where the agent keeps its files.
pub fn for_hook(id: Option<&str>) -> Option<AgentRef> {
    let id = id.filter(|i| !i.is_empty()).unwrap_or(LEGACY_ID);
    factory(id).map(|f| f(&AgentCfg::default()))
}
