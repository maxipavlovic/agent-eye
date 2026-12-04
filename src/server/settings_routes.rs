//! The settings the board's gear panel shows and changes: a whitelist of `config.toml` keys, each
//! with its type and what it may be. Everything else (folders, homes, prices, exclude lists, the
//! dangerous night switches) stays in `config.toml`; a key not listed here is a 400.

use super::api::{blocking, open_db, ApiError, ApiResult};
use super::{AppState, Shared};
use crate::agents::{self, origin};
use crate::config::{self, Config, PARALLEL_RANGE};
use crate::config_clock::BREAK_RANGE;
use crate::decisions;
use crate::night::clock;
use crate::platform::idle;
use crate::quiet::{self, Found};
use crate::util::now_ms;
use axum::extract::State;
use axum::Json;
use serde_json::{json, Map, Value};
use std::ops::RangeInclusive;

/// Every key the board may change, in the order the panel shows them.
const KEYS: &[&str] = &[
    "summary.enabled",
    "summary.model",
    "summary.agent",
    "board.quiet",
    "night.enabled",
    "night.window",
    "night.parallel",
    "night.isolation",
    "remind.notify",
    "agents.enabled",
    "clock.enabled",
    "clock.llm",
    "clock.hints",
    "clock.break_minutes",
    "clock.idle",
];

/// The longest model name accepted: they are short names such as `haiku` or `provider/model`.
const MODEL_MAX: usize = 64;

/// A whole number inside `range` as the text to put after `key =`, or what the key takes.
fn int_in(key: &str, v: &Value, range: &RangeInclusive<u32>) -> Result<String, String> {
    v.as_u64()
        .and_then(|n| u32::try_from(n).ok())
        .filter(|n| range.contains(n))
        .map(|n| n.to_string())
        .ok_or_else(|| {
            format!(
                "{key}: give a number from {} to {}",
                range.start(),
                range.end()
            )
        })
}

/// The ids and names of every agent eye knows, enabled or not.
fn known_agents(cfg: &Config) -> Vec<(String, String)> {
    agents::known(cfg)
        .iter()
        .map(|a| (a.id().to_string(), a.name().to_string()))
        .collect()
}

/// A list of words from a request, or what the key takes; a word listed twice is refused.
fn word_list(key: &str, v: &Value, what: &str) -> Result<Vec<String>, String> {
    let words: Vec<String> = v
        .as_array()
        .and_then(|a| a.iter().map(|w| w.as_str().map(String::from)).collect())
        .ok_or_else(|| format!("{key}: give {what}"))?;
    match words
        .iter()
        .enumerate()
        .find(|(n, w)| words[..*n].contains(w))
    {
        Some((_, w)) => Err(format!("{key}: '{w}' is listed twice")),
        None => Ok(words),
    }
}

/// One key as the panel gets it: its type, what it may be, and the value now. `restart` says the
/// daemon reads the key only when it starts. `summary.model` also names the agent that writes
/// summaries, its own default model and the names it takes, so the board can offer them.
/// `board.quiet` offers the program origins `found` on this machine, with their counts.
fn describe(cfg: &Config, key: &str, found: &[Found]) -> Value {
    match key {
        "summary.enabled" => json!({"type": "bool", "value": cfg.summary.enabled, "restart": true}),
        "summary.model" => {
            let enabled = agents::enabled(cfg);
            let agent = enabled.summary_agent(cfg);
            let (on, text) = decisions::models::line(cfg, &enabled);
            json!({
                "type": "text", "max": MODEL_MAX, "value": cfg.summary.model, "restart": true,
                "agent": agent.map(|a| a.name()),
                "default": agent.map_or("", |a| a.default_summary_model()),
                "choices": agent.map(|a| agents::summary_choices(a.as_ref())).unwrap_or_default(),
                "options": decisions::models::picks(cfg, &enabled).iter().map(decisions::models::Pick::to_json).collect::<Vec<_>>(),
                "decisions": {"on": on, "text": text},
            })
        }
        "summary.agent" => {
            json!({"type": "text", "max": MODEL_MAX, "value": cfg.summary.agent, "restart": true})
        }
        "board.quiet" => {
            let choices: Vec<Value> = found
                .iter()
                .map(|f| {
                    json!({
                        "id": f.origin, "name": origin::chip(f.origin), "about": origin::started_by(f.origin),
                        "sessions": f.sessions, "needs_you": f.needs_you,
                    })
                })
                .collect();
            json!({"type": "origins", "choices": choices, "value": cfg.board.quiet})
        }
        "night.enabled" => json!({"type": "bool", "value": cfg.night.enabled}),
        "night.window" => {
            let w = clock::Window::parse(&cfg.night.window).unwrap_or_default();
            json!({"type": "window", "value": w.text()})
        }
        "night.parallel" => {
            json!({"type": "int", "min": PARALLEL_RANGE.start(), "max": PARALLEL_RANGE.end(), "value": cfg.night.parallel})
        }
        "night.isolation" => {
            json!({"type": "choice", "choices": ["worktree", "copy"], "value": cfg.night.isolation})
        }
        "remind.notify" => json!({"type": "bool", "value": cfg.remind.notify}),
        // the daemon's scan records turns by the setting it started with
        "clock.enabled" => json!({"type": "bool", "value": cfg.clock.enabled, "restart": true}),
        "clock.llm" => {
            json!({"type": "bool", "value": cfg.clock.llm.unwrap_or(cfg.summary.enabled)})
        }
        "clock.hints" => json!({"type": "bool", "value": cfg.clock.hints}),
        "clock.break_minutes" => {
            json!({"type": "int", "min": BREAK_RANGE.start(), "max": BREAK_RANGE.end(), "value": cfg.clock.break_minutes})
        }
        "clock.idle" => json!({
            "type": "bool", "value": cfg.clock.idle,
            "available": idle::idle_ms(&idle::RealSys).is_some(),
        }),
        "agents.enabled" => {
            let choices: Vec<Value> = known_agents(cfg)
                .into_iter()
                .map(|(id, name)| json!({"id": id, "name": name}))
                .collect();
            json!({"type": "agents", "choices": choices, "value": cfg.enabled_agent_ids(), "restart": true})
        }
        _ => unreachable!("{key} is in KEYS without being described"),
    }
}

