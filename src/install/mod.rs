//! `eye install | uninstall | doctor`: the binary, the `eye` alias and the background service (a
//! launch agent on macOS, a systemd user unit on Linux), with each agent's own hooks and skill
//! installed through its adapter. Every path can be overridden and `--dry-run` writes nothing.

mod choice;
mod package;
mod service;

pub use choice::{choose_agents, save_choice, Choice};
pub use service::{
    pause as pause_daemon, restart as restart_daemon, restarts as restarts_daemon,
    resume as resume_daemon,
};

use crate::agents::{self, Agents, Check, InstallCtx};
use crate::config::Config;
use crate::daemon;
use crate::files::write_file;
use crate::paths::Paths;
use crate::platform::service::{Manager, OldUnit, Runner, Timing, Unit};
use crate::platform::{account_home, search_path};
use crate::report::{Report, Row};
use crate::util::{find_in, now_ms, show_path, AgeStyle};
use anyhow::{Context, Result};
use package::Package;
use service::FileState;
use std::collections::HashSet;
use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};

/// The installed binary's name.
pub const BIN_NAME: &str = "agent-eye";
/// The short alias linked next to the binary.
pub const ALIAS_NAME: &str = "eye";

/// Where install, uninstall and doctor look, and what they may do.
#[derive(Debug, Clone)]
pub struct Opts {
    pub eye_home: PathBuf,
    pub bin_dir: PathBuf,
    /// The package manager whose folder `bin_dir` is, when eye runs from there and copies nothing.
    pub package: Option<Package>,
    /// Where earlier installs copied the binary (`~/.local/bin`), when `bin_dir` is a package
    /// manager's folder instead: a copy left there becomes a link to the package's binary.
    pub old_bin_dir: Option<PathBuf>,
    /// Which service manager keeps the daemon running.
    pub manager: Manager,
    /// Where the service file goes: the launch agents folder or the systemd user folder.
    pub service_dir: PathBuf,
    /// The binary to copy into `bin_dir`.
    pub exe: PathBuf,
    pub dry_run: bool,
    /// Do not run the service manager (it is only ever run for the real service folder anyway).
    pub no_service: bool,
    pub purge: bool,
    /// `install --board`: also turn the web board on.
    pub board: bool,
    /// Where the service manager's programs are looked up, when somebody gives a folder of their
    /// own (a test with stand-ins). Without it the real ones are used, and only for the real
    /// service folder.
    pub programs: Option<OsString>,
    /// How long to wait for the service manager.
    pub timing: Timing,
}

impl Opts {
    /// Options from the paths and the home folder, with the defaults for the rest.
    pub fn resolve(
        paths: &Paths,
        bin_dir: Option<PathBuf>,
        service_dir: Option<PathBuf>,
    ) -> Result<Opts> {
        let home = PathBuf::from(std::env::var_os("HOME").context("HOME is not set")?);
        let manager = Manager::current();
        let exe = std::env::current_exe().context("finding the eye binary")?;
        // Homebrew's or cargo's binary runs from their folder, so their upgrades reach the service
        // and the hooks; any other binary is copied to ~/.local/bin
        let local = home.join(".local/bin");
        let (bin_dir, package) = match bin_dir {
            Some(dir) => (dir, None),
            None => match package::owner(&exe, package::cargo_home().as_deref()) {
                Some((p, dir)) => (dir, Some(p)),
                None => (local.clone(), None),
            },
        };
        let old_bin_dir = package.and(Some(local)).filter(|d| *d != bin_dir);
        Ok(Opts {
            eye_home: paths.home.clone(),
            bin_dir,
            package,
            old_bin_dir,
            manager,
            service_dir: service_dir.unwrap_or_else(|| manager.default_dir(&home)),
            exe,
            dry_run: false,
            no_service: false,
            purge: false,
            board: false,
            programs: None,
            timing: Timing::REAL,
        })
    }
    fn eye_bin(&self) -> PathBuf {
        self.bin_dir.join(BIN_NAME)
    }
    fn alias_bin(&self) -> PathBuf {
        self.bin_dir.join(ALIAS_NAME)
    }
    /// The service file.
    fn unit(&self) -> PathBuf {
        self.service_dir.join(self.manager.file_name())
    }
    /// The service files of older installs that are there.
    fn old_units(&self) -> Vec<(PathBuf, OldUnit)> {
        self.manager
            .old_units()
            .into_iter()
            .map(|old| (self.service_dir.join(&old.file), old))
            .filter(|(file, _)| file.exists())
            .collect()
    }
    fn real_service_dir(&self) -> bool {
        account_home().is_some_and(|h| self.manager.default_dir(&h) == self.service_dir)
    }
    /// Does the installed service file run the daemon of this eye home? Another home's daemon is
    /// not ours to restart.
    fn unit_serves_home(&self) -> bool {
        let Ok(text) = std::fs::read_to_string(self.unit()) else {
            return false;
        };
        self.manager
            .serves_home(&text, &self.eye_home, account_home().as_deref())
    }
    /// Where the service manager's programs are looked up, when it may be run: never in a dry
    /// run, with `--no-service`, or for a service folder that is not the real one.
    fn service_path(&self) -> Option<OsString> {
        if self.dry_run || self.no_service {
            return None;
        }
        self.programs
            .clone()
            .or_else(|| self.real_service_dir().then(search_path))
    }
    /// Why the service manager is not run, for a message.
    fn not_run_because(&self) -> &'static str {
        if self.dry_run {
            "dry run"
        } else if self.no_service {
            "--no-service"
        } else {
            "the service folder is not the default one"
        }
    }
}

