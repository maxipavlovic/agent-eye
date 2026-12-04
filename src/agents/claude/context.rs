//! What a Claude Code session carried into its context, for `context_seen`, read from records the
//! transcript holds. They are undocumented internals of Claude Code (`docs/agents.md`), so every
//! field is read defensively, and a transcript without them says nothing, which is "not reported".
//!
//! - `deferred_tools_delta` lists the tool names added to the session (`addedLines`, one line per
//!   name: what the model reads). An MCP tool is `mcp__<server>__<tool>`; the names of one server
//!   are one item.
//! - `mcp_instructions_delta` carries each server's instructions as a block.
//! - `skill_listing` is the skill list, one `- name: description` line per skill. Its `names` are
//!   missing in older versions, then the lines give them.
//! - `instructions` lists the instruction files loaded (`type` `User` or `Project`; `AutoMem`, the
//!   memory index, is the memory report's).
//!
//! Skills that were run come from `Skill` tool calls and from slash commands (`<command-name>`);
//! whether a name is a skill is for the report to say, with the listing.
//!
//! A thing listed more than once (a resume or a compaction lists it again) counts as its biggest
//! listing (`ContextItem::merge`), so a read in parts gives what a whole read gives.

use crate::agents::append_only::for_each_line;
use crate::agents::{ContextItem, ContextKind};
use crate::util::head_chars;
use anyhow::Result;
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::Path;

/// The longest name kept: a user can call a command anything.
const MAX_NAME: usize = 120;

/// Collects what the lines it is shown say, in file order.
pub(super) struct ContextReader {
    /// The lines are a sub-agent's: only the skills it ran count, and every side chain does.
    sub: bool,
    items: BTreeMap<(ContextKind, String), ContextItem>,
}

impl ContextReader {
    pub(super) fn new(sub: bool) -> ContextReader {
        ContextReader {
            sub,
            items: BTreeMap::new(),
        }
    }

    /// Could this line hold anything? A cheap look before the line is parsed.
    pub(super) fn wants(&self, line: &[u8]) -> bool {
        let has = |needle: &[u8]| line.windows(needle.len()).any(|w| w == needle);
        has(b"\"Skill\"")
            || (!self.sub
                && (has(b"<command-name>")
                    || (has(b"\"type\":\"attachment\"")
                        && (has(b"skill_listing")
                            || has(b"deferred_tools_delta")
                            || has(b"mcp_instructions_delta")
                            || has(b"\"type\":\"instructions\"")))))
    }

    /// Take one transcript line of type `ty`.
    pub(super) fn line(&mut self, v: &Value, ty: &str) {
        // a session's own transcript leaves its side chains to the sub-agents' files, which count
        // them
        if !self.sub && v.get("isSidechain").and_then(Value::as_bool) == Some(true) {
            return;
        }
        match ty {
            "attachment" if !self.sub => self.attachment(v.get("attachment")),
            "assistant" => self.assistant(v),
            "user" if !self.sub => self.user(v),
            _ => {}
        }
    }

    fn put(&mut self, kind: ContextKind, name: &str, items: i64, chars: i64) {
        // names only: nothing a model or a user typed that reads as a path
        if name.contains(['/', '\\']) || name.chars().any(char::is_control) {
            return;
        }
        let name = head_chars(name, MAX_NAME);
        let item = ContextItem {
            kind,
            name: name.clone(),
            items,
            chars,
        };
        match self.items.get_mut(&(kind, name.clone())) {
            Some(old) => old.merge(&item),
            None => {
                self.items.insert((kind, name), item);
            }
        }
    }

    fn attachment(&mut self, a: Option<&Value>) {
        let Some(a) = a else {
            return;
        };
        match a.get("type").and_then(Value::as_str) {
            Some("deferred_tools_delta") => self.tools(a),
            Some("mcp_instructions_delta") => self.notes(a),
            Some("skill_listing") => self.skills(a),
            Some("instructions") => self.instructions(a),
            _ => {}
        }
    }

    /// The tool names of each MCP server in one record: how many, and the characters of the lines
    /// that told the model about them.
    fn tools(&mut self, a: &Value) {
        let mut by: BTreeMap<String, (i64, i64)> = BTreeMap::new();
        for name in strings(a.get("addedNames")) {
            if let Some(server) = server_of(name) {
                by.entry(server.to_string()).or_default().0 += 1;
            }
        }
        for line in strings(a.get("addedLines")) {
            if let Some(server) = server_of(line) {
                by.entry(server.to_string()).or_default().1 += line.chars().count() as i64 + 1;
            }
        }
        for (server, (items, chars)) in by {
            self.put(ContextKind::Server, &server, items, chars);
        }
    }

    /// The instructions block of each server in one record. A block is named by the server's
    /// display name (`claude.ai HiBob`), which is turned into the id its tools carry.
    fn notes(&mut self, a: &Value) {
        let names = strings(a.get("addedNames"));
        let blocks = strings(a.get("addedBlocks"));
        for (name, block) in names.into_iter().zip(blocks) {
            self.put(
                ContextKind::ServerNotes,
                &server_id(name),
                1,
                block.chars().count() as i64,
            );
        }
    }

