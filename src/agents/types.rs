//! The common model between an agent adapter and the rest of eye: what a transcript parse
//! returns, what a live session or a background job looks like, and the commands an adapter
//! builds. Adapters fill these in; the scanner, board and picker only read them.

pub use crate::activity::{BgTask, LoopInfo, Signals};
pub use crate::model::Stamp;
use crate::model::Tokens;
pub use crate::tools::{ToolCall, ToolOutcome};
pub use crate::turns::{TurnEvent, TurnKind};
pub use crate::usage::{LimitWindow, PlanLimits, UsageMsg};
pub use crate::worked::WorkEvent;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Kept text per session for search (the most recent part wins).
pub const PROMPTS_CAP: usize = 80_000;
/// Kept reply text per session for search.
pub const REPLIES_CAP: usize = 120_000;

/// Is the agent there? Shown by `eye doctor`.
#[derive(Debug, Clone)]
pub struct Detection {
    pub installed: bool,
    /// One line for people: what was found, or where eye looked.
    pub detail: String,
}

impl Detection {
    /// What eye found of an agent: its data folder `dir`, and its `program` where `on_path` says.
    /// Either one is enough to count it as installed.
    pub fn of(dir: &Path, on_path: Option<PathBuf>, program: &str) -> Detection {
        let has_dir = dir.is_dir();
        Detection {
            installed: has_dir || on_path.is_some(),
            detail: match (has_dir, on_path) {
                (true, _) => format!("found {}", dir.display()),
                (false, Some(p)) => format!("found {} on PATH", p.display()),
                (false, None) => format!("no {} and no `{program}` on PATH", dir.display()),
            },
        }
    }
}

/// What holds one session of an agent on disk: a file, a folder or a database. Only the adapter
/// looks inside `path`; the scanner keeps it as the session's key and checks `stamp` to see whether
/// the session changed.
#[derive(Debug, Clone)]
pub struct Transcript {
    /// Groups sessions of one project; also names the folder of the archive copy.
    pub project_dir: String,
    pub session_id: String,
    pub path: PathBuf,
    /// Changes whenever the session does. For a file: its size and modification time. For a folder
    /// or a database the adapter picks numbers that move with its content, for example the total
    /// size and the newest modification time of the files in it.
    pub stamp: Stamp,
}

/// What an adapter found on disk. `complete` is false when a folder or database that should have
/// been listed could not be (a permission hiccup, a network mount, a busy database): the files
/// are then only some of the sessions, and a session missing from them is not known to be gone.
#[derive(Debug, Clone)]
pub struct Listing {
    pub files: Vec<Transcript>,
    pub complete: bool,
}

impl Listing {
    /// A listing that read everything it looked at.
    pub fn new(files: Vec<Transcript>) -> Listing {
        Listing {
            files,
            complete: true,
        }
    }
}

/// The entries of a folder for a [`Listing`]. A folder that is not there is an empty one; any other
/// error (it exists and cannot be read) clears `complete`.
pub fn list_dir(dir: &std::path::Path, complete: &mut bool) -> Vec<std::fs::DirEntry> {
    match std::fs::read_dir(dir) {
        Ok(rd) => rd.flatten().collect(),
        Err(e) => {
            if e.kind() != std::io::ErrorKind::NotFound {
                *complete = false;
            }
            vec![]
        }
    }
}

/// A real output found in a transcript: a pull request, an artifact, a commit, a folder.
#[derive(Debug, Clone, PartialEq)]
pub struct OutputHit {
    pub kind: &'static str,
    pub value: String,
    pub url: Option<String>,
    pub title: Option<String>,
    pub ts: i64,
}

/// A place an adapter reads besides a transcript, with the stamp that says whether it changed: a
/// sub-agent's transcript, the prompt history.
#[derive(Debug, Clone)]
pub struct Source {
    pub path: PathBuf,
    pub stamp: Stamp,
}

/// Where the last read of a transcript (or another source) stopped.
#[derive(Debug, Clone, Copy)]
pub struct LastRead<'a> {
    /// The marker the adapter returned then. The scanner stores it and never looks inside.
    pub marker: &'a str,
    /// The stamp the source had then, to compare with the stamp it has now.
    pub stamp: Stamp,
}