/// The config file as written (defaults when it is missing or unreadable); doctor never creates it.
pub fn read_config(paths: &Paths) -> Config {
    std::fs::read_to_string(paths.config_path())
        .ok()
        .and_then(|t| Config::parse(&t).ok())
        .unwrap_or_default()
}

// ---------- files ----------

/// The environment the daemon runs with: a `PATH` that finds the agents and eye, the eye home when
/// it is not `~/.agent-eye`, and what each agent asks for.
fn daemon_env(o: &Opts, agents: &Agents) -> Vec<(String, String)> {
    let mut path_dirs: Vec<String> = vec![];
    for dir in agents.iter().filter_map(|a| a.executable_dir()) {
        path_dirs.push(dir.to_string_lossy().into_owned());
    }
    path_dirs.push(o.bin_dir.to_string_lossy().into_owned());
    path_dirs.extend(
        crate::platform::system_path_dirs()
            .iter()
            .map(|d| d.to_string()),
    );
    let mut seen = HashSet::new();
    path_dirs.retain(|d| seen.insert(d.clone()));
    let mut env = vec![("PATH".to_string(), path_dirs.join(":"))];
    let home = std::env::var_os("HOME").map(PathBuf::from);
    if home.as_ref().map(|h| h.join(".agent-eye")) != Some(o.eye_home.clone()) {
        env.push((
            "EYE_HOME".to_string(),
            o.eye_home.to_string_lossy().into_owned(),
        ));
    }
    env.extend(agents.iter().flat_map(|a| a.daemon_env()));
    env
}

/// The service file: the launch agent's plist or the systemd unit.
pub fn unit_text(o: &Opts, agents: &Agents) -> String {
    o.manager.unit_text(&Unit {
        bin: &o.eye_bin(),
        logs: &o.eye_home.join("logs"),
        env: &daemon_env(o, agents),
    })
}

// ---------- install / uninstall ----------

