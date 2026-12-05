//! The `eye` / `agent-eye` command line: argument definitions here, one module per group of
//! subcommands.

mod args;
mod ask;
mod backup;
mod board;
mod clock;
mod data;
mod decisions;
mod forget;
mod ideas;
mod loose;
mod memory;
mod night;
mod pack;
mod pick;
mod remind;
mod setup;
mod show;
mod usage;
mod usage_carried;

pub use args::{Cli, Cmd};

use crate::agents::{self, Agents};
use crate::columns;
use crate::config::{Config, UserCfg};
use crate::db::Db;
use crate::model::{Column, Session};
use crate::paths::Paths;
use crate::quiet::Quiet;
use crate::util::{home_rel, now_ms, printable};
use anyhow::Result;
use args::PickArgs;
use clap::Parser;
use serde_json::{json, Value};
use std::path::PathBuf;

/// The global flags: where eye keeps its data, and Claude Code's folder for this run.
pub(crate) struct Global {
    home: Option<PathBuf>,
    claude_dir: Option<PathBuf>,
}

/// Everything most subcommands need: paths, config, the database and the enabled agents.
pub(crate) struct Env {
    pub paths: Paths,
    pub cfg: Config,
    pub db: Db,
    pub agents: Agents,
}

impl Global {
    pub fn paths(&self) -> Result<Paths> {
        Paths::resolve(self.home.clone())
    }

    /// The config as written (created from the defaults when missing), with the command-line
    /// folder for Claude Code applied.
    pub fn config(&self, paths: &Paths) -> Result<Config> {
        let mut cfg = Config::load_or_create(&paths.config_path())?;
        if let Some(d) = &self.claude_dir {
            cfg.override_agent_dir(agents::LEGACY_ID, d.clone());
        }
        Ok(cfg)
    }

    /// The config as written, for a command that only reads: a missing one that cannot be
    /// written is the defaults.
    fn config_reading(&self, paths: &Paths) -> Result<Config> {
        let mut cfg = Config::load_reading(&paths.config_path())?;
        if let Some(d) = &self.claude_dir {
            cfg.override_agent_dir(agents::LEGACY_ID, d.clone());
        }
        Ok(cfg)
    }

    /// The config without creating it (for commands that must not write: install, doctor).
    pub fn config_read_only(&self, paths: &Paths) -> Config {
        let mut cfg = crate::install::read_config(paths);
        if let Some(d) = &self.claude_dir {
            cfg.override_agent_dir(agents::LEGACY_ID, d.clone());
        }
        cfg
    }

    /// Open the eye home (created 0700), the config and the database.
    pub fn open(&self) -> Result<Env> {
        let paths = self.paths()?;
        paths.ensure_home()?;
        let cfg = self.config(&paths)?;
        let db = Db::open(&paths.db_path())?;
        let agents = agents::enabled(&cfg);
        Ok(Env {
            paths,
            cfg,
            db,
            agents,
        })
    }

    /// Like [`Global::open`], for a command that only reads. It works where eye's folder cannot
    /// be written, as in a night run's sandbox: the folder and the config are left as they are,
    /// and the database is opened read-only (see [`Db::open_reading`]). Whatever such a command
    /// would refresh first (a scan, a back-fill) it skips when `env.db.is_read_only()`.
    pub fn open_reading(&self) -> Result<Env> {
        let paths = self.paths()?;
        if let Err(e) = paths.ensure_home() {
            if !paths.home.is_dir() {
                return Err(e);
            }
        }
        let cfg = self.config_reading(&paths)?;
        let db = Db::open_reading(&paths.db_path())?;
        let agents = agents::enabled(&cfg);
        Ok(Env {
            paths,
            cfg,
            db,
            agents,
        })
    }
}

/// The folder of a session as people read it (`~` for the home folder).
fn folder(s: &Session) -> String {
    s.cwd
        .as_deref()
        .map(|c| printable(&home_rel(c)))
        .unwrap_or_default()
}

fn session_json(s: &Session, col: Column, user: &UserCfg, agents: &Agents) -> Value {
    let remind = crate::remind::of_session(s, now_ms());
    json!({
        "id": s.id,
        "agent": s.agent,
        "title": s.title,
        "folder": s.cwd,
        "repo": s.repo_root,
        "branch": s.git_branch,
        "origin": s.origin,
        "origin_raw": s.origin_raw,
        "column": col.as_str(),
        "kind": s.kind,
        "started_at": s.started_at,
        "last_activity_at": s.last_activity_at,
        "prompt_count": s.prompt_count,
        "reply_count": s.reply_count,
        "state": s.state_line,
        "next": s.next_line().map(|n| user.as_you(&n)),
        "recap": s.recap,
        "live_status": s.live_status,
        "activity": crate::activity::summary(s, now_ms()),
        "remote_url": crate::activity::remote_url(s),
        "transcript_state": s.transcript_state,
        "parent_id": s.parent_session_id,
        "resume_cmd": agents.resume_line(s),
        "tokens": s.tokens.as_ref().map(|t| t.to_json()),
        "remind_at": remind.as_ref().map(|r| r.at),
        "remind_note": remind.as_ref().and_then(|r| r.note.as_deref()),
        "remind_due": remind.as_ref().is_some_and(|r| r.due),
    })
}

fn column_of(db: &Db, s: &Session, quiet: Quiet) -> Result<Column> {
    let has = !db.outputs_for(&s.id)?.is_empty();
    Ok(columns::compute(&columns::Input::from_session(
        s,
        has,
        now_ms(),
        quiet,
    )))
}