/// What one read of a transcript found: all of it, or what is new since the last read.
#[derive(Debug, Default)]
pub struct Delta {
    /// Where this read stopped, an opaque string the scanner stores and passes back as
    /// [`LastRead::marker`] at the next read. For a file read by byte offset it is the offset after
    /// the last complete line.
    pub marker: String,
    /// True when the adapter read the whole session and this delta stands for all of it, not only
    /// for what is new: its first read, a session that was rewritten, one it could not continue. The
    /// scanner then replaces what it holds instead of adding to it.
    pub replaces: bool,
    /// How much was read, for the scan statistics (bytes, rows, whatever is honest).
    pub bytes_read: u64,
    pub lines: u64,
    pub session_id: Option<String>,
    pub cwd: Option<String>,
    pub branch: Option<String>,
    /// What the agent wrote about where the session was started (Claude Code's `entrypoint`,
    /// Codex's `originator/source`), from the first line that has it. Mapped in `agents::origin`.
    pub origin_raw: Option<String>,
    pub first_ts: Option<i64>,
    pub last_ts: Option<i64>,
    pub prompts_text: String,
    pub replies_text: String,
    pub prompt_count: u32,
    pub reply_count: u32,
    pub first_prompt: Option<String>,
    pub last_user_text: Option<String>,
    pub last_assistant_text: Option<String>,
    /// A title the user chose (`/rename`).
    pub custom_title: Option<String>,
    /// A title the agent wrote for the session.
    pub ai_title: Option<String>,
    /// A name the agent gave the session (a background session's task name).
    pub agent_title: Option<String>,
    /// The agent's own recap of the session, with its time.
    pub recap: Option<(i64, String)>,
    pub outputs: Vec<OutputHit>,
    /// Jira-shaped keys seen (key, ts); filtered against known projects when stored.
    pub jira: Vec<(String, i64)>,
    /// Project prefixes seen in `atlassian.net/browse/` URLs.
    pub jira_url_prefixes: BTreeSet<String>,
    /// The Jira site each project prefix was linked on (prefix -> host).
    pub jira_hosts: BTreeMap<String, String>,
    /// Project prefixes seen in git branch names.
    pub jira_branch_prefixes: BTreeSet<String>,
    /// Project prefixes typed in the user's own prompts.
    pub jira_prompt_prefixes: BTreeSet<String>,
    /// State the adapter wants back on the next read of the same session (e.g. tool calls whose
    /// result has not been read yet). The scanner stores it and does not look inside.
    pub carry: Option<Value>,
    pub folders: HashMap<String, u32>,
    /// Background-job tokens (short id or session id) seen in the transcript.
    pub child_hits: BTreeSet<String>,
    /// The session itself ran in the background.
    pub bg: bool,
    /// The background tasks and loops the session has after this read: all of them, not what is
    /// new (the adapter keeps its own state in `carry`). None when the adapter reports none, which
    /// leaves what is stored as it is.
    pub signals: Option<Signals>,
    /// The time of every message read (prompt, reply, tool result), prompts marked, for the work
    /// timeline. All of them, in any order; the core adds them up (`crate::worked`).
    pub events: Vec<WorkEvent>,
    /// When the user and the agent took their turns in the session itself (not its sub-agents), for
    /// the steering clock (`crate::turns`). What is new when `replaces` is false, the whole session
    /// otherwise. An adapter that cannot tell leaves it empty.
    pub turns: Vec<TurnEvent>,
    /// The tool calls whose result was read, with the time they were made: what is new when
    /// `replaces` is false, the whole session otherwise (`crate::tools`). A call whose result is
    /// not read yet waits in `carry`. An adapter that goes on from a marker must fill this, or its
    /// sessions' tool counts stop growing; one that reads the whole session every time sets
    /// `replaces`, which leaves the session to the backfill (`Agent::tool_calls`).
    pub tool_calls: Vec<ToolCall>,
    /// What the lines read say the session listed or ran (`Agent::context_seen`): what is new when
    /// `replaces` is false, the whole session otherwise. An adapter whose sessions list nothing
    /// leaves it empty, which is "not reported".
    pub context: Vec<ContextItem>,
    /// Token use of the lines read (`subagents_total` stays 0).
    pub usage: Tokens,
    /// Id of the last message counted in `usage`; carried to the next read so a message that
    /// spans several lines counts once.
    pub last_msg_id: Option<String>,
    /// The token use of every message read, with its time and model, for usage by day
    /// (`crate::usage`). What is new when `replaces` is false, the whole session otherwise.
    pub usage_msgs: Vec<UsageMsg>,
    /// The plan limits the newest message read reported, when the transcript carries them.
    pub limits: Option<PlanLimits>,
    /// The multiple-choice questions this read settled (answered or turned down), and those still
    /// open after it. A question can come twice, open and then settled: the store lets the
    /// settled one win. What is new when `replaces` is false, the whole session otherwise.
    pub asked: Vec<Asked>,
}

