//! What the agents' tool calls say about how they work: how many calls, to which tool, and how
//! each one ended. An adapter pairs every call with its result and reports it as a [`ToolCall`]
//! (`Agent::tool_calls`, and `Delta::tool_calls` while a session is read as it grows). The core
//! adds them into local days per tool; it keeps names only, never arguments.

pub mod backfill;
pub mod carried;
pub mod context;
pub mod programs;
pub mod recount;
pub mod report;
pub mod store;
#[cfg(test)]
pub mod testing;

use serde::{Deserialize, Serialize};

/// What a tool name that is not a name is kept as.
pub const NO_NAME: &str = "(unknown)";

/// Is this a name worth keeping: no path separator and no control character? The one rule for the
/// names the tables keep (a tool's, an MCP server's, a skill's), so that "names only" holds by
/// construction and not by luck. A model can call a tool anything, and a path or a line of text is
/// not a name.
pub fn is_name(name: &str) -> bool {
    !name.contains(['/', '\\']) && !name.chars().any(char::is_control)
}

/// How one tool call ended. The wording is the same for every agent; how an agent's own records
/// map to it is in `docs/agents.md`. An agent that cannot see an outcome never reports it, which is
/// not the same as zero.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ToolOutcome {
    /// It ran and nothing said it failed.
    Ok,
    /// It ran and failed: a non-zero exit, an error result.
    Error,
    /// It was refused before it ran, by the agent's permission checker (auto mode), a rule or a
    /// hook. Nobody was asked.
    Blocked,
    /// You said no and the agent carried on.
    Declined,
    /// You stopped it at the prompt: the refusal was followed by the agent's interrupt notice.
    Interrupted,
    /// The model called a tool that does not exist.
    Unknown,
}

impl ToolOutcome {
    /// Every outcome, in the order the reports list them.
    pub const ALL: [ToolOutcome; 6] = [
        ToolOutcome::Ok,
        ToolOutcome::Error,
        ToolOutcome::Blocked,
        ToolOutcome::Declined,
        ToolOutcome::Interrupted,
        ToolOutcome::Unknown,
    ];

    /// The word the reports and the API use.
    pub fn as_str(self) -> &'static str {
        match self {
            ToolOutcome::Ok => "ok",
            ToolOutcome::Error => "error",
            ToolOutcome::Blocked => "blocked",
            ToolOutcome::Declined => "declined",
            ToolOutcome::Interrupted => "interrupted",
            ToolOutcome::Unknown => "unknown",
        }
    }
}

/// One tool call that has its result: when it was made (Unix ms), which tool, how it ended, and
/// what it ran. A call that has no result yet is not reported: the adapter carries it to the next
/// read, so a call is counted once.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ToolCall {
    pub ts: i64,
    /// The tool's name as the agent writes it (`Bash`, `mcp__<server>__<tool>`).
    pub tool: String,
    pub outcome: ToolOutcome,
    /// The bare names of the programs a shell tool ran, each once per call (arguments are never
    /// kept). Empty for a tool that is not a shell.
    pub programs: Vec<String>,
    /// The ones of `programs` that started a command, and did not only come after a pipe.
    pub starts: Vec<String>,
    /// The size of the result in bytes: what the call put back into the context.
    pub out_bytes: i64,
    /// The transcript ends on the refusal of this call, so a whole read counts it as `declined`
    /// for now: the message that would say you interrupted it is not written yet. The store counts
    /// it and remembers it; the read that goes on reports the same call again with its outcome,
    /// and `store::add` moves it there instead of counting it twice. False for every other call.
    pub provisional: bool,
}
