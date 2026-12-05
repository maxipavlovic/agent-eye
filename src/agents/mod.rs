//! The agent layer. Everything that is specific to one coding agent (where its sessions live, how a
//! transcript is read, its hooks, the commands that resume a session) sits behind the [`Agent`]
//! trait. The scanner, database, picker, board and daemon only talk to this trait, so another agent
//! can be added without touching them. Claude Code is the first and the default agent. See
//! `docs/agents.md`.

/// Google's Antigravity CLI (`agy`).
pub mod agy;
/// Reading a session that is one append-only text file.
pub mod append_only;
/// What an agent is set up to load: instructions, skills and MCP server names from its files.
pub mod carried;
/// Claude Code, the first and default agent.
pub mod claude;
/// OpenAI's Codex CLI.
pub mod codex;
/// A shell command as the name of what it runs, for the card's background line.
pub mod command_label;
/// What the adapters' headless runs share: running the child with a timeout, the JSON in a reply.
mod headless;
/// The agent runs that are alive, ended when eye is told to stop.
pub use headless::children;
/// Adding eye's hooks to an agent's JSON hooks file and taking them out again.
pub mod hooks_file;
/// OpenCode.
pub mod opencode;
/// Where a session was started, mapped to a few words.
pub mod origin;
/// Finding Jira keys, pull requests and commits in transcript text, the same for every agent.
pub mod outputs;
/// Telling a reply that asks the user something from one that does not.
pub mod questions;
/// Which adapters exist, the enabled ones in order, and what to ask that list.
mod registry;
/// The `/eye` skill file of an agent.
pub mod skill_file;
mod types;

pub use registry::{
    enabled, for_hook, known, may_summarize, register, summary_choices, unknown_ids, Agents,
    Factory, LEGACY_ID,
};
pub use types::*;

/// Every kind of turn event.
pub const ALL_TURN_KINDS: &[TurnKind] = &[
    TurnKind::Prompt,
    TurnKind::End,
    TurnKind::Interrupt,
    TurnKind::Tool,
    TurnKind::ToolError,
    TurnKind::Refusal,
    TurnKind::Think,
    TurnKind::Compact,
];

use crate::conversation::Message;
use crate::report::Report;
use crate::util::valid_session_id;
use anyhow::Result;
use serde_json::Value;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Is `path` below `root`, with no `..` in it? What an adapter checks before it deletes.
pub fn is_inside(root: &Path, path: &Path) -> bool {
    path.starts_with(root)
        && !path
            .components()
            .any(|c| matches!(c, std::path::Component::ParentDir))
}

/// A shared handle to an agent adapter.
pub type AgentRef = Arc<dyn Agent>;

/// Everything eye needs to know about one coding agent. Required methods describe where its
/// sessions are and how to read them; the optional ones have a default that means "this agent does
/// not offer that" (no hooks, no background jobs, no forking, ...).
pub trait Agent: Send + Sync + std::fmt::Debug {
    // ---- identity ----

    /// Stable id: stored in the database and used in config and the API (`claude`).
    fn id(&self) -> &'static str;
    /// Full display name (`Claude Code`).
    fn name(&self) -> &'static str;
    /// Short name for sentences and the `next` owner (`Claude`).
    fn short_name(&self) -> &'static str;
    /// Is the agent on this machine?
    fn detect(&self) -> Detection;

    // ---- sessions on disk ----

