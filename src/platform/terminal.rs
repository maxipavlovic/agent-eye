//! Where a resume command goes, and how a terminal window is opened for it.
//!
//! `[board] resume` is a wish (`auto`, `iterm`, `terminal`, `copy`); a [`Target`] is what that wish
//! comes to on this machine, worked out once per request, so the label the board shows (ITERM,
//! TERMINAL, COPY) is always what really happens.
//!
//! - macOS, `terminal`: the command goes into a `.command` file under eye's `tmp/` and `open` runs
//!   it, which macOS hands to the app for `.command` files (Terminal.app unless it was changed).
//! - macOS, `iterm`: iTerm2 types the command into a new tab; one too long to type goes into a
//!   `.command` file the same way, and the tab reads it (`ITERM_LINE`).
//! - Linux, `terminal`: the first of `xdg-terminal-exec`, `x-terminal-emulator` and `$TERMINAL`
//!   runs `sh -c <command>` in a new window.
//! - `auto` picks iTerm2 on macOS when it is installed, else the terminal above; on Linux it picks
//!   the terminal only when there is a display, and copies when nothing applies.

use super::{search_path, MACOS};
use crate::util::find_in;
use anyhow::{Context, Result};
use std::ffi::{OsStr, OsString};
use std::io::Write;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// What happens to a resume command.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    /// A tab in iTerm2 (macOS).
    Iterm,
    /// A new window of the system's terminal.
    Terminal,
    /// The command goes to the clipboard.
    Copy,
}

impl Mode {
    /// The name used in the API (`iterm`, `terminal` or `copy`).
    pub fn as_str(&self) -> &'static str {
        match self {
            Mode::Iterm => "iterm",
            Mode::Terminal => "terminal",
            Mode::Copy => "copy",
        }
    }
}

/// How a command will be delivered, with what it takes.
#[derive(Debug, Clone, PartialEq, Eq)]
enum How {
    Copy,
    /// iTerm2, with eye's `tmp/` for a command too long to type.
    Iterm {
        dir: PathBuf,
    },
    /// macOS: a `.command` file in `dir`, opened with the `open` program.
    CommandFile {
        open: PathBuf,
        dir: PathBuf,
    },
    /// Linux: `exe` `args` then `sh -c <command>`.
    Program {
        exe: PathBuf,
        args: &'static [&'static str],
        name: String,
    },
}

/// The outcome of resolving `[board] resume` on this machine.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Target {
    how: How,
}

/// What a machine looks like to the resolution: kept apart from the real machine so tests can
/// stand in a Mac or a Linux box.
#[derive(Debug, Clone)]
pub struct Env {
    pub macos: bool,
    /// Where programs are looked up (`$PATH`).
    pub path: OsString,
    /// Where applications live on a Mac (`/Applications`, `~/Applications`).
    pub app_dirs: Vec<PathBuf>,
    /// Is there a display a terminal can open on (`DISPLAY` or `WAYLAND_DISPLAY`)?
    pub display: bool,
    /// `$TERMINAL`, when set.
    pub terminal_var: Option<OsString>,
    /// Where `.command` files are written (`<eye home>/tmp`).
    pub tmp: PathBuf,
}

impl Env {
    /// This machine, with `tmp` as the folder for `.command` files.
    pub fn current(tmp: PathBuf) -> Env {
        let mut app_dirs = vec![PathBuf::from("/Applications")];
        if let Some(home) = super::account_home() {
            app_dirs.push(home.join("Applications"));
        }
        Env {
            macos: MACOS,
            path: search_path(),
            app_dirs,
            display: has_display(
                std::env::var_os("DISPLAY").as_deref(),
                std::env::var_os("WAYLAND_DISPLAY").as_deref(),
            ),
            terminal_var: std::env::var_os("TERMINAL"),
            tmp,
        }
    }

    fn has_iterm(&self) -> bool {
        self.app_dirs.iter().any(|d| d.join("iTerm.app").is_dir())
    }

    fn mac_terminal(&self) -> Target {
        match find_in("open", &self.path) {
            Some(open) => Target::new(How::CommandFile {
                open,
                dir: self.tmp.clone(),
            }),
            None => Target::copy(),
        }
    }

    /// The first terminal program that is there. `auto` asks for a display as well.
    fn linux_terminal(&self, auto: bool) -> Target {
        if auto && !self.display {
            return Target::copy();
        }
        if let Some(exe) = find_in("xdg-terminal-exec", &self.path) {
            return Target::program(exe, &[], "xdg-terminal-exec".into());
        }
        if let Some(exe) = find_in("x-terminal-emulator", &self.path) {
            let name = alternative_name(&exe, "x-terminal-emulator");
            return Target::program(exe, &["-e"], name);
        }
        if let Some(exe) = self.terminal_from_var() {
            let name = exe
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            return Target::program(exe, &["-e"], name);
        }
        Target::copy()
    }

