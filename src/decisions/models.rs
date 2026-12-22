//! Which model reads sessions for decisions, and what the settings gear says about each choice.
//!
//! One choice serves summaries, the corrections check and this pass (`[summary] agent` and
//! `model`). The pass is more demanding than the others: it reads a whole conversation and must get
//! most of what it lists right. So it runs only with a pair that was checked and passed
//! (`PASSED`); every other pair writes summaries and nothing more. The default is the agent's cheap
//! model, so the pass is off until the user picks a pair that passed.

use crate::agents::{self, Agent, AgentRef, Agents, Effort};
use crate::config::Config;
use crate::summarize::summary_model;
use serde_json::{json, Value};

/// A pair that passed the decisions check, with the effort it was checked at.
pub struct Passed {
    pub agent: &'static str,
    pub model: &'static str,
    pub effort: Effort,
}

/// The pairs that may read sessions for decisions. The bar was fixed before the check: 90% of the
/// decisions and 80% of the open questions listed are right, judged by a stronger model that reads
/// the whole session under the user's six rules (`docs/decisions.md`).
pub const PASSED: &[Passed] = &[
    // Sonnet read 60 sessions whole: 96% of decisions and 95% of open questions right; in two
    // parts, the shape of a nightly pass, 96% and 91%. Claude Code has no effort setting here.
    Passed {
        agent: "claude",
        model: "sonnet",
        effort: Effort::Medium,
    },
    // Terra at medium effort read 26 of the 60 sessions (89.96% and 89%), then 34 more drawn the
    // same way (88.8% and 87%): 89.5% and 88% in all, half a point under the decisions bar, nearly
    // all of it items listed that are not decisions. The user accepted it on 29 Nov and 22 Dec 2026.
    Passed {
        agent: "codex",
        model: "gpt-5.6-terra",
        effort: Effort::Medium,
    },
];

/// Pairs checked and found too weak, which read "decisions need a stronger model".
const TOO_WEAK: &[(&str, &str)] = &[
    // Haiku read the whole sessions: 83% of decisions and 79% of open questions right, under both bars.
    ("claude", "haiku"),
    // Luna at low effort: 73% and 74% on the 26 sessions it read.
    ("codex", "gpt-6-luna"),
];

/// What the choice of one pair covers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Covers {
    /// Summaries can be written with it at all.
    pub usable: bool,
    /// The decisions pass runs with it.
    pub decisions: bool,
    /// The line the gear shows for it.
    pub line: String,
}

/// What a pair covers, in the words the gear shows.
pub fn covers(agent: &dyn Agent, model: &str) -> Covers {
    let said = |usable, decisions, line: String| Covers {
        usable,
        decisions,
        line,
    };
    if !agents::may_summarize(agent) {
        return said(
            false,
            false,
            format!(
                "not used: {}'s locked-down run has not been checked, so eye sends it nothing",
                agent.name()
            ),
        );
    }
    if !agent.judging_locked_down() {
        return said(
            true,
            false,
            format!(
                "summaries only: {}'s locked-down run has not been checked for reading sessions",
                agent.name()
            ),
        );
    }
    if passed(agent.id(), model).is_some() {
        return said(true, true, "summaries and decisions".into());
    }
    let weak = TOO_WEAK.contains(&(agent.id(), model));
    said(
        true,
        false,
        if weak {
            "summaries only: decisions need a stronger model".into()
        } else {
            "summaries only: decisions not checked with this model yet".into()
        },
    )
}

/// The pair that passed, if this is one.
pub fn passed(agent: &str, model: &str) -> Option<&'static Passed> {
    PASSED.iter().find(|p| p.agent == agent && p.model == model)
}

/// What the pass runs with.
#[derive(Debug)]
pub struct Run {
    pub agent: AgentRef,
    pub model: String,
    pub effort: Effort,
}

/// The agent and model that read sessions for decisions, or why the pass is off: summaries are off,
/// no agent may be asked, or the pair is not one that passed. An answer of the last kind is the
/// usual one: it is what the defaults give.
pub fn gate(cfg: &Config, agents: &Agents) -> Result<Run, String> {
    if !cfg.summary.enabled {
        return Err("summaries are off ([summary] enabled), and this pass follows them".into());
    }
    let Some(agent) = agents.summary_agent(cfg) else {
        return Err("no enabled agent writes summaries".into());
    };
    let model = summary_model(cfg, agent.as_ref());
    let covers = covers(agent.as_ref(), &model);
    match passed(agent.id(), &model) {
        Some(p) if covers.decisions => Ok(Run {
            agent: agent.clone(),
            model,
            effort: p.effort,
        }),
        _ => Err(format!(
            "{} · {model} is not a pair that reads sessions for decisions ({})",
            agent.name(),
            covers.line
        )),
    }
}