/// Copy the binary into place and link the `eye` alias next to it; the row says what changed.
fn install_binary(o: &Opts) -> Result<Row> {
    let dry = o.dry_run;
    let same_exe = same_target(&o.exe, &o.eye_bin());
    let owned = o.package.map(|p| format!("{}'s", p.name()));
    let state = if same_exe || same_file(&o.exe, &o.eye_bin()) {
        owned.as_deref().unwrap_or("unchanged")
    } else {
        let existed = o.eye_bin().exists();
        if !dry {
            let bytes = std::fs::read(&o.exe)?;
            write_file(&o.eye_bin(), &bytes, 0o755)?;
        }
        match (dry, existed) {
            (false, false) => "installed",
            (false, true) => "updated",
            (true, false) => "would install",
            (true, true) => "would update",
        }
    };
    // the `eye` alias is a symlink next to the binary (it replaces an old copy of the binary); one
    // that already runs this binary, like Homebrew's own link, stays as it is
    let alias_ok = std::fs::read_link(o.alias_bin()).is_ok_and(|t| t == Path::new(BIN_NAME))
        || same_target(&o.alias_bin(), &o.eye_bin());
    if !dry && !alias_ok {
        let a = o.alias_bin();
        if a.symlink_metadata().is_ok() {
            std::fs::remove_file(&a)?;
        }
        std::os::unix::fs::symlink(BIN_NAME, &a)?;
    }
    let link = match (alias_ok, dry) {
        (true, _) => "",
        (false, false) => " (linked)",
        (false, true) => " (would link)",
    };
    let mut text = format!(
        "{} ({state}), {ALIAS_NAME} -> {BIN_NAME}{link}",
        show_path(&o.eye_bin())
    );
    if let Some(note) = relink_old_copy(o)? {
        text.push_str(&format!("; {note}"));
    }
    Ok(Row::new("binary", text))
}

/// A copy an earlier install left in `~/.local/bin` becomes a link to the package manager's binary:
/// sessions already running keep calling the path their hooks had, and a `PATH` that finds that
/// folder first must not run an old version.
fn relink_old_copy(o: &Opts) -> Result<Option<String>> {
    let Some(dir) = &o.old_bin_dir else {
        return Ok(None);
    };
    let old = dir.join(BIN_NAME);
    if !old
        .symlink_metadata()
        .is_ok_and(|m| m.file_type().is_file())
    {
        return Ok(None);
    }
    if !o.dry_run {
        let tmp = dir.join(format!(".{BIN_NAME}.link"));
        let _ = std::fs::remove_file(&tmp);
        std::os::unix::fs::symlink(o.eye_bin(), &tmp)?;
        std::fs::rename(&tmp, &old)?;
    }
    let verb = if o.dry_run { "would link" } else { "now links" };
    Ok(Some(format!(
        "the older copy {} {verb} to it",
        show_path(&old)
    )))
}

/// Do these two paths end at the same file, after every link?
fn same_target(a: &Path, b: &Path) -> bool {
    matches!(
        (std::fs::canonicalize(a), std::fs::canonicalize(b)),
        (Ok(x), Ok(y)) if x == y
    )
}

/// Are these two files the same bytes?
fn same_file(a: &Path, b: &Path) -> bool {
    let (Ok(ma), Ok(mb)) = (std::fs::metadata(a), std::fs::metadata(b)) else {
        return false;
    };
    ma.len() == mb.len() && matches!((std::fs::read(a), std::fs::read(b)), (Ok(x), Ok(y)) if x == y)
}

/// Turn the board on when asked, and say how it stands.
fn board_row(o: &Opts) -> Result<Row> {
    let cfg_path = o.eye_home.join("config.toml");
    let cfg = std::fs::read_to_string(&cfg_path)
        .ok()
        .and_then(|t| Config::parse(&t).ok())
        .unwrap_or_default();
    let turning_on = o.board && !cfg.board.enabled;
    if turning_on && !o.dry_run {
        crate::config::write_board_enabled(&cfg_path, true)?;
    }
    let text = if o.board || cfg.board.enabled {
        let lead = match (turning_on, o.dry_run) {
            (true, true) => "would turn on",
            (true, false) => "turned on",
            (false, _) => "on",
        };
        format!(
            "{lead}: http://127.0.0.1:{}/ (`{} board` prints a link that opens it)",
            cfg.board.port,
            crate::pick::bin_name()
        )
    } else {
        format!(
            "off (turn it on with `{} board on`)",
            crate::pick::bin_name()
        )
    };
    Ok(Row::new("board", text))
}

