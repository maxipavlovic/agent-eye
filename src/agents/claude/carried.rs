//! What Claude Code is set up to load before you type, from `~/.claude`: the global `CLAUDE.md`
//! with the files it imports, and the skills in `skills/`. The servers and skills a session really
//! loaded, with plugins and projects, are in its transcript (`context.rs`); what is here is what the
//! files say now. A project's `CLAUDE.md` is not read from the folder: the transcript lists it.

use crate::agents::{carried, Carried};
use std::path::Path;

/// The rows for the Claude Code folder `dir`.
pub(super) fn read(dir: &Path) -> Vec<Carried> {
    let mut rows = carried::instructions_with_imports(&dir.join("CLAUDE.md"), "global");
    rows.extend(carried::skills(&dir.join("skills"), "global"));
    rows
}

#[cfg(test)]
mod tests;
