//! What decides how Claude Code reaches a model, read from your own `settings.json`. A summary call
//! loads none of your settings (`--setting-sources`, see `headless`), which would also drop the
//! setup of a Bedrock or Vertex account, a gateway (`ANTHROPIC_BASE_URL`) or a key helper, and the
//! call would fail. So these are carried over, and nothing else: no hook, permission, model, plugin
//! or status line.
//!
//! - `env` goes into the child's environment and never onto the command line, where `ps` shows
//!   it and its values can be keys. It wins over the environment eye runs in, as in Claude Code.
//! - The helpers that fetch or refresh credentials go into the call's `--settings`, next to eye's
//!   own keys, which always win.
//!
//! A missing file, or one eye cannot read, carries nothing and is no error. Values are never
//! logged or printed.

use serde_json::{json, Map, Value};
use std::ffi::OsString;
use std::fmt;
use std::path::{Path, PathBuf};

/// The settings that name a command to run for authentication, as the settings schema of Claude
/// Code 2.1.311 lists them.
const HELPERS: [&str; 5] = [
    "apiKeyHelper",
    "proxyAuthHelper",
    "awsCredentialExport",
    "awsAuthRefresh",
    "gcpAuthRefresh",
];

/// Where a call reads your user settings: `CLAUDE_CONFIG_DIR` when it is set, since that is where
/// the child looks, else the folder eye keeps Claude Code's files in (`own`).
pub(super) fn settings_dir(config_dir: Option<OsString>, own: &Path) -> PathBuf {
    config_dir
        .filter(|d| !d.is_empty())
        .map_or_else(|| own.to_path_buf(), PathBuf::from)
}

#[derive(Default)]
pub(super) struct Reach {
    /// The `env` entries, for the child's environment.
    pub env: Vec<(String, String)>,
    /// The auth helpers, for `--settings`.
    helpers: Map<String, Value>,
}

/// Names only: the values may be keys.
impl fmt::Debug for Reach {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let names: Vec<&String> = self.env.iter().map(|(k, _)| k).collect();
        f.debug_struct("Reach")
            .field("env", &names)
            .field("helpers", &self.helpers.keys().collect::<Vec<_>>())
            .finish()
    }
}

impl Reach {
    /// What `settings.json` under `dir` carries. A value of another type than the one the setting
    /// has is left out.
    pub fn read(dir: &Path) -> Reach {
        let Some(Value::Object(settings)) = std::fs::read(dir.join("settings.json"))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
        else {
            return Reach::default();
        };
        let env = settings
            .get("env")
            .and_then(Value::as_object)
            .into_iter()
            .flatten()
            .filter_map(|(k, v)| {
                let value = match v {
                    Value::String(s) => s.clone(),
                    Value::Number(n) => n.to_string(),
                    Value::Bool(b) => b.to_string(),
                    _ => return None,
                };
                let name_ok = !k.is_empty() && !k.contains(['=', '\0']);
                (name_ok && !value.contains('\0')).then(|| (k.clone(), value))
            })
            .collect();
        let helpers = HELPERS
            .iter()
            .filter_map(|k| Some((k.to_string(), settings.get(*k)?.as_str()?.to_string())))
            .map(|(k, v)| (k, Value::String(v)))
            .collect();
        Reach { env, helpers }
    }

    /// The `--settings` JSON of a call: the helpers, and eye's own keys over them.
    pub fn settings_json(&self) -> String {
        let mut settings = self.helpers.clone();
        settings.insert("disableAllHooks".into(), json!(true));
        settings.insert("autoMemoryEnabled".into(), json!(false));
        Value::Object(settings).to_string()
    }

    #[cfg(test)]
    pub fn is_empty(&self) -> bool {
        self.env.is_empty() && self.helpers.is_empty()
    }
}

#[cfg(test)]
mod tests;