fn all(cfg: &Config, found: &[Found]) -> Value {
    let map: Map<String, Value> = KEYS
        .iter()
        .map(|k| (k.to_string(), describe(cfg, k, found)))
        .collect();
    json!({"settings": map})
}

/// Every setting as the file says now (read again, so a change made elsewhere shows at once), with
/// the program origins this machine has.
fn settings_now(st: &AppState) -> Result<Value, ApiError> {
    let cfg = st.fresh_cfg();
    let found = quiet::found(&open_db(st)?, &cfg, now_ms())?;
    Ok(all(&cfg, &found))
}

/// A value from a request as the text to put after `key =` in the file, or why it is refused.
fn toml_value(cfg: &Config, key: &str, v: &Value) -> Result<String, String> {
    let want = |what: &str| format!("{key}: give {what}");
    match key {
        "summary.enabled" | "night.enabled" | "remind.notify" | "clock.enabled" | "clock.llm"
        | "clock.hints" | "clock.idle" => v
            .as_bool()
            .map(|b| b.to_string())
            .ok_or_else(|| want("true or false")),
        "summary.model" => {
            let m = v.as_str().ok_or_else(|| want("a model name"))?.trim();
            // an empty name is the agent's own default
            if !m.is_empty() && !decisions::models::plain_name(m) {
                return Err(format!(
                    "{key}: a model name is up to {MODEL_MAX} letters, digits and . _ : / @ -"
                ));
            }
            Ok(format!("{m:?}"))
        }
        "summary.agent" => {
            let id = v.as_str().ok_or_else(|| want("an agent id"))?.trim();
            // an empty id is the first agent that is followed
            if !id.is_empty() && !known_agents(cfg).iter().any(|(k, _)| k == id) {
                return Err(format!("{key}: '{id}' is not an agent eye knows"));
            }
            Ok(format!("{id:?}"))
        }
        "night.window" => {
            let w = clock::Window::parse(
                v.as_str()
                    .ok_or_else(|| want("a window like 01:00-07:00"))?,
            )?;
            Ok(format!("{:?}", w.text()))
        }
        "night.parallel" => int_in(key, v, &PARALLEL_RANGE),
        "clock.break_minutes" => int_in(key, v, &BREAK_RANGE),
        "night.isolation" => match v.as_str() {
            Some(m @ ("worktree" | "copy")) => Ok(format!("{m:?}")),
            _ => Err(want("worktree or copy")),
        },
        "agents.enabled" => {
            let known = known_agents(cfg);
            let ids = word_list(key, v, "a list of agent ids")?;
            if let Some(id) = ids.iter().find(|id| !known.iter().any(|(k, _)| k == *id)) {
                return Err(format!("{key}: '{id}' is not an agent eye knows"));
            }
            Ok(config::toml_list(&ids))
        }
        "board.quiet" => {
            let words = word_list(key, v, "a list of origins")?;
            let origins = quiet::canonical(&words).map_err(|e| format!("{key}: {e}"))?;
            Ok(config::toml_list(&origins))
        }
        _ => unreachable!("{key} is in KEYS without being checked"),
    }
}

pub(super) async fn api_settings(State(st): State<Shared>) -> ApiResult {
    blocking(move || Ok(Json(settings_now(&st)?))).await
}

/// Writes the given keys into `config.toml` in one go, keeping its comments and other keys. Every
/// value is checked first: one bad key or value is a 400 and nothing is written.
pub(super) async fn api_settings_set(State(st): State<Shared>, Json(b): Json<Value>) -> ApiResult {
    let given = b
        .as_object()
        .filter(|o| !o.is_empty())
        .ok_or_else(|| ApiError::bad("send an object with the settings to change"))?;
    let cfg = st.fresh_cfg();
    let mut edits = Vec::new();
    for (key, v) in given {
        let key = KEYS
            .iter()
            .find(|k| **k == key)
            .ok_or_else(|| ApiError::bad(format!("{key}: not a setting the board changes")))?;
        let (table, name) = key.split_once('.').unwrap_or_default();
        edits.push((
            table,
            name,
            toml_value(&cfg, key, v).map_err(ApiError::bad)?,
        ));
    }
    let tables: Vec<String> = edits.iter().map(|(t, _, _)| format!("[{t}]")).collect();
    let keys: Vec<(&str, &str, String)> = edits
        .into_iter()
        .zip(&tables)
        .map(|((_, k, v), t)| (t.as_str(), k, v))
        .collect();
    st.paths
        .ensure_home()
        .and_then(|()| config::write_keys(&st.paths.config_path(), &keys))
        .map_err(|e| {
            // a file that does not parse or a lock held elsewhere is for the user to fix; a
            // disk that cannot be written is the server's trouble
            if e.chain().any(|c| c.is::<std::io::Error>()) {
                ApiError::from(e.context("saving settings"))
            } else {
                ApiError::bad(format!("saving settings: {e:#}"))
            }
        })?;
    blocking(move || Ok(Json(settings_now(&st)?))).await
}

#[cfg(test)]
mod tests;