/// What the scanner hands to a transcript read besides the transcript itself.
#[derive(Clone, Copy)]
pub struct ParseOpts<'a> {
    /// Known job tokens; hits are reported in `Delta::child_hits`.
    pub job_tokens: &'a HashSet<String>,
    /// Folder outputs under these directories are dropped.
    pub ignore_dirs: &'a [String],
    /// Where the last read stopped. None: read the whole session (a first read, a full scan, a
    /// session that came back). Some: the adapter decides whether it can continue from the marker
    /// or must read everything again, and says so with `Delta::replaces`.
    pub since: Option<LastRead<'a>>,
    /// The `Delta::carry` of the last read of the same session. It goes with the marker: when the
    /// adapter reads everything again it leaves this out.
    pub carry: Option<&'a Value>,
    /// `Delta::last_msg_id` of the last read; to be left out in the same case.
    pub last_msg_id: Option<&'a str>,
}

/// Work a session started: a sub-agent. Shown as a child stream on the card.
#[derive(Debug, Clone)]
pub struct ChildWork {
    pub id: String,
    pub title: String,
    /// The kind of sub-agent, shown as the detail line.
    pub detail: Option<String>,
    pub finished: bool,
    pub updated_at: i64,
}

/// The sub-agents of one session.
#[derive(Debug, Default)]
pub struct SubAgents {
    pub children: Vec<ChildWork>,
    /// Their transcripts; only the token use is read from them (see `Agent::read_usage`).
    pub transcripts: Vec<Source>,
}

/// Token use of a sub-agent transcript: all of it, or what is new since the last read.
#[derive(Debug, Default)]
pub struct UsageRead {
    pub tokens: Tokens,
    pub last_id: Option<String>,
    /// The messages behind `tokens`, for usage by day.
    pub msgs: Vec<UsageMsg>,
    /// The tool calls of the sub-agent whose result was read, what is new unless `replaces`. An
    /// adapter that reports none leaves the sub-agents' calls to the backfill.
    pub tool_calls: Vec<ToolCall>,
    /// The skills the sub-agent ran (`ContextKind::SkillUsed`): what is new unless `replaces`.
    pub context: Vec<ContextItem>,
    /// Where this read stopped (see [`Delta::marker`]).
    pub marker: String,
    /// True when `tokens` count the whole transcript, not only what is new (see
    /// [`Delta::replaces`]).
    pub replaces: bool,
}

/// The prompts of an agent's history: all of them, or what is new since the last read.
#[derive(Debug, Default)]
pub struct HistoryRead {
    pub prompts: Vec<HistoryPrompt>,
    /// Where this read stopped (see [`Delta::marker`]).
    pub marker: String,
    /// True when `prompts` hold the whole history, not only what is new (see [`Delta::replaces`]).
    pub replaces: bool,
}

/// One prompt from an agent's prompt history (what survives after the transcripts are gone).
#[derive(Debug, Clone)]
pub struct HistoryPrompt {
    pub session_id: String,
    /// The folder the prompt was typed in.
    pub project: String,
    pub text: String,
    pub ts: i64,
}

/// A session that is open right now.
#[derive(Debug, Clone)]
pub struct LiveSession {
    pub pid: i64,
    pub session_id: String,
    pub cwd: Option<String>,
    /// `busy`, `idle` or `waiting`.
    pub status: Option<String>,
    pub updated_at: Option<i64>,
    /// How the session was started (an interactive terminal, a headless run).
    pub entrypoint: Option<String>,
    pub alive: bool,
    /// Why the status is `waiting` ("permission prompt").
    pub waiting_for: Option<String>,
    /// The web link of the session while its remote control is on.
    pub remote_url: Option<String>,
    /// Loops the live state shows (a goal that restarts turns by itself).
    pub loops: Vec<LoopInfo>,
}

/// A session the agent runs in the background.
#[derive(Debug, Clone)]
pub struct Job {
    pub short: String,
    pub state: String,
    pub detail: Option<String>,
    pub name: Option<String>,
    pub session_id: Option<String>,
    pub resume_session_id: Option<String>,
    pub cwd: Option<String>,
    pub created_at: Option<i64>,
    pub updated_at: Option<i64>,
}