/// Install the binary, the alias, each agent's hooks and skill, and the background service.
/// Nothing is written when an agent says its files are not in a state eye can edit safely.
pub fn install(o: &Opts, agents: &Agents) -> Result<Report> {
    let mut rep = Report::default();
    let dry = o.dry_run;
    let eye_bin = o.eye_bin();
    let ctx = InstallCtx {
        eye_bin: &eye_bin,
        dry_run: dry,
    };
    for a in agents.iter() {
        a.preflight(&ctx)?;
    }

    rep.push(install_binary(o)?);
    for a in agents.iter() {
        rep.extend(a.install(&ctx)?);
    }

    // the background service
    let unit = unit_text(o, agents);
    let existed = o.unit().exists();
    let unit_same = std::fs::read_to_string(o.unit()).is_ok_and(|t| t == unit);
    let state = match (existed, unit_same) {
        (_, true) => FileState::Unchanged,
        (false, false) => FileState::Added,
        (true, false) => FileState::Updated,
    };
    if !dry {
        std::fs::create_dir_all(o.eye_home.join("logs"))?;
        if !unit_same {
            write_file(&o.unit(), unit.as_bytes(), 0o644)?;
        }
    }
    // a service of an older install is stopped, and waited for, before the new one is loaded
    let mut retired = false;
    let mut older = vec![];
    for (file, old) in o.old_units() {
        if dry {
            older.push(format!("would remove the older {}", show_path(&file)));
            continue;
        }
        if let Some(path) = o.service_path() {
            let run = Runner {
                path: &path,
                timing: o.timing,
            };
            match o.manager.retire(&run, &old) {
                Ok(was_loaded) => retired |= was_loaded,
                Err(why) => {
                    older.push(format!("could not stop the older {} ({why})", old.name));
                    rep.failed = true;
                    continue;
                }
            }
        }
        std::fs::remove_file(&file)?;
        older.push(format!("removed the older {}", show_path(&file)));
    }
    let said = service::start(o, !unit_same || retired, state);
    rep.failed |= !said.ok;
    let mut text = said.text;
    for note in older {
        text.push_str(&format!("; {note}"));
    }
    rep.push(Row::new(service::AREA, text));

    rep.push(board_row(o)?);
    Ok(rep)
}