    /// One `- name: description` line per skill. A listing says nothing about a skill it leaves
    /// out: a later one can list more (`isInitial` false), a resume lists them all again.
    fn skills(&mut self, a: &Value) {
        let Some(content) = a.get("content").and_then(Value::as_str) else {
            return;
        };
        let named = strings(a.get("names"));
        for line in content.lines().filter(|l| l.starts_with("- ")) {
            // a line is `- name: description`, or `- name (alias): description`
            let rest = &line[2..];
            let name = named
                .iter()
                .find(|n| {
                    rest.strip_prefix(**n)
                        .is_some_and(|after| after.starts_with(": ") || after.starts_with(" ("))
                })
                .copied()
                .or_else(|| {
                    let head = rest.split_once(": ").map(|(n, _)| n)?;
                    Some(head.split_once(" (").map_or(head, |(n, _)| n))
                });
            if let Some(name) = name.filter(|n| !n.is_empty()) {
                self.put(ContextKind::Skill, name, 1, line.chars().count() as i64 + 1);
            }
        }
    }

    /// The instruction files, by file name (`CLAUDE.md`); a project's is `CLAUDE.md (project)`.
    fn instructions(&mut self, a: &Value) {
        let Some(Value::Array(files)) = a.get("files") else {
            return;
        };
        for f in files {
            let (Some(kind), Some(path), Some(content)) = (
                f.get("type").and_then(Value::as_str),
                f.get("path").and_then(Value::as_str),
                f.get("content").and_then(Value::as_str),
            ) else {
                continue;
            };
            let Some(file) = Path::new(path).file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            let name = match kind {
                "User" => file.to_string(),
                "Project" => format!("{file} (project)"),
                _ => continue,
            };
            self.put(
                ContextKind::Instructions,
                &name,
                1,
                content.chars().count() as i64,
            );
        }
    }

    /// A `Skill` call names the skill it runs.
    fn assistant(&mut self, v: &Value) {
        let Some(Value::Array(blocks)) = v.get("message").and_then(|m| m.get("content")) else {
            return;
        };
        for b in blocks {
            if b.get("type").and_then(Value::as_str) == Some("tool_use")
                && b.get("name").and_then(Value::as_str) == Some("Skill")
            {
                if let Some(name) = b.pointer("/input/skill").and_then(Value::as_str) {
                    self.used(name);
                }
            }
        }
    }

    /// A slash command you typed: `<command-name>/eye</command-name>`.
    fn user(&mut self, v: &Value) {
        if v.get("isMeta").and_then(Value::as_bool) == Some(true) {
            return;
        }
        let text = match v.get("message").and_then(|m| m.get("content")) {
            Some(Value::String(t)) => t.as_str(),
            _ => return,
        };
        // a command line starts with its tags; a message that quotes one is not a command
        if !text.trim_start().starts_with("<command-") {
            return;
        }
        let Some(rest) = text.split_once("<command-name>").map(|(_, r)| r) else {
            return;
        };
        if let Some((name, _)) = rest.split_once("</command-name>") {
            self.used(name.trim().trim_start_matches('/'));
        }
    }

    fn used(&mut self, name: &str) {
        if !name.is_empty()
            && name.chars().count() <= MAX_NAME
            && !name.contains(char::is_whitespace)
        {
            self.put(ContextKind::SkillUsed, name, 1, 0);
        }
    }

    /// What the lines said.
    pub(super) fn finish(self) -> Vec<ContextItem> {
        self.items.into_values().collect()
    }
}

/// The strings of a JSON array; anything else is nothing.
fn strings(v: Option<&Value>) -> Vec<&str> {
    match v {
        Some(Value::Array(a)) => a.iter().filter_map(Value::as_str).collect(),
        _ => vec![],
    }
}

/// The server of an MCP tool name (`mcp__claude_ai_Slack__send` is `claude_ai_Slack`).
fn server_of(tool: &str) -> Option<&str> {
    let rest = tool.strip_prefix("mcp__")?;
    rest.rsplit_once("__")
        .map(|(s, _)| s)
        .filter(|s| !s.is_empty())
}

/// The id a server's tools carry, from the name its instructions block has: spaces, dots and
/// colons become underscores, as Claude Code does (`claude.ai HiBob` is `claude_ai_HiBob`,
/// `plugin:atlassian:atlassian` is `plugin_atlassian_atlassian`).
fn server_id(name: &str) -> String {
    name.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect()
}

/// Give a line to `ctx` when it can matter.
pub(super) fn feed(ctx: &mut ContextReader, line: &[u8]) {
    if !ctx.wants(line) {
        return;
    }
    if let Ok(v) = serde_json::from_slice::<Value>(line) {
        if let Some(ty) = v.get("type").and_then(Value::as_str) {
            ctx.line(&v, ty);
        }
    }
}

/// What the whole transcript at `path`, a session's own or a sub-agent's, says.
pub(super) fn read_context(path: &Path) -> Result<Vec<ContextItem>> {
    let sub = path.components().any(|c| c.as_os_str() == "subagents");
    let mut ctx = ContextReader::new(sub);
    for_each_line(path, 0, |line| feed(&mut ctx, line))?;
    Ok(ctx.finish())
}

#[cfg(test)]
mod tests;