/// How one hook event changes a session's wait: since when it waits on you, what it asks, and
/// whether a prompt stops the agent mid-task until you answer it.
#[derive(Debug, Clone, PartialEq)]
pub struct Wait {
    pub since: Option<i64>,
    pub note: Option<String>,
    pub prompt: bool,
    /// Change the wait only while it is a prompt; any other wait stays as it is. For an event that
    /// shows a prompt was answered (a tool ran) and says nothing about a question in a reply.
    pub only_if_prompt: bool,
}

/// One item of the end of a conversation, for the summary excerpt.
#[derive(Debug, Clone, PartialEq)]
pub enum TailItem {
    /// A message: `role` is "user" or "assistant".
    Text { role: &'static str, text: String },
    /// A tool call or an error, as one line.
    Tool(String),
}

/// How hard a model is asked to think in a headless run, for an agent that has the setting. A
/// summary or a verdict is short, so it asks for the least (`Low`); reading a whole session for
/// its decisions asks for `Medium`, which is what that was checked at (`decisions::models`). An
/// agent without the setting runs as it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Effort {
    #[default]
    Low,
    Medium,
}

impl Effort {
    /// The word the agents that take an effort are given (`low`, `medium`).
    pub fn as_str(self) -> &'static str {
        match self {
            Effort::Low => "low",
            Effort::Medium => "medium",
        }
    }
}

/// A one-shot structured question to the agent, run without a session (summaries).
pub struct HeadlessRequest<'a> {
    pub model: &'a str,
    /// Mapped by the adapter that has an effort setting (Codex); the others ignore it.
    pub effort: Effort,
    pub system: &'a str,
    pub input: &'a str,
    /// JSON schema the answer must follow.
    pub schema: &'a Value,
    /// An empty folder to run in.
    pub work_dir: &'a std::path::Path,
    pub timeout: Duration,
}

/// The agent's answer to a [`HeadlessRequest`].
#[derive(Debug, Clone)]
pub struct HeadlessReply {
    /// The structured answer, shaped by the request's schema.
    pub output: Value,
    pub duration_ms: i64,
    /// Token use as the agent reports it (stored with the summary event).
    pub usage: Value,
    /// What the call cost, when the agent says (Codex does not).
    pub cost_usd: Option<f64>,
}

/// A program to run with its arguments. The folder is added when it is rendered or run.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Invocation {
    /// The name people know it by (`claude`); `Agent::executable` says what to really run.
    pub program: String,
    pub args: Vec<String>,
}

impl Invocation {
    /// An invocation of `program` with `args`.
    pub fn new(program: &str, args: &[&str]) -> Invocation {
        Invocation {
            program: program.to_string(),
            args: args.iter().map(|a| a.to_string()).collect(),
        }
    }

    /// The line to paste into a terminal: `cd '<dir>' && <program> <args>`. Every argument that is
    /// not made of plain characters is single-quoted, so session data never reaches the shell as
    /// code. A folder that is not absolute follows `--`, so it cannot be read as an option of `cd`.
    pub fn shell_line(&self, dir: &str) -> String {
        let cd = if dir.starts_with('/') { "cd" } else { "cd --" };
        let mut line = format!("{cd} {} && {}", crate::util::shell_quote(dir), self.program);
        for a in &self.args {
            line.push(' ');
            line.push_str(&crate::util::shell_word(a));
        }
        line
    }
}

/// What to start for an idea.
pub struct StartRequest<'a> {
    pub dir: &'a str,
    pub title: &'a str,
    /// The first message of the new session; None opens the agent and waits for you.
    pub prompt: Option<&'a str>,
    pub background: bool,
    /// Reuse this session id (a start whose session never showed up); None picks a new one.
    pub session_id: Option<&'a str>,
}

/// The command that starts a session and the session id it will get, when the adapter can choose it.
#[derive(Debug, Clone)]
pub struct StartPlan {
    pub invocation: Invocation,
    pub session_id: Option<String>,
}

/// What `install` hands an adapter.
pub struct InstallCtx<'a> {
    /// The installed `agent-eye` binary the hooks call.
    pub eye_bin: &'a std::path::Path,
    pub dry_run: bool,
}

/// One line of `eye doctor`.
#[derive(Debug, Clone)]
pub struct Check {
    pub ok: bool,
    pub msg: String,
}

