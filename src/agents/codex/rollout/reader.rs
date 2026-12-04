//! A rollout file read, line by line, into a [`Delta`].

use super::event::{exit_code, read_line, Event, Tool, Usage};
use super::patch::{file_dirs, patch_dirs};
use crate::agents::append_only::for_each_line;
use crate::agents::codex::background::Tracker;
use crate::agents::codex::tools::Tools;
use crate::agents::codex::turns::Turns;
use crate::agents::codex::usage::{limits_of, Steps};
use crate::agents::codex::work::work_event;
use crate::agents::outputs::{
    commit_message, commit_sha, dir_ignored, is_git_commit, push_output, scan_jira,
    scan_jira_branch, scan_jira_urls, scan_pr, Seen,
};
use crate::agents::{Delta, ParseOpts, PROMPTS_CAP, REPLIES_CAP};
use crate::model::Tokens;
use crate::util::{head_chars, iso_to_ms, tail_chars, trim_front_bytes};
use anyhow::Result;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::path::Path;

const MSG_CAP: usize = 12_000;

/// Tool calls whose result is still to come that are remembered between two reads.
const PENDING_CAP: usize = 64;

/// What a read hands to the next one: the folder and the token total it ended with, and the
/// `git commit` calls whose result has not been read yet.
#[derive(Debug, Default, Serialize, Deserialize)]
pub(super) struct Carry {
    pub(super) cwd: Option<String>,
    pub(super) total: Option<Usage>,
    /// The model the last turn named, for usage by day.
    #[serde(default)]
    pub(super) model: Option<String>,
    pub(super) commits: Vec<(String, Option<String>)>,
    /// The state of the background shells (see `background`).
    #[serde(default)]
    pub(super) background: Option<Value>,
    /// The open turn and the reasoning total (see `turns`).
    #[serde(default)]
    pub(super) turns: Option<Value>,
    /// The tool calls still waiting for their output (see `tools`).
    #[serde(default)]
    pub(super) tools: Option<Value>,
}

/// What reading a file found.
pub struct Parsed {
    pub delta: Delta,
    /// The read went on from an earlier one and met something it cannot add to that (the folder
    /// of the session changed, the token total went down): read the whole file again.
    pub restart: bool,
}

/// Turns the lines of one rollout into a [`Delta`].
pub struct Reader<'a> {
    d: Delta,
    seen: Seen,
    session_id: &'a str,
    ignore_dirs: &'a [String],
    resumed: bool,
    meta_seen: bool,
    cwd: Option<String>,
    before: Option<Usage>,
    total: Option<Usage>,
    steps: Steps,
    commits: HashMap<String, Option<String>>,
    order: Vec<String>,
    background: Tracker,
    turns: Turns,
    tools: Tools,
    restart: bool,
}