    /// `$TERMINAL` as a program: a path, or a name looked up on the path.
    fn terminal_from_var(&self) -> Option<PathBuf> {
        let var = self.terminal_var.as_deref().filter(|v| !v.is_empty())?;
        if var.to_string_lossy().contains('/') {
            Some(PathBuf::from(var)).filter(|p| p.is_file())
        } else {
            find_in(&var.to_string_lossy(), &self.path)
        }
    }
}

/// Is a display set? An empty value does not count.
fn has_display(display: Option<&OsStr>, wayland: Option<&OsStr>) -> bool {
    [display, wayland]
        .iter()
        .any(|v| v.is_some_and(|v| !v.is_empty()))
}

/// What a `x-terminal-emulator`-style link points at, e.g. `gnome-terminal` for Debian's
/// `/usr/bin/x-terminal-emulator`; `fallback` when it points nowhere useful.
fn alternative_name(exe: &Path, fallback: &str) -> String {
    let real = std::fs::canonicalize(exe).ok();
    let name = real
        .as_deref()
        .and_then(Path::file_name)
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    let name = name.strip_suffix(".wrapper").unwrap_or(&name);
    if name.is_empty() {
        fallback.into()
    } else {
        name.into()
    }
}

impl Target {
    fn new(how: How) -> Target {
        Target { how }
    }
    fn program(exe: PathBuf, args: &'static [&'static str], name: String) -> Target {
        Target::new(How::Program { exe, args, name })
    }

    /// The command goes to the clipboard.
    pub fn copy() -> Target {
        Target::new(How::Copy)
    }

    /// What `setting` (`[board] resume`) comes to on the machine `env` describes. `copy` always
    /// copies; `iterm` is an iTerm2 tab on a Mac and a copy elsewhere; `terminal` opens the system's
    /// terminal when there is one; anything else is `auto`.
    pub fn resolve(setting: &str, env: &Env) -> Target {
        match setting.trim().to_ascii_lowercase().as_str() {
            "copy" => Target::copy(),
            "iterm" if env.macos => Target::new(How::Iterm {
                dir: env.tmp.clone(),
            }),
            "iterm" => Target::copy(),
            "terminal" if env.macos => env.mac_terminal(),
            "terminal" => env.linux_terminal(false),
            _ if env.macos && env.has_iterm() => Target::new(How::Iterm {
                dir: env.tmp.clone(),
            }),
            _ if env.macos => env.mac_terminal(),
            _ => env.linux_terminal(true),
        }
    }

    pub fn mode(&self) -> Mode {
        match self.how {
            How::Copy => Mode::Copy,
            How::Iterm { .. } => Mode::Iterm,
            How::CommandFile { .. } | How::Program { .. } => Mode::Terminal,
        }
    }

    /// The name of the terminal program on Linux, when it is known.
    pub fn terminal(&self) -> Option<&str> {
        match &self.how {
            How::Program { name, .. } => Some(name),
            _ => None,
        }
    }

    /// iTerm2: the file a new tab reads `command` from when it is too long to type, or has a line
    /// break in it; None when iTerm types it as it is. Nothing is written yet.
    pub fn iterm_file(&self, command: &str, now: SystemTime) -> Option<PathBuf> {
        let How::Iterm { dir } = &self.how else {
            return None;
        };
        let typed = crate::resume::typed(command);
        // the tab's shell starts in another folder: a relative eye home is made whole
        let dir = std::path::absolute(dir).unwrap_or_else(|_| dir.clone());
        (typed.len() > ITERM_LINE || typed.contains('\n')).then(|| command_file_path(&dir, now))
    }

    /// Open a new terminal window that runs `command`; a one-line note on what was done.
    pub fn open_terminal(&self, command: &str) -> Result<String> {
        match &self.how {
            How::CommandFile { open, dir } => {
                let now = SystemTime::now();
                prune(dir, now);
                let file = write_command_file(dir, command, now)?;
                let out = super::retry_busy(|| {
                    Command::new(open).arg(&file).stdin(Stdio::null()).output()
                })
                .context("running open");
                let failed = match &out {
                    Ok(o) if o.status.success() => None,
                    Ok(o) => Some(format!(
                        "open failed: {}",
                        String::from_utf8_lossy(&o.stderr).trim()
                    )),
                    Err(e) => Some(format!("{e:#}")),
                };
                if let Some(why) = failed {
                    let _ = std::fs::remove_file(&file);
                    anyhow::bail!("the terminal did not open: {why}");
                }
                Ok("opened in a new terminal window".into())
            }
            How::Program { exe, args, name } => {
                run_terminal(exe, args, command, name, SETTLE)?;
                Ok(format!("opened in a new terminal ({name})"))
            }
            How::Copy | How::Iterm { .. } => {
                anyhow::bail!("this target does not open a terminal")
            }
        }
    }
}