impl Check {
    /// A check that passed.
    pub fn ok(msg: impl Into<String>) -> Check {
        Check {
            ok: true,
            msg: msg.into(),
        }
    }
    /// A check that found a problem.
    pub fn warn(msg: impl Into<String>) -> Check {
        Check {
            ok: false,
            msg: msg.into(),
        }
    }
}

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

/// How much of a memory store's loaded file the agent reads at the start of a session; what is
/// past either limit is dropped.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MemoryLimit {
    pub lines: i64,
    pub bytes: i64,
}

/// What an agent records about the use of its memories itself (Codex: `usage_count` and
/// `last_usage` of each memory), where eye then does not have to look for it in transcripts.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RecordedUse {
    /// How many memories the agent keeps use for.
    pub memories: i64,
    /// How many of them were never used.
    pub never_used: i64,
    /// When the last one was used, Unix ms.
    pub last_used: Option<i64>,
}

/// One store of an agent's memory: a folder the agent keeps notes in across sessions.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MemoryStore {
    /// A name only (`memory index`, `memory of connect`); never a path. Unique within the agent.
    pub store: String,
    /// `global` for a folder the user chose and every project shares, `project` for the agent's
    /// own folder of one project.
    pub from: String,
    /// The folder. It stays in the process: no table, API field or log holds it.
    pub dir: PathBuf,
    /// The project folder the store belongs to (the name of the agent's own folder for it), for a
    /// `project` store.
    pub project_dir: Option<String>,
    /// The file in `dir` the agent loads at the start of every session, if it loads one.
    pub loaded: Option<String>,
    /// Is `loaded` an index of the folder: one line per memory, linking to its file?
    pub indexed: bool,
    /// What the agent documents it reads of `loaded`; None where it names no limit.
    pub limit: Option<MemoryLimit>,
    /// Can eye see in the transcripts which files of the store a session opened
    /// (`Agent::memory_opens`)?
    pub opens: bool,
    /// The use the agent records itself.
    pub recorded: Option<RecordedUse>,
}

/// A session opened one file of a memory store: it read the file, or the agent put it into the
/// context. A name only, never the path or what was read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MemoryOpen {
    /// When, Unix ms.
    pub ts: i64,
    /// The store, by its position in the list the adapter was given.
    pub store: usize,
    /// The file, relative to the store's folder.
    pub file: String,
}

/// How a multiple-choice question the agent asked ended.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AskedStatus {
    /// You picked an answer.
    Answered,
    /// You turned the question down.
    Declined,
    /// No answer is in the transcript.
    Open,
}

impl AskedStatus {
    /// The word stored with the question.
    pub fn as_str(self) -> &'static str {
        match self {
            AskedStatus::Answered => "answered",
            AskedStatus::Declined => "declined",
            AskedStatus::Open => "open",
        }
    }

    /// The status a stored word names; None for a word this version does not know.
    pub fn parse(word: &str) -> Option<AskedStatus> {
        [
            AskedStatus::Answered,
            AskedStatus::Declined,
            AskedStatus::Open,
        ]
        .into_iter()
        .find(|s| s.as_str() == word)
    }
}

/// One question of a multiple-choice question the agent asked, and what you answered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Asked {
    /// `<tool call id>:<index of the question>`: the same on every read of the transcript.
    pub key: String,
    /// When the question was asked, Unix ms. When the question's own line was not part of the
    /// read (an answer that came after the read that saw it was lost), the time of the answer.
    pub ts: i64,
    /// When you answered or turned it down, Unix ms; None while it is open.
    pub answered_at: Option<i64>,
    pub question: String,
    /// The short label the agent gave the question.
    pub header: String,
    /// What you picked: several when the question allowed more than one.
    pub answers: Vec<String>,
    /// What you typed beside the pick, if anything.
    pub note: Option<String>,
    pub status: AskedStatus,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_folder_or_a_program_on_the_path_is_enough_to_find_an_agent() {
        let t = tempfile::tempdir().unwrap();
        let gone = t.path().join("gone");
        let exe = PathBuf::from("/usr/bin/agent");

        let d = Detection::of(t.path(), None, "agent");
        assert!(d.installed);
        assert_eq!(d.detail, format!("found {}", t.path().display()));

        let d = Detection::of(&gone, Some(exe), "agent");
        assert!(d.installed);
        assert_eq!(d.detail, "found /usr/bin/agent on PATH");

        let d = Detection::of(&gone, None, "agent");
        assert!(!d.installed);
        assert_eq!(
            d.detail,
            format!("no {} and no `agent` on PATH", gone.display())
        );
    }
}