impl<'a> Reader<'a> {
    /// A reader for the rollout of `session_id`. With `resumed` the earlier read's `carry` is
    /// what this one goes on from.
    pub fn new(session_id: &'a str, opts: &'a ParseOpts, resumed: bool) -> Reader<'a> {
        let carry: Carry = opts
            .carry
            .filter(|_| resumed)
            .and_then(|v| serde_json::from_value(v.clone()).ok())
            .unwrap_or_default();
        let background = Tracker::resume(carry.background.as_ref());
        Reader {
            d: Delta::default(),
            seen: Seen::new(),
            session_id,
            ignore_dirs: opts.ignore_dirs,
            resumed,
            meta_seen: false,
            cwd: carry.cwd,
            before: carry.total,
            total: None,
            steps: Steps::resume(carry.total, carry.model),
            order: carry.commits.iter().map(|(k, _)| k.clone()).collect(),
            commits: carry.commits.into_iter().collect(),
            background,
            turns: Turns::resume(carry.turns.as_ref()),
            tools: Tools::resume(carry.tools.as_ref()),
            restart: false,
        }
    }

    /// Take in one line of the file.
    pub fn line(&mut self, line: &[u8]) {
        self.d.lines += 1;
        let Some((v, event)) = read_line(line) else {
            return;
        };
        let ts = v
            .get("timestamp")
            .and_then(Value::as_str)
            .and_then(iso_to_ms);
        if let Some(t) = ts {
            self.d.first_ts = Some(self.d.first_ts.map_or(t, |x| x.min(t)));
            self.d.last_ts = Some(self.d.last_ts.map_or(t, |x| x.max(t)));
        }
        if let Some(e) = ts.and_then(|t| work_event(&event, t)) {
            self.d.events.push(e);
        }
        if let Some(t) = ts {
            self.turns.line(&v, &event, t);
        }
        let ts = ts.unwrap_or(0);
        self.tools.line(&v, &event, ts);
        self.background.line(&v);
        self.steps.context(&v);
        if let Some(l) = limits_of(&v, ts) {
            self.d.limits = Some(l);
        }
        match event {
            Event::Meta {
                id,
                cwd,
                branch,
                origin,
            } => self.meta(id, cwd, branch, origin),
            Event::Turn { cwd: Some(c) } => {
                if self.resumed && self.cwd.as_deref().is_some_and(|x| x != c) {
                    self.restart = true;
                }
                self.cwd = Some(c);
            }
            Event::Prompt(p) => self.prompt(&p, ts),
            Event::Reply(t) => self.reply(&t, ts),
            Event::Call { id, tool } => self.call(id, tool, ts),
            Event::Output { call_id, text } => self.output(&call_id, &text, ts),
            Event::Done { tool, output, exit } => self.done(tool, &output, exit, ts),
            Event::Total(u) => {
                self.total = Some(u);
                self.d.usage_msgs.extend(self.steps.step(u, ts));
            }
            Event::Turn { cwd: None } | Event::Compacted | Event::Other => {}
        }
    }

    /// The session's own meta line (a legacy fork can carry its parent's too).
    fn meta(
        &mut self,
        id: Option<String>,
        cwd: Option<String>,
        branch: Option<String>,
        origin: Option<String>,
    ) {
        if self.meta_seen || id.is_some_and(|i| i != self.session_id) {
            return;
        }
        self.meta_seen = true;
        self.d.origin_raw = origin;
        if self.cwd.is_none() {
            self.cwd = cwd;
        }
        if let Some(b) = branch {
            scan_jira_branch(&mut self.d, &b);
            self.d.branch = Some(b);
        }
    }

    fn prompt(&mut self, p: &str, ts: i64) {
        let d = &mut self.d;
        d.prompt_count += 1;
        for pre in scan_jira(d, &mut self.seen, p, ts) {
            d.jira_prompt_prefixes.insert(pre);
        }
        let p = head_chars(p, MSG_CAP);
        if d.first_prompt.is_none() {
            d.first_prompt = Some(head_chars(&p, 2_000));
        }
        d.last_user_text = Some(head_chars(&p, 1_500));
        d.prompts_text.push_str(&p);
        d.prompts_text.push('\n');
        if d.prompts_text.len() > PROMPTS_CAP * 2 {
            trim_front_bytes(&mut d.prompts_text, PROMPTS_CAP);
        }
    }

    fn reply(&mut self, t: &str, ts: i64) {
        let d = &mut self.d;
        d.reply_count += 1;
        scan_jira(d, &mut self.seen, t, ts);
        scan_pr(d, &mut self.seen, t, ts);
        d.last_assistant_text = Some(tail_chars(t, 1_500));
        d.replies_text.push_str(&head_chars(t, MSG_CAP));
        d.replies_text.push('\n');
        if d.replies_text.len() > REPLIES_CAP * 2 {
            trim_front_bytes(&mut d.replies_text, REPLIES_CAP);
        }
    }

    /// A tool call whose result is still to come.
    fn call(&mut self, id: String, tool: Tool, ts: i64) {
        match tool {
            Tool::Shell(cmd) => {
                self.scan_command(&cmd, ts);
                if is_git_commit(&cmd) {
                    self.commits.insert(id.clone(), commit_message(&cmd));
                    self.order.push(id);
                }
            }
            Tool::Patch(patch) => self.touched(patch_dirs(&patch, self.cwd.as_deref())),
            Tool::Script(calls) => {
                for tool in calls {
                    self.call(id.clone(), tool, ts);
                }
            }
            Tool::Files(_) | Tool::Named(_) | Tool::Other => {}
        }
    }

    fn output(&mut self, call_id: &str, text: &str, ts: i64) {
        if let Some(message) = self.commits.remove(call_id) {
            self.committed(message, text, exit_code(text), ts);
        }
        self.scan_result(text, ts);
    }

    /// A tool call that comes with its result.
    fn done(&mut self, tool: Tool, output: &str, exit: Option<i64>, ts: i64) {
        match tool {
            Tool::Shell(cmd) => {
                self.scan_command(&cmd, ts);
                if is_git_commit(&cmd) {
                    self.committed(commit_message(&cmd), output, exit, ts);
                }
                self.scan_result(output, ts);
            }
            Tool::Files(files) => {
                let files: Vec<&str> = files.iter().map(String::as_str).collect();
                self.touched(file_dirs(&files, self.cwd.as_deref()));
            }
            Tool::Named(_) => self.scan_result(output, ts),
            Tool::Patch(_) | Tool::Script(_) | Tool::Other => {}
        }
    }

    /// What a command line mentions: Jira keys and sites.
    fn scan_command(&mut self, cmd: &str, ts: i64) {
        scan_jira(&mut self.d, &mut self.seen, cmd, ts);
        scan_jira_urls(&mut self.d, cmd);
    }

    /// What a command printed: pull requests and Jira sites.
    fn scan_result(&mut self, text: &str, ts: i64) {
        scan_pr(&mut self.d, &mut self.seen, text, ts);
        scan_jira_urls(&mut self.d, text);
    }

    /// A `git commit` that ended with `exit` (None: not said) and printed `text`.
    fn committed(&mut self, message: Option<String>, text: &str, exit: Option<i64>, ts: i64) {
        // Without a summary line (`git commit -q`) a command that exited 0 still committed.
        let sha = commit_sha(text);
        let committed = match exit {
            Some(code) => code == 0,
            None => sha.is_some(),
        };
        if committed {
            let value = sha.unwrap_or_else(|| message.clone().unwrap_or("commit".into()));
            push_output(
                &mut self.d,
                &mut self.seen,
                "commit",
                value,
                None,
                message,
                ts,
            );
        }
    }

    /// Folders a tool call wrote in.
    fn touched(&mut self, dirs: Vec<String>) {
        for dir in dirs {
            if !dir_ignored(&dir, self.ignore_dirs) {
                *self.d.folders.entry(dir).or_insert(0) += 1;
            }
        }
    }

    /// The delta of what was read; the file was read from `from` up to `end`.
    pub fn finish(mut self, from: u64, end: u64) -> Parsed {
        let mut restart = self.restart;
        self.d.usage = match (self.total, self.before) {
            (Some(now), Some(before)) => now.since(&before).map_or_else(
                || {
                    restart = true;
                    Tokens::default()
                },
                |added| added.tokens(),
            ),
            (Some(now), None) => now.tokens(),
            (None, _) => Tokens::default(),
        };
        self.order.retain(|k| self.commits.contains_key(k));
        let skip = self.order.len().saturating_sub(PENDING_CAP);
        self.d.signals = Some(self.background.signals());
        let (turn_events, turns_carry) = self.turns.finish();
        self.d.turns = turn_events;
        let (tool_calls, tools_carry) = self.tools.finish();
        self.d.tool_calls = tool_calls;
        let carry = Carry {
            turns: turns_carry,
            tools: tools_carry,
            cwd: self.cwd.clone(),
            background: self.background.state(),
            total: self.total.or(self.before),
            model: self.steps.model.clone(),
            commits: self
                .order
                .iter()
                .skip(skip)
                .filter_map(|k| Some((k.clone(), self.commits.get(k)?.clone())))
                .collect(),
        };
        let d = &mut self.d;
        d.carry = serde_json::to_value(carry).ok();
        d.session_id = Some(self.session_id.to_string());
        d.cwd = self.cwd;
        trim_front_bytes(&mut d.prompts_text, PROMPTS_CAP);
        trim_front_bytes(&mut d.replies_text, REPLIES_CAP);
        d.marker = end.to_string();
        d.bytes_read = end - from;
        Parsed {
            delta: self.d,
            restart,
        }
    }
}

/// Read the rollout at `path` from byte offset `from`. `resumed` says the read goes on from an
/// earlier one.
pub fn parse_file(
    path: &Path,
    from: u64,
    session_id: &str,
    opts: &ParseOpts,
    resumed: bool,
) -> Result<Parsed> {
    let mut r = Reader::new(session_id, opts, resumed);
    let end = for_each_line(path, from, |l| r.line(l))?;
    Ok(r.finish(from, end))
}

/// The thread's token total at the end of the rollout at `path` (a sub-agent's: nothing else is
/// read from it).
pub fn last_total(path: &Path) -> Result<Usage> {
    let mut total = Usage::default();
    for_each_line(path, 0, |line| {
        if !line.windows(11).any(|w| w == b"token_usage") {
            return;
        }
        if let Some((_, Event::Total(u))) = read_line(line) {
            total = u;
        }
    })?;
    Ok(total)
}