/// Remove what `install` added. `agents` should be every known agent, enabled or not: hooks stay
/// behind in an agent's files when it is switched off after installing.
pub fn uninstall(o: &Opts, agents: &Agents) -> Result<Report> {
    let mut rep = Report::default();
    let dry = o.dry_run;
    let remove = if dry { "would remove" } else { "removed" };
    if o.purge {
        // A mistyped EYE_HOME must not turn --purge into "delete my home folder".
        let holds_home = [account_home(), std::env::var_os("HOME").map(PathBuf::from)]
            .into_iter()
            .flatten()
            .any(|h| h.starts_with(&o.eye_home));
        anyhow::ensure!(
            !holds_home,
            "refusing to delete {}: it holds your home folder, so it is not eye's data folder",
            o.eye_home.display()
        );
        // ... nor a folder that is not eye's at all (EYE_HOME left set to a project, say)
        anyhow::ensure!(
            !o.eye_home.exists()
                || ["eye.db", "config.toml"]
                    .iter()
                    .any(|f| o.eye_home.join(f).is_file()),
            "refusing to delete {}: it holds neither eye.db nor config.toml, so it is not eye's data folder",
            o.eye_home.display()
        );
    }

    // the daemon: stopped, and waited for, before its files go
    let said = service::stop(o);
    rep.failed |= !said.ok;
    let mut text = vec![said.text];
    let old_units = o.old_units();
    let mut kept = vec![];
    if let Some(path) = o.service_path() {
        let run = Runner {
            path: &path,
            timing: o.timing,
        };
        for (file, old) in &old_units {
            if let Err(why) = o.manager.retire(&run, old) {
                text.push(format!("could not stop the older {} ({why})", old.name));
                rep.failed = true;
                kept.push(file.clone());
            }
        }
    }
    let what = o.manager.what();
    let mut gone = vec![];
    for (name, p) in std::iter::once((what.to_string(), o.unit())).chain(
        old_units
            .into_iter()
            .filter(|(f, _)| !kept.contains(f))
            .map(|(f, _)| (format!("older {what}"), f)),
    ) {
        if p.symlink_metadata().is_ok() {
            if !dry {
                std::fs::remove_file(&p)?;
            }
            gone.push(format!("{remove} {}", show_path(&p)));
        } else if name == what {
            gone.push(format!("{what} file not there"));
        }
    }
    if let Some(path) = o.service_path() {
        let run = Runner {
            path: &path,
            timing: o.timing,
        };
        // harmless when it fails: systemd forgets the removed unit at its next reload
        let _ = o.manager.forget(&run);
    }
    text.extend(gone);
    rep.push(Row::new(service::AREA, text.join(", ")));

    // the binary and the alias. A package manager's binary is its own to remove, and so is
    // Homebrew's `eye` link; the links eye made go.
    let owner = package::owner(&o.eye_bin(), package::cargo_home().as_deref()).map(|(p, _)| p);
    let mut present = vec![];
    if owner.is_none() {
        present.push(o.eye_bin());
    }
    if owner != Some(Package::Homebrew) {
        present.push(o.alias_bin());
    }
    if let Some(dir) = &o.old_bin_dir {
        let old = dir.join(BIN_NAME);
        if std::fs::read_link(&old).is_ok_and(|t| t == o.eye_bin()) {
            present.push(old);
            let alias = dir.join(ALIAS_NAME);
            if std::fs::read_link(&alias).is_ok_and(|t| t == Path::new(BIN_NAME)) {
                present.push(alias);
            }
        }
    }
    present.retain(|p| p.symlink_metadata().is_ok());
    for p in &present {
        if !dry {
            std::fs::remove_file(p)?;
        }
    }
    // each path in full, then only the name of one in the same folder as the one before it
    let mut names = vec![];
    for (i, p) in present.iter().enumerate() {
        let same_dir = i > 0 && present[i - 1].parent() == p.parent();
        names.push(match p.file_name().filter(|_| same_dir) {
            Some(n) => n.to_string_lossy().into_owned(),
            None => show_path(p),
        });
    }
    let mut binary = vec![];
    if let Some(p) = owner {
        binary.push(format!(
            "kept {} (`{}` removes it)",
            show_path(&o.eye_bin()),
            p.remove_hint()
        ));
    }
    if !names.is_empty() {
        binary.push(format!("{remove} {}", names.join(", ")));
    }
    if binary.is_empty() {
        binary.push(format!("not there ({})", show_path(&o.eye_bin())));
    }
    rep.push(Row::new("binary", binary.join("; ")));

    let eye_bin = o.eye_bin();
    let ctx = InstallCtx {
        eye_bin: &eye_bin,
        dry_run: dry,
    };
    for a in agents.iter() {
        rep.extend(a.uninstall(&ctx)?);
    }
    rep.push(Row::new(
        "data",
        if o.purge {
            if !dry && o.eye_home.exists() {
                std::fs::remove_dir_all(&o.eye_home)?;
            }
            format!(
                "{} {}",
                if dry { "would delete" } else { "deleted" },
                show_path(&o.eye_home)
            )
        } else {
            format!("kept {} (use --purge to delete it)", show_path(&o.eye_home))
        },
    ));
    Ok(rep)
}

// ---------- doctor ----------

/// Is eye on `PATH`, as `agent-eye` or as the `eye` alias? Either is enough to run it.
fn path_check(bin_dir: &Path, path: Option<&std::ffi::OsStr>) -> Check {
    let find = |name: &str| path.and_then(|p| find_in(name, p));
    match (find(BIN_NAME), find(ALIAS_NAME)) {
        (Some(p), Some(_)) => Check::ok(format!(
            "{BIN_NAME} and {ALIAS_NAME} are on PATH ({})",
            p.display()
        )),
        (Some(p), None) => Check::ok(format!(
            "{BIN_NAME} is on PATH ({}); {ALIAS_NAME} is not",
            p.display()
        )),
        (None, Some(p)) => Check::ok(format!(
            "{ALIAS_NAME} is on PATH ({}); {BIN_NAME} is not",
            p.display()
        )),
        (None, None) => Check::warn(format!(
            "neither {BIN_NAME} nor {ALIAS_NAME} is on PATH (add {} to PATH)",
            bin_dir.display()
        )),
    }
}

