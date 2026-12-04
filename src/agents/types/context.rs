//! What a session loaded into its context, and what an agent is set up to load.

/// What a session loaded before its first prompt, as a transcript lists it, and the skills it ran.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ContextKind {
    /// An MCP server and the tool names it brought.
    Server,
    /// The instructions an MCP server gave the agent.
    ServerNotes,
    /// A skill the agent listed.
    Skill,
    /// A skill or slash command the session ran, by name: `items` counts the times. Whether it
    /// names a listed skill is for the report to say, since the listing may be in another read.
    SkillUsed,
    /// The instructions the session started with (the agent's own and the project's).
    Instructions,
    /// The agent's built-in tools.
    Builtin,
}

impl ContextKind {
    /// The word stored in `context_seen`.
    pub fn as_str(self) -> &'static str {
        match self {
            ContextKind::Server => "server",
            ContextKind::ServerNotes => "server_notes",
            ContextKind::Skill => "skill",
            ContextKind::SkillUsed => "skill_used",
            ContextKind::Instructions => "instructions",
            ContextKind::Builtin => "builtin",
        }
    }
}

/// One thing a session carried into its context, by name: a server, a skill, an instructions file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ContextItem {
    pub kind: ContextKind,
    /// A name only (`HiBob`, `eye`); never a path or a command line.
    pub name: String,
    /// How many tool names it brought: 1 for what has no parts.
    pub items: i64,
    /// The characters the model sees of it.
    pub chars: i64,
}

impl ContextItem {
    /// Take in another sighting of the same thing, in the same session. A thing listed again (after
    /// a resume or a compaction) is as big as its biggest listing; a skill that was run adds up.
    /// The core adds a read that goes on from the last one with the same rule, so a whole read and
    /// a read in parts agree.
    pub fn merge(&mut self, other: &ContextItem) {
        if self.kind == ContextKind::SkillUsed {
            self.items += other.items;
        } else {
            self.items = self.items.max(other.items);
        }
        self.chars = self.chars.max(other.chars);
    }
}

/// What an agent loads into a session, as its settings and files say now.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum CarriedKind {
    Instructions,
    Memory,
    Mcp,
    Skill,
}

impl CarriedKind {
    /// The word the API uses.
    pub fn as_str(self) -> &'static str {
        match self {
            CarriedKind::Instructions => "instructions",
            CarriedKind::Memory => "memory",
            CarriedKind::Mcp => "mcp",
            CarriedKind::Skill => "skill",
        }
    }
}

/// One thing the agent is set up to load before you type.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Carried {
    pub kind: CarriedKind,
    /// A name only, as in [`ContextItem`].
    pub name: String,
    /// Where it comes from: `global`, `project`, `plugin`, `connector` or `config`.
    pub from: String,
    /// Its size in characters when the text is there to count; None when eye cannot see it (an
    /// MCP server's tool schemas), which is not the same as zero.
    pub chars: Option<i64>,
}
