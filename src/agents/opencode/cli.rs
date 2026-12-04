//! Things eye asks the `opencode` program to do: export, import and delete a session. OpenCode
//! owns its database, so eye never writes it. Every command is locked down the same way
//! (`lockdown.rs`).

use super::{lockdown, store, OpenCode};
use crate::agents::headless::{self, Exit};
use anyhow::{Context, Result};
use serde_json::Value;
use std::collections::HashMap;
use std::path::Path;
use std::process::Command;
use std::sync::{LazyLock, Mutex};
use std::time::Duration;

const TIMEOUT: Duration = Duration::from_secs(60);
/// What listing the models may take: the board waits for it when the gear opens.
const LIST_TIMEOUT: Duration = Duration::from_secs(10);

/// What `opencode models` listed, per program: asked once, kept until eye restarts.
static LISTED: LazyLock<Mutex<HashMap<String, Vec<String>>>> = LazyLock::new(Mutex::default);

impl OpenCode {
    /// The variables that point `opencode` at the folders this adapter reads, so a data or config
    /// folder that is not the usual one is the one the program uses too.
    pub(super) fn env(&self) -> Vec<(String, String)> {
        let mut v = vec![];
        for (dir, var) in [
            (&self.dir, "XDG_DATA_HOME"),
            (&self.config_dir, "XDG_CONFIG_HOME"),
        ] {
            if dir.file_name().is_some_and(|n| n == "opencode") {
                if let Some(p) = dir.parent() {
                    v.push((var.to_string(), p.to_string_lossy().into_owned()));
                }
            }
        }
        v
    }

    /// `opencode <args>` as eye runs every OpenCode command: with this adapter's folders, the
    /// locked-down config and switches, and a private server (`--standalone`), so eye never starts
    /// or uses OpenCode's background service.
    pub(super) fn command(&self, args: &[&str]) -> Command {
        let mut cmd = Command::new(self.executable_path());
        cmd.args(args)
            .arg("--standalone")
            .envs(self.env())
            .env(lockdown::CONFIG_VAR, lockdown::config(&[]))
            .envs(lockdown::ENV);
        cmd
    }

    /// Run `opencode <args>` in `cwd`; its stdout. A run that takes more than a minute is stopped.
    pub(super) fn output(&self, args: &[&str], cwd: Option<&Path>) -> Result<String> {
        let mut cmd = self.command(args);
        if let Some(c) = cwd {
            cmd.current_dir(c);
        }
        to_end(cmd, args)
    }

    /// The model names `opencode models` lists, best-effort: none when it cannot say. Asked once
    /// per program, in OpenCode's config folder (OpenCode makes a project for the folder a command
    /// starts in, and that one is its own), and kept.
    pub(super) fn models_listed(&self) -> Vec<String> {
        let exe = self.executable_path();
        if let Some(names) = LISTED.lock().unwrap_or_else(|e| e.into_inner()).get(&exe) {
            return names.clone();
        }
        let mut cmd = self.command(&["models"]);
        if self.config_dir.is_dir() {
            cmd.current_dir(&self.config_dir);
        }
        let names = headless::run(cmd, None, LIST_TIMEOUT)
            .ok()
            .flatten()
            .filter(|r| Exit::Success.accepts(r))
            .map(|r| models_in(&r.stdout_text()))
            .unwrap_or_default();
        LISTED
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(exe, names.clone());
        names
    }

    /// The names of the MCP servers OpenCode's config declares for a run in `dir`, read by OpenCode
    /// itself (`opencode debug config`); an error when it cannot say.
    pub(super) fn mcp_servers(&self, dir: &Path) -> Result<Vec<String>> {
        lockdown::mcp_names(&self.output(&["debug", "config"], Some(dir))?)
    }

    /// Delete a session through OpenCode, asked in `dir` (OpenCode makes a project for the folder
    /// any command starts in); nothing is said when it cannot.
    pub(super) fn delete_session(&self, id: &str, dir: &Path) {
        let _ = self.output(&["session", "delete", id], Some(dir));
    }