fn open_in_browser(url: &str) {
    if let Err(e) = crate::platform::open_url(url) {
        eprintln!("eye: could not open the browser: {e:#}");
    }
}

/// Parse the command line and run it.
pub fn run() -> Result<()> {
    let mut cli = Cli::parse();
    let cmd = cli.cmd.take().unwrap_or(Cmd::Pick(PickArgs::default()));
    let g = Global {
        home: cli.home,
        claude_dir: cli.claude_dir,
    };
    // An agent run leads a process group of its own, which Ctrl-C and SIGTERM do not reach, so
    // eye ends it on those signals. The daemon and the board take their signals themselves.
    if !matches!(
        cmd,
        Cmd::Hook { .. }
            | Cmd::Statusline { .. }
            | Cmd::Daemon { .. }
            | Cmd::Serve { .. }
            | Cmd::Board { .. }
    ) {
        agents::children::end_runs_with_eye();
    }
    match cmd {
        Cmd::Hook { event, agent } => {
            // No db, no config, no output, always success: this runs on the agent's hot path.
            if let (Ok(paths), Some(agent)) = (g.paths(), agents::for_hook(agent.as_deref())) {
                crate::hook::run(&paths, agent.as_ref(), &event, std::io::stdin());
            }
            Ok(())
        }
        Cmd::Statusline { wrap } => {
            // No config, no migration, no error: this runs on every status line refresh.
            if let Ok(paths) = g.paths() {
                let out = crate::usage::statusline::run(
                    &paths.db_path(),
                    wrap.as_deref(),
                    std::io::stdin(),
                );
                let _ = std::io::Write::write_all(&mut std::io::stdout(), out.as_bytes());
            }
            Ok(())
        }
        Cmd::Usage {
            days,
            week: _,
            month,
            by,
            by_day,
            json,
        } => usage::run(
            &g,
            days.unwrap_or(if month { 30 } else { 7 }),
            &by,
            by_day,
            json,
        ),
        Cmd::Pick(a) => pick::run(&g, &a),
        Cmd::Init { shell, key } => {
            print!(
                "{}",
                crate::pick::init_script(&shell, &key, &crate::pick::bin_name())?
            );
            Ok(())
        }
        Cmd::Scan { full, json } => show::scan(&g, full, json),
        Cmd::Find {
            words,
            limit,
            all,
            json,
        } => show::find(&g, &words, limit, all, json),
        Cmd::Decisions {
            read: Some(take), ..
        } => decisions::read_now(&g, take),
        Cmd::Decisions {
            words,
            project,
            open,
            all,
            everywhere,
            limit,
            json,
            read: None,
        } => decisions::run(
            &g,
            crate::decisions::Options {
                words,
                project,
                open,
                all,
                everywhere,
                limit,
            },
            json,
        ),
        Cmd::Memory { json, sub } => memory::run(&g, json, sub),
        Cmd::Ls {
            column,
            origin,
            all,
            limit,
            json,
        } => show::ls(&g, column.as_deref(), origin.as_deref(), all, limit, json),
        Cmd::Hide { id } => show::hide(&g, &id, true),
        Cmd::Unhide { id } => show::hide(&g, &id, false),
        Cmd::Show {
            id,
            json,
            conversation,
            n,
        } => show::show(&g, &id, json, conversation, n),
        Cmd::Resume { id, dry_run, fork } => show::resume(&g, &id, dry_run, fork),
        Cmd::Summarize {
            ids,
            all,
            dry_run,
            max,
            force,
            print_excerpt,
            json,
        } => data::summarize(&g, ids, all, dry_run, max, force, print_excerpt, json),
        Cmd::Serve { port, open } => board::serve(&g, port, open),
        Cmd::Board { sub, port, open } => board::board(&g, sub, port, open),
        Cmd::Idea(c) => ideas::run(&g, c),
        Cmd::Mark {
            args,
            current,
            next,
        } => data::mark(&g, &args, current, next.as_deref()),
        Cmd::Remind { args, note, clear } => remind::run(&g, &args, note.as_deref(), clear),
        Cmd::Loose { sub, session, json } => loose::run(&g, sub, session.as_deref(), json),
        Cmd::Clock {
            sub,
            weeks,
            json,
            brief,
        } => clock::run(&g, sub, weeks, json, brief),
        Cmd::Night { sub } => night::run(&g, sub),
        Cmd::Daemon { port, no_board } => setup::daemon(&g, port, no_board),
        Cmd::Install { a, board } => setup::install(&g, &a, board),
        Cmd::Uninstall { a, purge } => setup::uninstall(&g, &a, purge),
        Cmd::Doctor => setup::doctor(&g),
        Cmd::Restart { no_service } => setup::restart(&g, no_service),
        Cmd::Forget {
            ids,
            folder,
            transcript,
            yes,
            dry_run,
        } => forget::run(&g, &ids, folder.as_deref(), transcript, yes, dry_run),
        Cmd::Archive { id, all } => data::archive(&g, id.as_deref(), all),
        Cmd::Restore { id } => data::restore(&g, &id),
        Cmd::Backup { sub } => backup::run(&g, sub),
        Cmd::Export {
            session,
            to,
            html,
            md,
        } => pack::export(&g, session.as_deref(), to.as_deref(), html, md),
        Cmd::Import { file, yes, dry_run } => pack::import(&g, &file, yes, dry_run),
    }
}
