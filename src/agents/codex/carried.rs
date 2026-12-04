//! What Codex is set up to load before you type, from `~/.codex`: `AGENTS.override.md`, else
//! `AGENTS.md`; the skills in `skills/` (and Codex's own in `skills/.system/`); and the servers
//! in `config.toml`'s `[mcp_servers.<name>]` tables. A project's `AGENTS.md` is not read here: the
//! folders a session ran in are not this method's to walk.

use crate::agents::{carried, Carried};
use std::path::Path;

/// The rows for the Codex folder `dir`.
pub(super) fn read(dir: &Path) -> Vec<Carried> {
    let file = ["AGENTS.override.md", "AGENTS.md"]
        .into_iter()
        .map(|n| dir.join(n))
        .find(|p| p.is_file());
    let mut rows: Vec<Carried> = file
        .and_then(|p| carried::instructions(&p, "global"))
        .into_iter()
        .collect();
    rows.extend(carried::skills(&dir.join("skills"), "global"));
    rows.extend(carried::skills(&dir.join("skills/.system"), "built-in"));
    rows.extend(carried::servers(
        carried::toml_servers(&dir.join("config.toml"), "mcp_servers"),
        "config",
    ));
    rows
}

#[cfg(test)]
mod tests;