    /// Delete the sessions a question made in `dir` when its own events did not name them: those
    /// with its `title` (unique to the question), from the project's session list. Other questions'
    /// sessions in the same folder are left alone.
    pub(super) fn delete_ask_sessions(&self, dir: &Path, title: &str) {
        let Ok(list) = self.output(&["session", "list"], Some(dir)) else {
            return;
        };
        for id in titled(&list, title) {
            self.delete_session(id, dir);
        }
    }

    /// What `opencode session export` says of a session of the database `path` names.
    pub(super) fn export_native(&self, id: &str) -> Option<Value> {
        let out = self.output(&["session", "export", id], None).ok()?;
        let v: Value = serde_json::from_str(out.trim()).ok()?;
        (v.get("info").is_some() && v.get("messages").is_some()).then_some(v)
    }

    /// Put an exported session back with `opencode session import`, in the folder it had when that
    /// is still there. The session keeps its id.
    pub(super) fn import_native(&self, native: &Value, tmp: &Path) -> Result<()> {
        let dir = native
            .pointer("/info/location/directory")
            .and_then(Value::as_str)
            .filter(|d| Path::new(d).is_dir())
            .map(String::from);
        crate::files::write_file(tmp, &serde_json::to_vec(native)?, 0o600)?;
        let tmp_s = tmp.to_string_lossy().into_owned();
        let mut args = vec!["session", "import", tmp_s.as_str()];
        if let Some(d) = dir.as_deref() {
            args.extend(["--directory", d]);
        }
        let r = self.output(&args, None);
        let _ = std::fs::remove_file(tmp);
        r.map(drop)
    }

    /// Is the session of the database path `dest` known to OpenCode (and eye's reading of it)?
    pub(super) fn has_session(&self, dest: &Path) -> bool {
        store::exists(dest)
    }
}

/// The model names in what `opencode models` prints: one `provider/model` per line, the free ones
/// first (they are what a summary defaults to).
pub(super) fn models_in(out: &str) -> Vec<String> {
    let names = out
        .lines()
        .map(str::trim)
        .filter(|m| m.contains('/') && !m.contains(char::is_whitespace));
    let (free, rest): (Vec<&str>, Vec<&str>) = names.partition(|m| m.ends_with("-free"));
    let mut out: Vec<String> = vec![];
    for m in free.into_iter().chain(rest) {
        if !out.iter().any(|o| o == m) {
            out.push(m.to_string());
        }
    }
    out
}

/// The ids of the sessions titled `title` in what `opencode session list` prints: one line per
/// session, `id<TAB>title<TAB>updated`, archived sessions included (seen on 2.3.2).
pub(super) fn titled<'a>(list: &'a str, title: &str) -> Vec<&'a str> {
    list.lines()
        .filter_map(|line| {
            let mut f = line.split('\t');
            match (f.next(), f.next()) {
                (Some(id), Some(t)) if t.trim() == title => Some(id.trim()),
                _ => None,
            }
        })
        .collect()
}

/// Run an `opencode <args>` command to its end; its stdout. One that takes more than a minute is
/// stopped.
fn to_end(cmd: Command, args: &[&str]) -> Result<String> {
    let run = headless::run(cmd, None, TIMEOUT)?.with_context(|| {
        format!(
            "`opencode {}` timed out",
            args.first().copied().unwrap_or("")
        )
    })?;
    anyhow::ensure!(
        Exit::Success.accepts(&run),
        "`opencode {}` failed ({}): {}",
        args.join(" "),
        run.status,
        crate::util::head_chars(run.stderr_text().trim(), 300)
    );
    Ok(run.stdout_text())
}

/// The names of the MCP servers a run of `exe` in `dir` would start when it keeps the project's
/// config and eye's own environment, as a night run does: read by OpenCode itself, with updates
/// off; an error when it cannot say.
pub fn mcp_servers_for_run(exe: &str, dir: &Path) -> Result<Vec<String>> {
    let args = ["debug", "config", "--standalone"];
    let mut cmd = Command::new(exe);
    cmd.args(args)
        .current_dir(dir)
        .env(lockdown::CONFIG_VAR, lockdown::config(&[]))
        .envs([lockdown::NO_UPDATE]);
    lockdown::mcp_names(&to_end(cmd, &args)?)
}
