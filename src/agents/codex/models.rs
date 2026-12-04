//! The models Codex lists for its users, read from the cache its own CLI keeps
//! (`<codex home>/models_cache.json`): names only. A model Codex hides from its list (`visibility`
//! other than `list`) is a model it still runs, and it is left out here; it is offered only where
//! eye knows more about it (`decisions::models`).

use serde_json::Value;
use std::path::Path;

const CACHE: &str = "models_cache.json";

/// The slugs of the models the cache in `dir` lists, in the order Codex ranks them (`priority`,
/// else the order of the file). Nothing when the cache is missing or is not what this version
/// knows: the picker then offers the default alone.
pub fn listed(dir: &Path) -> Vec<String> {
    std::fs::read_to_string(dir.join(CACHE))
        .map(|t| parse(&t))
        .unwrap_or_default()
}

/// The slugs of the models marked `list` in the cache's text: its `models` array, or an array on
/// its own.
pub fn parse(text: &str) -> Vec<String> {
    let Ok(v) = serde_json::from_str::<Value>(text) else {
        return vec![];
    };
    let Some(models) = v.get("models").unwrap_or(&v).as_array() else {
        return vec![];
    };
    let mut listed: Vec<(i64, &str)> = models
        .iter()
        .filter(|m| m.get("visibility").and_then(Value::as_str) == Some("list"))
        .filter_map(|m| {
            let slug = m.get("slug")?.as_str()?;
            Some((
                m.get("priority")
                    .and_then(Value::as_i64)
                    .unwrap_or(i64::MAX),
                slug,
            ))
        })
        .collect();
    listed.sort_by_key(|(priority, _)| *priority);
    listed.into_iter().map(|(_, s)| s.to_string()).collect()
}

#[cfg(test)]
mod tests;
