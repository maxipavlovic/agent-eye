//! What OpenCode is set up to load before you type, from its config folder (`~/.config/opencode`):
//! `AGENTS.md`; the skills in `skill/` and `skills/`; and the servers in `opencode.json` that are
//! not switched off (`"enabled": false`). The servers sit under `mcp.<name>` (1.x) or
//! `mcp.servers.<name>` (2.x), the shapes `opencode debug config` prints. A file with comments in
//! it (`opencode.jsonc`) is not read. A project's `AGENTS.md` is not read here.

use crate::agents::{carried, Carried};
use serde_json::Value;
use std::path::Path;

/// The rows for OpenCode's config folder `dir`.
pub(super) fn read(dir: &Path) -> Vec<Carried> {
    let mut rows: Vec<Carried> = carried::instructions(&dir.join("AGENTS.md"), "global")
        .into_iter()
        .collect();
    rows.extend(carried::skills(&dir.join("skill"), "global"));
    rows.extend(carried::skills(&dir.join("skills"), "global"));
    rows.extend(carried::servers(server_names(dir), "config"));
    rows
}

/// The names of the MCP servers set up in the `opencode.json` of the folder `dir` that are not
/// switched off: names only, read as data. The one reader of them, for what OpenCode carries and
/// for naming the MCP calls of a session after their server (`calls.rs`).
pub(super) fn server_names(dir: &Path) -> Vec<String> {
    carried::read_text(&dir.join("opencode.json"))
        .and_then(|t| serde_json::from_str::<Value>(&t).ok())
        .and_then(|v| v.get("mcp").cloned())
        .as_ref()
        .map(|m| m.get("servers").unwrap_or(m))
        .map(carried::json_server_names)
        .unwrap_or_default()
}

#[cfg(test)]
mod tests;
