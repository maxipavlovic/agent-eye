use crate::config::Config;
use crate::paths::Paths;
pub use crate::platform::terminal::{Mode, Target};
use crate::platform::{self, clipboard, terminal};
use anyhow::{Context, Result};
use std::path::PathBuf;
use std::process::{Command, Output, Stdio};
use std::time::SystemTime;

/// What is said when copy mode finds no clipboard tool; the command follows it.
pub const NO_CLIPBOARD: &str = "no clipboard tool; here is the command";

/// Where `[board] resume` sends a command on this machine, worked out once: ask it once per
/// request and use the answer for the label, the plan and the run.
pub fn target(cfg: &Config, paths: &Paths) -> Target {
    let env = platform::terminal::Env::current(paths.home.join("tmp"));
    Target::resolve(&cfg.board.resume, &env)
}

/// A command and what to do with it.
#[derive(Debug, Clone)]
pub struct Plan {
    pub target: Target,
    pub command: String,
    /// AppleScript that would open the iTerm2 tab (iterm mode only).
    pub applescript: Option<String>,
    /// iTerm2: the `.command` file the tab reads a command too long to type from (written when
    /// the plan runs, so a dry run makes nothing).
    pub file: Option<PathBuf>,
}

impl Plan {
    pub fn mode(&self) -> Mode {
        self.target.mode()
    }
}

/// What iTerm types, and what a `.command` file holds: the command without control characters
/// (a newline stays).
pub(crate) fn typed(command: &str) -> String {
    command
        .chars()
        .filter(|c| *c == '\n' || !c.is_control())
        .collect()
}

/// The AppleScript that opens an iTerm2 tab and types `command`; control characters are dropped.
pub fn applescript_for(command: &str) -> String {
    let esc = typed(command).replace('\\', "\\\\").replace('"', "\\\"");
    format!(
        "tell application \"iTerm2\"\n  activate\n  if (count of windows) = 0 then\n    create window with default profile\n  else\n    tell current window to create tab with default profile\n  end if\n  tell current session of current window to write text \"{esc}\"\nend tell"
    )
}

/// A plan for a command line: where it goes and, for iTerm, the AppleScript that opens the tab. A
/// command too long to type is read from a file: the tab is given `. '<file>'`, which runs it in
/// the tab's shell as the typed line would.
pub fn plan_command(command: String, target: &Target) -> Plan {
    let file = target.iterm_file(&command, SystemTime::now());
    let applescript = (target.mode() == Mode::Iterm).then(|| match &file {
        Some(f) => applescript_for(&format!(
            ". {}",
            crate::util::shell_quote(&f.to_string_lossy())
        )),
        None => applescript_for(&command),
    });
    Plan {
        target: target.clone(),
        command,
        applescript,
        file,
    }
}

/// Run a plan: open an iTerm2 tab or a terminal window, or put the command on the clipboard.
/// Returns a one-line note for the user.
pub fn execute(p: &Plan) -> Result<String> {
    match p.mode() {
        Mode::Iterm => open_in_iterm(p, platform::run_applescript),
        Mode::Terminal => p.target.open_terminal(&p.command),
        Mode::Copy => Ok(copy_note(clipboard::copy(&p.command), &p.command)),
    }
}