/// How long a terminal program is watched for failing to start (no display, bad arguments). One
/// that is still running after this has a window up; one that came back with success has handed
/// the window to a server it talks to.
const SETTLE: Duration = Duration::from_millis(300);

/// Run `exe args... sh -c command`, detached: no standard streams, and not waited for beyond
/// `settle`. An exit with failure in that time is an error.
fn run_terminal(
    exe: &Path,
    args: &[&str],
    command: &str,
    name: &str,
    settle: Duration,
) -> Result<()> {
    let mut child = super::retry_busy(|| {
        Command::new(exe)
            .args(args)
            .args(["sh", "-c", command])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
    })
    .with_context(|| format!("running {name}"))?;
    let until = std::time::Instant::now() + settle;
    loop {
        if let Some(status) = child.try_wait().context("waiting for the terminal")? {
            anyhow::ensure!(
                status.success(),
                "the terminal did not open: {name} exited with {status}"
            );
            return Ok(());
        }
        if std::time::Instant::now() >= until {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    // The window is up. Reap the program when it ends, so a long-running daemon keeps no zombies.
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

/// The longest line iTerm2 types as it is. A new tab's shell is still starting when the line
/// arrives, so macOS holds it as one line of input and keeps at most 1024 bytes of it
/// (`MAX_CANON`), Enter included: the rest, Enter too, is lost and the line never runs.
pub const ITERM_LINE: usize = 1000;

/// Write `command` into `file`, a path [`Target::iterm_file`] gave, after removing old files.
pub fn write_iterm_file(file: &Path, command: &str) -> Result<()> {
    let dir = file.parent().context("a command file is in a folder")?;
    prune(dir, SystemTime::now());
    write_command_file_at(dir, file, command)
}

/// `.command` files are named so that eye only ever removes its own.
const FILE_PREFIX: &str = "resume-";
const FILE_SUFFIX: &str = ".command";
/// A `.command` file is needed for the moment Terminal reads it; older ones are removed.
const KEEP: Duration = Duration::from_secs(24 * 60 * 60);

/// Write a `.command` file for `command` in `dir` (made if missing, owner only) and return its
/// path. The file is executable by its owner alone; control characters are dropped from the line
/// as they are for iTerm.
fn write_command_file(dir: &Path, command: &str, now: SystemTime) -> Result<PathBuf> {
    let path = command_file_path(dir, now);
    write_command_file_at(dir, &path, command)?;
    Ok(path)
}

/// A new name for a `.command` file in `dir`.
fn command_file_path(dir: &Path, now: SystemTime) -> PathBuf {
    static COUNT: AtomicU32 = AtomicU32::new(0);
    let ms = now
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    dir.join(format!(
        "{FILE_PREFIX}{ms}-{}-{}{FILE_SUFFIX}",
        std::process::id(),
        COUNT.fetch_add(1, Ordering::Relaxed)
    ))
}

/// Write the `.command` file `path` in `dir`, both made owner only; it must not exist yet.
fn write_command_file_at(dir: &Path, path: &Path, command: &str) -> Result<()> {
    std::fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(dir)
        .with_context(|| format!("creating {}", dir.display()))?;
    let mut f = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o700)
        .open(path)
        .with_context(|| format!("writing {}", path.display()))?;
    let written = f.write_all(format!("#!/bin/sh\n{}\n", crate::resume::typed(command)).as_bytes());
    if written.is_err() {
        let _ = std::fs::remove_file(path);
    }
    written.with_context(|| format!("writing {}", path.display()))
}

/// Remove eye's `.command` files in `dir` that are older than a day. Anything else is left alone,
/// and failures are ignored: this tidies, it never blocks a resume.
fn prune(dir: &Path, now: SystemTime) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for e in entries.flatten() {
        let name = e.file_name();
        let name = name.to_string_lossy();
        if !(name.starts_with(FILE_PREFIX) && name.ends_with(FILE_SUFFIX)) {
            continue;
        }
        let old = e
            .metadata()
            .and_then(|m| m.modified())
            .ok()
            .and_then(|t| now.duration_since(t).ok())
            .is_some_and(|age| age > KEEP);
        if old {
            let _ = std::fs::remove_file(e.path());
        }
    }
}

#[cfg(test)]
mod tests;
