//! What agy is set up to load before you type, from its global folders: `~/.gemini/GEMINI.md`;
//! the skills in `~/.gemini/config/skills/` and the ones that ship with it
//! (`antigravity-cli/builtin/skills/`); and the servers in `config/mcp_config.json` and
//! `antigravity/mcp_config.json` (`{"mcpServers": {"<name>": {...}}}`). A project's `GEMINI.md`
//! is not read here.

use crate::agents::{carried, Carried};
use std::path::Path;

/// The rows for agy's folder `dir` (`~/.gemini/antigravity-cli`) and the `~/.gemini` beside it.
pub(super) fn read(dir: &Path) -> Vec<Carried> {
    let Some(gemini) = dir.parent() else {
        return vec![];
    };
    let mut rows: Vec<Carried> = carried::instructions(&gemini.join("GEMINI.md"), "global")
        .into_iter()
        .collect();
    rows.extend(carried::skills(&gemini.join("config/skills"), "global"));
    rows.extend(carried::skills(&dir.join("builtin/skills"), "built-in"));
    let names = ["config/mcp_config.json", "antigravity/mcp_config.json"]
        .into_iter()
        .flat_map(|f| carried::json_servers(&gemini.join(f), "mcpServers"));
    rows.extend(carried::servers(names, "config"));
    rows
}

#[cfg(test)]
mod tests;