/// Is the service manager running the service? Asked only with a search path (see `service_path`)
/// and when the service file is there; a manager with no way to ask is not asked.
fn service_check(o: &Opts, unit_there: bool, path: Option<&OsStr>) -> Option<Check> {
    let step = o.manager.status()?;
    let (active, state) = step.read(path.filter(|_| unit_there)?)?;
    Some(if active {
        Check::ok(format!("the {} is active", o.manager.what()))
    } else {
        Check::warn(format!(
            "the {} is {} (checked with `{step}`)",
            o.manager.what(),
            if state.is_empty() {
                "not reachable"
            } else {
                &state
            }
        ))
    })
}

/// Checks that everything eye relies on is in place: the binary, the service, the daemon, the
/// hooks of each enabled agent and whether the files they write still parse. Changes nothing.
pub fn doctor(o: &Opts, paths: &Paths, cfg: &Config, agents: &Agents) -> Vec<Check> {
    let mut out: Vec<Check> = vec![];
    out.push(path_check(&o.bin_dir, std::env::var_os("PATH").as_deref()));
    let unit = o.unit().exists();
    out.push(Check {
        ok: unit,
        msg: if unit {
            format!("{} file present ({})", o.manager.what(), o.unit().display())
        } else {
            format!("{} file missing ({})", o.manager.what(), o.unit().display())
        },
    });
    match daemon::running_pid(paths) {
        Some(pid) => out.push(Check::ok(format!("daemon alive (pid {pid})"))),
        None => out.push(Check::warn(format!(
            "daemon not running ({} daemon, or {})",
            crate::pick::bin_name(),
            o.manager.start_hint()
        ))),
    }
    out.extend(service_check(o, unit, o.service_path().as_deref()));
    let board = &cfg.board;
    out.push(Check::ok(if board.enabled {
        format!("board: on at http://127.0.0.1:{}", board.port)
    } else {
        format!(
            "board: off (optional; `{} board on`)",
            crate::pick::bin_name()
        )
    }));
    out.push(Check::ok(crate::remind::notices::describe(
        crate::remind::notices::is_on(paths, cfg.remind.notify),
        crate::remind::notices::available(),
    )));
    let eye_bin = o.eye_bin();
    let ctx = InstallCtx {
        eye_bin: &eye_bin,
        dry_run: true,
    };
    if agents.is_empty() {
        out.push(Check::warn(
            "no agent is enabled, so there is nothing to follow (see [agents] enabled in config.toml)",
        ));
    }
    for id in agents::unknown_ids(cfg) {
        out.push(Check::warn(format!(
            "[agents] enabled names '{id}', which this build does not know"
        )));
    }
    for a in agents.iter() {
        out.push(Check::ok(format!("agent: {} ({})", a.name(), a.id())));
        out.extend(a.doctor(&ctx));
    }
    if let Some(a) = agents.summary_agent(cfg) {
        if cfg.summary.enabled {
            out.push(Check::ok(format!("summaries are written by {}", a.name())));
        }
    } else if cfg.summary.enabled && !cfg.summary.agent.trim().is_empty() {
        out.push(Check::warn(format!(
            "[summary] agent is '{}', which is not enabled; no summaries are written",
            cfg.summary.agent
        )));
    }
    let last = crate::db::Db::open(&paths.db_path())
        .ok()
        .and_then(|d| d.meta_get("last_hook_ts").ok().flatten())
        .and_then(|v| v.parse::<i64>().ok());
    match last {
        Some(t) => {
            let age = (now_ms() - t) / 1000;
            out.push(Check {
                ok: age < 24 * 3600,
                msg: format!(
                    "last hook event {}",
                    crate::util::age(now_ms(), t, AgeStyle::Ago)
                ),
            });
        }
        None => out.push(Check::warn("no hook event received yet")),
    }
    out
}

#[cfg(test)]
mod tests;