/// Open an iTerm2 tab for `p` by running its AppleScript with `run`. The file a long command is
/// read from is written first, and removed again when iTerm does not open.
fn open_in_iterm(p: &Plan, run: impl FnOnce(&str) -> Result<Output>) -> Result<String> {
    if let Some(f) = &p.file {
        terminal::write_iterm_file(f, &p.command)?;
    }
    let script = p
        .applescript
        .clone()
        .unwrap_or_else(|| applescript_for(&p.command));
    let opened = run(&script).and_then(|out| {
        anyhow::ensure!(
            out.status.success(),
            "iTerm did not open: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        );
        Ok(())
    });
    if opened.is_err() {
        if let Some(f) = &p.file {
            let _ = std::fs::remove_file(f);
        }
    }
    opened.map(|()| "opened in iTerm".into())
}

/// What copy mode says: the command is on the clipboard, or here it is because no tool took it.
fn copy_note(copied: bool, command: &str) -> String {
    if copied {
        "command copied to the clipboard".into()
    } else {
        format!("{NO_CLIPBOARD}: {command}")
    }
}

/// Run a shell command and return its stdout and stderr; a failure carries that text.
pub fn run_shell(command: &str) -> Result<String> {
    let out = Command::new("sh")
        .arg("-c")
        .arg(command)
        .stdin(Stdio::null())
        .output()
        .context("running sh")?;
    let mut text = String::from_utf8_lossy(&out.stdout).into_owned();
    text.push_str(&String::from_utf8_lossy(&out.stderr));
    anyhow::ensure!(out.status.success(), "{}", text.trim());
    Ok(text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agents::Invocation;
    use crate::platform::terminal::Env;
    use crate::platform::test_support::{read_when, script, stub};
    use std::path::Path;

    fn line(cwd: &str, id: &str) -> String {
        Invocation::new("claude", &["--resume", id]).shell_line(cwd)
    }

    /// A machine whose only programs are in `bin`; it has no iTerm2.
    fn machine(macos: bool, bin: &Path) -> Env {
        Env {
            macos,
            path: bin.into(),
            app_dirs: vec![],
            display: true,
            terminal_var: None,
            tmp: bin.join("tmp"),
        }
    }

    fn mac_iterm() -> Target {
        Target::resolve("iterm", &machine(true, Path::new("")))
    }

    /// An iTerm2 Mac whose programs are in `bin` and whose eye home is `tmp`'s parent.
    fn iterm_mac(bin: &Path, tmp: PathBuf) -> Target {
        Target::resolve(
            "iterm",
            &Env {
                tmp,
                ..machine(true, bin)
            },
        )
    }

    /// Run `line` with `sh` as a tab's shell would, with `bin` first on the path.
    fn run_in_sh(line: &str, bin: &Path) {
        let out = std::process::Command::new("sh")
            .arg("-c")
            .arg(line)
            .env("PATH", format!("{}:/usr/bin:/bin", bin.display()))
            .output()
            .unwrap();
        assert!(out.status.success(), "{out:?}");
    }

    /// An idea's start: a first message over 1024 bytes, with a line break and quotes in it.
    fn long_start(cwd: &Path) -> (String, String) {
        let prompt = format!(
            "{}\nThe target rule: one PR per repo, don't skip \"active\" ones.",
            "Set up a review bot on every active repository. ".repeat(25)
        );
        let command = Invocation::new("claude", &["-n", "Review bot", &prompt])
            .shell_line(&cwd.to_string_lossy());
        assert!(command.len() > 1024);
        (command, prompt)
    }

    #[test]
    fn a_command_too_long_to_type_in_iterm_is_read_from_a_file_and_runs_whole() {
        use std::os::unix::fs::PermissionsExt;
        let t = tempfile::tempdir().unwrap();
        // eye's home in a folder whose name needs quoting
        let tmp = t.path().join("o'brien's eye").join("tmp");
        let target = iterm_mac(t.path(), tmp.clone());
        let work = t.path().join("work dir");
        std::fs::create_dir(&work).unwrap();
        let (command, prompt) = long_start(&work);
        let p = plan_command(command.clone(), &target);
        let file = p
            .file
            .clone()
            .expect("a file for a command too long to type");
        assert_eq!(file.parent(), Some(tmp.as_path()));
        // a dry run makes nothing, and the tab is given a short line
        assert!(!file.exists());
        let typed = unescape(&p.applescript.clone().unwrap());
        assert!(
            typed.starts_with(". '") && typed.len() < terminal::ITERM_LINE,
            "{typed}"
        );
        // the run writes the file, owner only, and the tab's shell runs the whole command
        let mut script_run = None;
        let note = open_in_iterm(&p, |s| {
            script_run = Some(s.to_string());
            Ok(exited(0))
        })
        .unwrap();
        assert_eq!(note, "opened in iTerm");
        assert_eq!(script_run, p.applescript);
        let mode = std::fs::metadata(&file).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o700);
        script(
            t.path(),
            "claude",
            "pwd > \"$(dirname \"$0\")/args\"; printf '%s\\n' \"$@\" >> \"$(dirname \"$0\")/args\"",
        );
        run_in_sh(&typed, t.path());
        assert_eq!(
            std::fs::read_to_string(t.path().join("args")).unwrap(),
            format!("{}\n-n\nReview bot\n{prompt}\n", work.display())
        );
    }

    fn exited(code: i32) -> Output {
        use std::os::unix::process::ExitStatusExt;
        Output {
            status: std::process::ExitStatus::from_raw(code << 8),
            stdout: vec![],
            stderr: b"Not authorized to send Apple events to iTerm.".to_vec(),
        }
    }

    #[test]
    fn when_iterm_does_not_open_the_file_for_a_long_command_is_removed() {
        let t = tempfile::tempdir().unwrap();
        let target = iterm_mac(t.path(), t.path().join("tmp"));
        let (command, _) = long_start(t.path());
        for run in [
            Box::new(|_: &str| Ok(exited(1))) as Box<dyn FnOnce(&str) -> Result<Output>>,
            Box::new(|_: &str| anyhow::bail!("running osascript: not found")),
        ] {
            let p = plan_command(command.clone(), &target);
            let err = open_in_iterm(&p, run).unwrap_err().to_string();
            assert!(
                err.contains("Not authorized") || err.contains("osascript"),
                "{err}"
            );
            assert!(!p.file.unwrap().exists());
        }
        assert_eq!(std::fs::read_dir(t.path().join("tmp")).unwrap().count(), 0);
    }

    #[test]
    fn a_long_command_for_iterm_clears_old_command_files_first() {
        let t = tempfile::tempdir().unwrap();
        let tmp = t.path().join("tmp");
        std::fs::create_dir(&tmp).unwrap();
        let old = tmp.join("resume-1-1-0.command");
        std::fs::write(&old, "#!/bin/sh\ntrue\n").unwrap();
        std::fs::OpenOptions::new()
            .write(true)
            .open(&old)
            .unwrap()
            .set_modified(SystemTime::now() - std::time::Duration::from_secs(2 * 24 * 3600))
            .unwrap();
        let (command, _) = long_start(t.path());
        let p = plan_command(command, &iterm_mac(t.path(), tmp));
        open_in_iterm(&p, |_| Ok(exited(0))).unwrap();
        assert!(!old.exists());
        assert!(p.file.unwrap().exists());
    }

    #[test]
    fn a_relative_eye_home_still_gives_iterm_a_file_it_can_find() {
        let target = iterm_mac(Path::new(""), PathBuf::from("eye-home/tmp"));
        let p = plan_command(format!("echo {}", "a".repeat(2000)), &target);
        let file = p.file.unwrap();
        assert!(file.is_absolute(), "{}", file.display());
        assert!(file.parent().unwrap().ends_with("eye-home/tmp"));
    }

    #[test]
    fn iterm_types_a_command_up_to_the_line_it_can_type_and_other_targets_never_write_a_file() {
        let at = |n: usize| format!("echo {}", "a".repeat(n - 5));
        let p = plan_command(at(terminal::ITERM_LINE), &mac_iterm());
        assert!(p.file.is_none());
        assert_eq!(unescape(&p.applescript.unwrap()), at(terminal::ITERM_LINE));
        assert!(plan_command(at(terminal::ITERM_LINE + 1), &mac_iterm())
            .file
            .is_some());
        assert!(plan_command("echo a\necho b".into(), &mac_iterm())
            .file
            .is_some());
        // the line is counted in bytes: 501 two-byte letters are over it, as 1001 bytes
        let wide = format!("echo {}", "é".repeat(501));
        assert!(wide.chars().count() < terminal::ITERM_LINE);
        assert!(plan_command(wide, &mac_iterm()).file.is_some());
        // control characters iTerm is not given do not count
        let ctl = format!("{}{}", at(terminal::ITERM_LINE), "\u{7}".repeat(50));
        assert!(plan_command(ctl, &mac_iterm()).file.is_none());
        let t = tempfile::tempdir().unwrap();
        stub(t.path(), "open", 0);
        let mac_terminal = Target::resolve("terminal", &machine(true, t.path()));
        assert_eq!(mac_terminal.mode(), Mode::Terminal);
        for target in [Target::copy(), mac_terminal] {
            assert!(plan_command(at(5000), &target).file.is_none());
        }
    }

    #[test]
    fn iterm_script_escapes() {
        let p = plan_command(line("/tmp/a b", "abcdef12"), &mac_iterm());
        assert_eq!(p.command, "cd '/tmp/a b' && claude --resume abcdef12");
        let s = p.applescript.unwrap_or_default();
        assert!(s.contains("write text \"cd '/tmp/a b' && claude --resume abcdef12\""));
        assert!(applescript_for("echo \"x\"").contains("echo \\\"x\\\""));
        assert!(plan_command(line("/x", "a"), &Target::copy())
            .applescript
            .is_none());
    }

    /// Undo the AppleScript string escapes: what iTerm would type.
    fn unescape(script: &str) -> String {
        let a = script.find("write text \"").unwrap() + "write text \"".len();
        let body = &script[a..script.len() - "\"\nend tell".len()];
        let mut out = String::new();
        let mut it = body.chars();
        while let Some(c) = it.next() {
            if c == '\\' {
                out.push(it.next().unwrap());
            } else {
                assert_ne!(c, '"', "unescaped quote ends the AppleScript string");
                out.push(c);
            }
        }
        out
    }

    #[test]
    fn a_new_config_resumes_by_itself_on_every_os() {
        assert_eq!(platform::default_resume(), "auto");
        let cfg = Config::parse(&crate::config::default_toml()).unwrap();
        assert_eq!(cfg.board.resume, "auto");
        assert_eq!(Config::default().board.resume, "auto");
        let on = |toml: &str| Config::parse(toml).unwrap().board.resume;
        // configs written before `auto` keep their meaning
        assert_eq!(on("[board]\nresume = \"iterm\""), "iterm");
        assert_eq!(on("[board]\nresume = \"copy\""), "copy");
        assert_eq!(on("[board]\nenabled = true"), "auto");
    }

    #[test]
    fn the_plan_carries_what_the_target_resolved_to() {
        let t = tempfile::tempdir().unwrap();
        let paths = Paths {
            home: t.path().join("eye"),
        };
        let cfg =
            |setting: &str| Config::parse(&format!("[board]\nresume = \"{setting}\"")).unwrap();
        let copy = target(&cfg("copy"), &paths);
        assert_eq!(copy.mode(), Mode::Copy);
        let p = plan_command(line("/x", "a"), &copy);
        assert_eq!((p.mode(), p.target.terminal()), (Mode::Copy, None));
        // whatever this machine is, the answer is one of the three and says what it is
        let here = target(&cfg("auto"), &paths);
        let p = plan_command(line("/x", "a"), &here);
        assert_eq!(p.applescript.is_some(), p.mode() == Mode::Iterm);
        assert_eq!(p.target.terminal().is_some(), here.terminal().is_some());
        assert!(["iterm", "terminal", "copy"].contains(&p.mode().as_str()));
    }

    #[test]
    fn a_linux_terminal_plan_runs_the_terminal() {
        let t = tempfile::tempdir().unwrap();
        script(
            t.path(),
            "xdg-terminal-exec",
            "printf '%s\\n' \"$@\" > \"$(dirname \"$0\")/args\"",
        );
        let target = Target::resolve("auto", &machine(false, t.path()));
        let p = plan_command(line("/tmp/a b", "abcdef12"), &target);
        assert_eq!(
            (p.mode(), p.target.terminal()),
            (Mode::Terminal, Some("xdg-terminal-exec"))
        );
        assert!(p.applescript.is_none());
        assert_eq!(
            execute(&p).unwrap(),
            "opened in a new terminal (xdg-terminal-exec)"
        );
        let args = read_when(&t.path().join("args"), |t| t.ends_with('\n'));
        assert_eq!(
            args.lines().collect::<Vec<_>>(),
            ["sh", "-c", "cd '/tmp/a b' && claude --resume abcdef12"]
        );
    }

    #[test]
    fn a_mac_terminal_plan_opens_a_command_file() {
        let t = tempfile::tempdir().unwrap();
        stub(t.path(), "open", 0);
        let target = Target::resolve("auto", &machine(true, t.path()));
        let p = plan_command(line("/tmp/a b", "abcdef12"), &target);
        assert_eq!((p.mode(), p.target.terminal()), (Mode::Terminal, None));
        assert!(p.applescript.is_none());
        assert_eq!(execute(&p).unwrap(), "opened in a new terminal window");
        let opened = std::fs::read_to_string(t.path().join("open.log")).unwrap();
        assert!(std::fs::read_to_string(opened.trim())
            .unwrap()
            .contains("cd '/tmp/a b' && claude --resume abcdef12"));
    }

    #[test]
    fn copy_mode_hands_the_command_over_when_nothing_took_it() {
        let cmd = "cd '/x' && claude --resume a";
        assert_eq!(copy_note(true, cmd), "command copied to the clipboard");
        assert_eq!(
            copy_note(false, cmd),
            "no clipboard tool; here is the command: cd '/x' && claude --resume a"
        );
    }

    #[test]
    fn nasty_strings_round_trip() {
        let nasty = "a'b\"c\\d $(touch /tmp/x) `id` ; & \u{1b}[31m \u{3} é";
        let p = plan_command(
            line(nasty, "30194328-aaaa-4bbb-8ccc-0123456789ab"),
            &mac_iterm(),
        );
        let typed = unescape(&p.applescript.unwrap());
        let want: String = p.command.chars().filter(|c| !c.is_control()).collect();
        assert_eq!(typed, want);
        let out = std::process::Command::new("sh")
            .arg("-c")
            .arg(format!("printf %s {}", crate::util::shell_quote(nasty)))
            .output()
            .unwrap();
        assert_eq!(String::from_utf8_lossy(&out.stdout), nasty);
        let p = plan_command(line("/x", "x; touch /tmp/pwn"), &Target::copy());
        assert!(p.command.ends_with("--resume 'x; touch /tmp/pwn'"));
    }
}
