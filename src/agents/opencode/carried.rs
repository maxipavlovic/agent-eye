//! What OpenCode is set up to load before you type, from its config folder (`~/.config/opencode`):
//! `AGENTS.md`; the skills in `skill/` and `skills/`; and the servers in `opencode.json`. The
//! servers sit under `mcp.<name>` (1.x) or `mcp.servers.<name>` (2.x), the same shapes
//! `opencode debug config` prints (`lockdown::mcp_names`). A file with comments in it
//! (`opencode.jsonc`) is not read. A project's `AGENTS.md` is not read here.

use super::lockdown::mcp_names;
use crate::agents::{carried, Carried};
use std::path::Path;

/// The rows for OpenCode's config folder `dir`.
pub(super) fn read(dir: &Path) -> Vec<Carried> {
    let mut rows: Vec<Carried> = carried::instructions(&dir.join("AGENTS.md"), "global")
        .into_iter()
        .collect();
    rows.extend(carried::skills(&dir.join("skill"), "global"));
    rows.extend(carried::skills(&dir.join("skills"), "global"));
    let names = carried::read_text(&dir.join("opencode.json"))
        .and_then(|t| mcp_names(&t).ok())
        .unwrap_or_default();
    rows.extend(carried::servers(names, "config"));
    rows
}

#[cfg(test)]
mod tests;