    /// Every transcript of the agent, in a stable order, and whether the listing is complete.
    fn transcripts(&self) -> Listing;
    /// Read a transcript: all of it, or what is new since `opts.since`. The adapter decides which.
    /// It may go on from the marker of the last read or, when it cannot (the session was
    /// rewritten, the marker means nothing any more), read everything and set `Delta::replaces`.
    fn parse_transcript(&self, transcript: &Transcript, opts: &ParseOpts) -> Result<Delta>;
    /// The time of every message of the transcript at `path`, prompts marked: the same events
    /// `parse_transcript` reports in `Delta::events`, read from the whole file and nothing else
    /// (the work timeline of a session read before eye kept one). `path` exists: the transcript
    /// itself or a copy made from the archive. The default knows no times.
    fn work_events(&self, _path: &Path) -> Result<Vec<WorkEvent>> {
        Ok(vec![])
    }
    /// The turn events of the transcript at `path`: the same `Delta::turns` a read of the whole
    /// file reports, and nothing else (the turns of a session read before eye kept them). `path`
    /// exists. The default knows none.
    fn turn_events(&self, _path: &Path) -> Result<Vec<TurnEvent>> {
        Ok(vec![])
    }
    /// The kinds of turn event this agent can report at all (`docs/agents.md`, "Turn events by
    /// agent"). A kind outside the list is no signal for the agent, which is not the same as
    /// zero. The default reports none.
    fn turn_kinds(&self) -> &'static [TurnKind] {
        &[]
    }
    /// Is this agent's headless run proven to be locked down (nothing it can change or run, no
    /// network, no session kept; Codex can still read files, see `docs/security.md`), with a
    /// test of its runner? The corrections pass sends it prompt text with
    /// planted instructions in it only when it is, and a new agent gets summaries only then too
    /// (`may_summarize`). The default says no: an agent opts in when its lock-down is tested.
    fn judging_locked_down(&self) -> bool {
        false
    }
    /// What `n` of a `think` event counts for this agent (`"signature"`, `"reasoning_tokens"`),
    /// None when it reports no thinking. Thinking is only compared with the same agent's own.
    fn think_unit(&self) -> Option<&'static str> {
        None
    }
    /// The token use of every message of the transcript at `path` (a session's own, or a
    /// sub-agent's), with its time and model: the same messages `parse_transcript` reports in
    /// `Delta::usage_msgs`, read from the whole file and nothing else (usage by day of a session
    /// read before eye kept it). `path` exists. The default knows no usage.
    fn usage_msgs(&self, _path: &Path) -> Result<Vec<UsageMsg>> {
        Ok(vec![])
    }
    /// The tool calls of the transcript at `path` (a session's own, or a sub-agent's), each paired
    /// with its result and with the time it was made: the same calls `parse_transcript` reports
    /// in `Delta::tool_calls`, read from the whole file and nothing else (the tool calls of a
    /// session read before eye kept them). A call whose result is not in the file yet is left out:
    /// the read that goes on from the marker pairs it. A call that ended in a way only the next
    /// message can tell apart (a refusal of yours, `declined` or `interrupted`) and that the file
    /// ends on is reported with the outcome it has now and `ToolCall::provisional`: the read that
    /// goes on reports it again, and the store counts it once. `path` exists. The default knows
    /// none.
    fn tool_calls(&self, _path: &Path) -> Result<Vec<ToolCall>> {
        Ok(vec![])
    }
    /// The ways a tool call can end that this agent's records show (`docs/agents.md`, "Tool calls
    /// by agent"). One outside the list is not reported, which is not the same as zero: the
    /// adapter never reports it, and the reports say so instead of counting 0. The default is
    /// all six.
    fn tool_outcomes(&self) -> &'static [ToolOutcome] {
        &ToolOutcome::ALL
    }
    /// Does this agent's reader name an MCP server's calls `mcp__<server>__<tool>`? Without that
    /// the counts do not say which server a call went to, so the use of a server is not reported
    /// (never "never used"). The default is no.
    fn names_mcp_calls(&self) -> bool {
        false
    }
    /// What the counts of this agent's calls cannot say beyond the outcomes it does not report,
    /// as a sentence for the report to add ("failed is a lower bound"). The default is nothing.
    fn tool_caveat(&self) -> Option<&'static str> {
        None
    }
    /// Do this agent's sessions list what they loaded (`context_seen`), so that CARRIED can say
    /// what was loaded and whether it was used? The others say what is configured. The default is
    /// no.
    fn lists_context(&self) -> bool {
        false
    }
    /// What the session whose transcript is at `path` loaded before its first prompt: the servers,
    /// skills and instruction files the agent listed, with their size, and the skills that ran,
    /// read from the transcript and nothing else. A sub-agent's transcript gives only the skills
    /// it ran. `path` exists. The default knows none, which says "not reported", never "nothing
    /// loaded".
    fn context_seen(&self, _path: &Path) -> Result<Vec<ContextItem>> {
        Ok(vec![])
    }
    /// What the agent is set up to load into a session now, read from its settings and files when
    /// asked: instructions, MCP servers and skills. The default knows none.
    fn carried(&self) -> Vec<Carried> {
        vec![]
    }
    /// The stores of memory the agent keeps now, read from its settings and files: where each is,
    /// what the agent loads of it and what limit it documents. eye measures the folders itself.
    /// The default knows none.
    fn memory_stores(&self) -> Vec<MemoryStore> {
        vec![]
    }
    /// The files of `stores` (this agent's, as `memory_stores` listed them) that the transcript at
    /// `path` opened, with the time: a read of the file, a shell command that reads it, or the
    /// agent attaching it. Writes are not opens. Only a store with `opens` set is asked. `path`
    /// exists (a session's own transcript or a sub-agent's). The default knows none.
    fn memory_opens(&self, _path: &Path, _stores: &[MemoryStore]) -> Result<Vec<MemoryOpen>> {
        Ok(vec![])
    }
    /// The multiple-choice questions the agent asked in the transcript at `path`, each with the
    /// answer you gave, read from the whole file and nothing else. A question with no answer yet
    /// is `open`. `path` exists. The default knows none.
    fn asked(&self, _path: &Path) -> Result<Vec<Asked>> {
        Ok(vec![])
    }
    /// What the transcript at `path` says about where its session was started (the raw value
    /// `Delta::origin_raw` carries), read from its first lines only. The default knows none.
    fn origin_raw(&self, _path: &Path) -> Option<String> {
        None
    }
    /// True for a path that is one of the agent's transcripts (restoring an archived copy only
    /// writes there).
    fn owns_transcript(&self, path: &Path) -> bool;
    /// Is the transcript at `path` there to read? The default asks the file system; an agent whose
    /// transcript path names a session inside a shared database says so itself.
    fn transcript_exists(&self, path: &Path) -> bool {
        path.exists()
    }
    /// Folders that are the agent's own and never show up as a session's output.
    fn own_dirs(&self) -> Vec<String> {
        vec![]
    }
    /// Sub-agents of a session, as child streams and transcripts to count tokens from.
    fn subagents(&self, _transcript: &Transcript) -> SubAgents {
        SubAgents::default()
    }
    /// Token use of a sub-agent transcript: all of it, or what is new since `since`, the same way
    /// as `parse_transcript`. `last_id` is the last message id counted before; leave it out when
    /// reading everything again.
    fn read_usage(
        &self,
        _source: &Source,
        since: Option<LastRead>,
        last_id: Option<String>,
    ) -> Result<UsageRead> {
        Ok(UsageRead {
            last_id,
            marker: since.map(|s| s.marker.to_string()).unwrap_or_default(),
            ..UsageRead::default()
        })
    }
    /// Where the agent's prompt history is, with its stamp: what survives of sessions whose
    /// transcripts are deleted. None when the agent keeps none or it is not there.
    fn history_source(&self) -> Option<Source> {
        None
    }
    /// The prompts of the history, all of them or what is new since `since` (see
    /// `parse_transcript`). The default reads the source as an append-only file of JSON lines and
    /// hands each line to `parse_history_line`.
    fn read_history(&self, source: &Source, since: Option<LastRead>) -> Result<HistoryRead> {
        append_only::read_history(source, since, |line| self.parse_history_line(line))
    }
    /// One line of the history file, for the default `read_history`.
    fn parse_history_line(&self, _line: &Value) -> Option<HistoryPrompt> {
        None
    }

    // ---- archive ----

    /// The stamp of a transcript right now, None when it is gone. The archive copies a session again
    /// when it moved. The default is the stamp of a file; a folder or a database says its own.
    fn transcript_stamp(&self, path: &Path) -> Option<Stamp> {
        Stamp::of_file(path)
    }
    /// The name of a session's copy in the archive, inside `archive/[@<agent>/]<project dir>/`.
    fn archive_name(&self, session_id: &str) -> String {
        format!("{session_id}.jsonl.zst")
    }
    /// Keep a copy of the transcript at `path` by writing it to `copy`, which does not exist yet and
    /// may become a file or a folder. The default is one zstd file, which is right for a
    /// transcript that is one file. The result must restore to a transcript that reads the same.
    fn archive(&self, path: &Path, copy: &Path) -> Result<()> {
        crate::archive::compress_file(path, copy)
    }
    /// Put a copy made by `archive` back as a transcript at `dest`, which does not exist yet (the
    /// original place, or a temporary one when the copy is only read).
    fn unarchive(&self, copy: &Path, dest: &Path) -> Result<()> {
        crate::archive::decompress_file(copy, dest)
    }

    /// Put a copy made by `archive` back into the agent itself, for an agent whose transcript is
    /// not a file eye can write (a session inside the agent's database, put back by the agent's
    /// own import). `dest` is the transcript path the session had. `None` is the default and means
    /// the copy is restored as a file with `unarchive`; `Some` is the whole restore.
    fn restore_archived(&self, _copy: &Path, _dest: &Path) -> Option<Result<()>> {
        None
    }

    /// Remove the agent's own copy of session `session_id`, whose transcript is `path` (`eye forget
    /// --transcript`). Returns what was removed, as lines for people (empty when nothing was left
    /// to remove). `Ok(None)` is the default and means this adapter does not delete sessions. An
    /// adapter must check that `path` is inside the agent's own folder before it removes anything.
    fn delete_transcript(&self, _path: &Path, _session_id: &str) -> Result<Option<Vec<String>>> {
        Ok(None)
    }

    // ---- live state ----

    /// Sessions open right now (live status).
    fn live_sessions(&self) -> Vec<LiveSession> {
        vec![]
    }
    /// Does the live status show a permission prompt as `waiting`? An agent that says no keeps
    /// reporting `busy` while it is stopped on one, so a prompt a hook recorded wins over `busy`
    /// until a hook says it was answered (`Wait::only_if_prompt`). The default is yes: the status
    /// is trusted as it is.
    fn live_status_shows_prompts(&self) -> bool {
        true
    }
    /// Folders where the agent's sessions keep scratch files, one per session below them (Claude
    /// Code: `<tmp>/claude-<uid>/<project>/<session-id>/`). A process or worktree in there left by
    /// a session is named by the session id in its path. The default: none.
    fn scratch_roots(&self) -> Vec<PathBuf> {
        vec![]
    }
    /// Background sessions.
    fn jobs(&self) -> Vec<Job> {
        vec![]
    }

    // ---- hooks ----

    /// Turn a hook payload into a queue line. `event` is the name from the command line. Keep it
    /// short: the line is stored, so leave out prompts, file contents and tool output.
    fn queue_line(&self, _event: &str, _payload: &Value, _ts: i64) -> Option<Value> {
        None
    }
    /// How a queued event changes a session's wait (None: it does not).
    fn wait_effect(&self, _kind: &str, _event: &Value, _ts: i64) -> Option<Wait> {
        None
    }

    // ---- reading sessions ----

    /// The conversation of the transcript at `path`: real prompts and replies, oldest first. `path`
    /// exists: it is the transcript itself, or a copy made from the archive with `unarchive`. The
    /// adapter opens it its own way (a text file, a folder, a database).
    fn read_conversation(&self, path: &Path) -> Result<Vec<Message>>;
    /// The conversation as the decisions pass reads it: your words and the agent's, whole (the
    /// pass cuts them itself), one message for each thing the agent said, with the questions it
    /// put to you, what came back and the plans it proposed in the order they happened
    /// (`conversation::{ASKS, PLAN, ANSWER}`). The default is the panel's conversation, whose
    /// messages are cut at `conversation::TEXT_CAP`, so an agent whose replies can be long gives
    /// its own, whole.
    fn read_dialogue(&self, path: &Path) -> Result<Vec<Message>> {
        self.read_conversation(path)
    }
    /// The last messages and tool calls of the transcript at `path`, for the summary excerpt.
    fn conversation_tail(&self, path: &Path) -> Result<Vec<TailItem>>;
    /// A line of a session's stored prompt text as people should read it, or None when it is not
    /// something the user asked (a built-in command, an empty paste). The default only trims.
    fn display_prompt(&self, raw: &str) -> Option<String> {
        plain_prompt(raw)
    }
    /// A recap without what the agent adds to every one. The scanner stores recaps through this.
    fn clean_recap(&self, recap: &str) -> String {
        recap.trim().to_string()
    }
    /// Ask the agent one structured question without a session (summaries).
    fn ask(&self, _req: &HeadlessRequest) -> Result<HeadlessReply> {
        anyhow::bail!("{} cannot write summaries", self.name())
    }
    /// How many `ask` calls run at once however many are started, when the agent holds the others
    /// back itself; the default: as many as are started.
    fn asks_at_once(&self) -> Option<usize> {
        None
    }
    /// The model `ask` is given for summaries when `[summary] model` names none: a model that is
    /// cheap and fast, in the agent's own naming.
    fn default_summary_model(&self) -> &'static str {
        ""
    }
    /// The model names the agent lists itself (Codex's model list, OpenCode's `models`), read when
    /// asked and best-effort, names only: the board offers them beside the default. The default:
    /// none.
    fn listed_models(&self) -> Vec<String> {
        vec![]
    }
    /// More model names `ask` takes for summaries, for the board to offer beside the default: short
    /// names that stay valid across the agent's releases (Claude Code's `sonnet`), only as the
    /// agent's own help or docs give them. The default: none, so only the default is offered.
    fn summary_models(&self) -> &'static [&'static str] {
        &[]
    }

    // ---- commands ----

    /// The executable to run. `Invocation::program` is only the name shown to people.
    fn executable(&self) -> String;
    /// Resume a session.
    fn resume(&self, session_id: &str) -> Invocation;
    /// Resume a session as a new one that branches from it (None: the agent cannot fork).
    fn fork(&self, _session_id: &str) -> Option<Invocation> {
        None
    }
    /// Start a new session for an idea.
    fn start(&self, req: &StartRequest) -> Result<StartPlan>;
    /// The job id in what a background start printed.
    fn background_job_id(&self, _output: &str) -> Option<String> {
        None
    }

    // ---- install, uninstall, doctor ----

    /// Environment the daemon needs to find the agent's files (a non-default folder).
    fn daemon_env(&self) -> Vec<(String, String)> {
        vec![]
    }
    /// The folder of the agent's executable, so the daemon can start it.
    fn executable_dir(&self) -> Option<PathBuf> {
        None
    }
    /// Check that `install` can go ahead, before anything is written.
    fn preflight(&self, _ctx: &InstallCtx) -> Result<()> {
        Ok(())
    }
    /// Install hooks and skill. Returns the row for the install summary, and what the user has to
    /// do next, if anything.
    fn install(&self, _ctx: &InstallCtx) -> Result<Report> {
        Ok(Report::default())
    }
    /// Remove what `install` added. An agent with nothing of eye's to remove says nothing.
    fn uninstall(&self, _ctx: &InstallCtx) -> Result<Report> {
        Ok(Report::default())
    }
    /// Checks for `eye doctor`.
    fn doctor(&self, _ctx: &InstallCtx) -> Vec<Check> {
        vec![]
    }
}

/// A prompt line with nothing agent-specific to take out: trimmed, None when empty.
fn plain_prompt(raw: &str) -> Option<String> {
    let t = raw.trim();
    (!t.is_empty()).then(|| t.to_string())
}

#[cfg(test)]
mod tests;