/// Will the nightly round read sessions for decisions with the settings in `cfg`?
pub fn wanted(cfg: &Config) -> bool {
    gate(cfg, &agents::enabled(cfg)).is_ok()
}

/// One choice of the gear: an agent and a model.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pick {
    pub agent: String,
    pub agent_name: String,
    /// The model's name.
    pub model: String,
    /// What `[summary] model` is set to for it: empty for the agent's own default.
    pub value: String,
    pub default: bool,
    pub selected: bool,
    pub covers: Covers,
}

impl Pick {
    /// `Claude Code · sonnet`; `Claude Code · default` for an agent that names no model.
    pub fn label(&self) -> String {
        let model = if self.model.is_empty() {
            "default"
        } else {
            &self.model
        };
        format!("{} · {model}", self.agent_name)
    }

    pub fn to_json(&self) -> Value {
        json!({
            "agent": self.agent, "agent_name": self.agent_name, "model": self.model,
            "value": self.value, "label": self.label(), "default": self.default,
            "selected": self.selected, "usable": self.covers.usable,
            "decisions": self.covers.decisions, "covers": self.covers.line,
        })
    }
}

/// The longest model name the settings take, and the most names of one agent's own list offered.
const NAME_MAX: usize = 64;
const LISTED_MAX: usize = 40;

/// Is this a name `[summary] model` takes?
pub fn plain_name(m: &str) -> bool {
    !m.is_empty()
        && m.len() <= NAME_MAX
        && m.chars()
            .all(|c| c.is_ascii_alphanumeric() || "._:/@-".contains(c))
}

/// The models the gear offers for an agent: its default, the names it takes, the names it lists
/// itself (best-effort), then the pairs that passed that the others left out, each once.
fn names(agent: &dyn Agent) -> Vec<String> {
    let mut out: Vec<String> = agents::summary_choices(agent)
        .into_iter()
        .map(String::from)
        .collect();
    let listed = agent
        .listed_models()
        .into_iter()
        .filter(|m| plain_name(m))
        .take(LISTED_MAX);
    let known = PASSED
        .iter()
        .filter(|p| p.agent == agent.id())
        .map(|p| p.model.to_string());
    for m in listed.chain(known) {
        if !out.contains(&m) {
            out.push(m);
        }
    }
    out
}

/// The choices of the gear: every pair of every followed agent, the agent's default first, and the
/// pair in use when it is none of those. An agent that cannot be asked at all is there too, with
/// the reason, and cannot be picked.
pub fn picks(cfg: &Config, agents: &Agents) -> Vec<Pick> {
    let current = agents.summary_agent(cfg);
    let in_use = current.map(|a| (a.id(), summary_model(cfg, a.as_ref())));
    let mut out: Vec<Pick> = vec![];
    for agent in agents.iter() {
        let default = agent.default_summary_model();
        let mut models = names(agent.as_ref());
        if models.is_empty() {
            // an agent that names no model still has the one its CLI picks
            models.push(String::new());
        }
        for model in models {
            let is_default = model == default;
            let selected = in_use
                .as_ref()
                .is_some_and(|(id, m)| *id == agent.id() && *m == model);
            out.push(Pick {
                agent: agent.id().to_string(),
                agent_name: agent.name().to_string(),
                covers: covers(agent.as_ref(), &model),
                value: if is_default {
                    String::new()
                } else {
                    model.clone()
                },
                model,
                default: is_default,
                selected,
            });
        }
    }
    if let (Some(a), Some((_, model))) = (current, in_use) {
        if !out.iter().any(|p| p.selected) && !model.is_empty() {
            out.push(Pick {
                agent: a.id().to_string(),
                agent_name: a.name().to_string(),
                covers: covers(a.as_ref(), &model),
                value: model.clone(),
                model,
                default: false,
                selected: true,
            });
        }
    }
    out
}

/// The gear's line about the pass: on, or why it is off.
pub fn line(cfg: &Config, agents: &Agents) -> (bool, String) {
    match gate(cfg, agents) {
        Ok(_) => (
            true,
            "On: eye reads whole sessions overnight for the decisions and the questions still open."
                .into(),
        ),
        Err(why) => (false, format!("Off: {why}.")),
    }
}

#[cfg(test)]
mod tests;
