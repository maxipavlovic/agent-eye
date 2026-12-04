//! Codex rollouts: one JSON object per line, `{"timestamp", "type", "payload"}`, in two dialects.
//! A legacy rollout writes what the user and the agent said as `event_msg` lines (`user_message`,
//! `agent_message`); a paginated one writes them as `event_msg` `item_completed` lines holding a
//! typed item. Both carry the model's own history as `response_item` lines, which holds injected
//! context (`AGENTS.md`, the environment) next to the real tool calls, so prompts are only taken
//! from the first kind of line.
//!
//! A paginated rollout (every line has an `ordinal`) records each tool call twice: as the model's
//! raw `response_item` and as an `item_completed` item (`CommandExecution`, `FileChange`, ...) that
//! holds the command, its output and exit code, or the files changed. Tools run through Codex's
//! code mode there, so the raw call is a JavaScript program. The items are what is read, and the
//! raw calls of such a file are skipped; a legacy rollout has only the raw calls.
//! [`event::decode`] reads a line in either dialect; [`reader::Reader`] turns the lines of a file
//! into a [`crate::agents::Delta`].

mod event;
mod patch;
mod reader;

#[cfg(test)]
pub use event::decode;
pub use event::{
    argv_script, exit_code, origin_of_meta, read_line, Event, Tool, Usage, PATCH_START,
};
pub use patch::patch_files;
pub use reader::{last_total, parse_file};

#[cfg(test)]
mod tests;
