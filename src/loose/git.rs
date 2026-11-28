//! Every git command eye runs, read or act, is made here. A repo's own `.git/config`,
//! `.gitattributes` and hooks come from whoever made the repo (a clone, an unpacked archive), and
//! many of its keys make git run a program: a file-system monitor, a signature checker, a filter
//! for a file's content, an external diff, an ssh command. So no git command of eye's reads the
//! user's own config or the machine's, passes a value for each key that names a program, and uses
//! the flags that stop the rest. Anything else that runs `git` is a bug; a test looks for it.

use super::probe::run_timeout;
use crate::util::shell_quote;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

/// How long reading a repo's config may take.
const CONFIG_TIMEOUT: Duration = Duration::from_secs(2);

/// `-c key=value` for every command: the keys git reads on the commands eye uses (`status`,
/// `diff`, `log`, `worktree`, `clone`, `checkout`, `fetch`, `branch`) and on those a later change
/// may add, each turned into a value that runs nothing. An empty value clears a program; `false`
/// and `/dev/null` are programs that do nothing.
const CONFIG: [(&str, &str); 17] = [
    // a file-system monitor starts a daemon, or runs a hook, on every `status` and `diff`
    ("core.fsmonitor", "false"),
    // the repo's hooks: `post-checkout` and `reference-transaction` would run on an act
    ("core.hooksPath", "/dev/null"),
    ("core.pager", "cat"),
    ("core.editor", "true"),
    ("core.askPass", ""),
    ("core.sshCommand", "false"),
    ("credential.helper", ""),
    ("diff.external", ""),
    // `git log` checks the signature of each commit it shows with `gpg.*.program`
    ("log.showSignature", "false"),
    ("gpg.program", "/dev/null"),
    ("gpg.openpgp.program", "/dev/null"),
    ("gpg.x509.program", "/dev/null"),
    ("gpg.ssh.program", "/dev/null"),
    ("gpg.ssh.defaultKeyCommand", "/dev/null"),
    ("protocol.ext.allow", "never"),
    // no automatic gc or maintenance after an act
    ("gc.auto", "0"),
    ("maintenance.auto", "false"),
];

/// A command for `git <args>` in `dir`, or why it must not run. `Err` when the repo's config
/// cannot be read in time, or names a filter that cannot be turned off.
pub fn command(dir: &Path, args: &[&str]) -> Result<Command, String> {
    let git = crate::util::find_in("git", &crate::platform::search_path())
        .unwrap_or_else(|| PathBuf::from("git"));
    let mut c = Command::new(&git);
    c.current_dir(dir)
        .args(["--no-pager", "--no-optional-locks"]);
    for (key, value) in CONFIG {
        c.arg("-c").arg(format!("{key}={value}"));
    }
    for setting in filter_settings(&git, dir)? {
        c.arg("-c").arg(setting);
    }
    c.env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_SYSTEM", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        // a local path is all eye ever names: ssh, git, http and `ext::` never start
        .env("GIT_ALLOW_PROTOCOL", "file")
        .env("GIT_OPTIONAL_LOCKS", "0")
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_PAGER", "cat")
        .env("GIT_EDITOR", "true")
        .env("LC_ALL", "C");
    let mut rest = args.iter();
    if let Some(sub) = rest.next() {
        c.arg(sub);
        match *sub {
            // no external diff program and no text conversion for a path
            "diff" | "log" | "show" => {
                c.args(["--no-ext-diff", "--no-textconv"]);
            }
            "clone" | "fetch" => {
                c.arg(format!("--upload-pack={}", upload_pack(&git)));
            }
            _ => {}
        }
    }
    c.args(rest);
    Ok(c)
}

/// What `clone` and `fetch` start on the other side of a path: `git upload-pack`, which reads the
/// config of the repo it serves. git does not hand our `-c` settings to it, so the one key of it
/// that names a program goes on its own command line (`env` runs what it is given, as no hook
/// would).
fn upload_pack(git: &Path) -> String {
    format!(
        "{} -c uploadpack.packObjectsHook=env upload-pack",
        shell_quote(&git.to_string_lossy())
    )
}

/// `-c` settings that turn off every filter the repo's config defines. A filter's name is the
/// repo's to choose, so git has no switch for them all: the names are read, and `clean`, `smudge`
/// and `process` of each are cleared (`required` off, or git would refuse the file). An empty
/// config, or a folder that is no repo, defines none.
fn filter_settings(git: &Path, dir: &Path) -> Result<Vec<String>, String> {
    let mut list = Command::new(git);
    list.current_dir(dir)
        .args(["config", "--list", "-z"])
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_SYSTEM", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1");
    let Some((true, text, _)) = run_timeout(list, CONFIG_TIMEOUT) else {
        return Err(format!(
            "the git config of {} cannot be read",
            dir.display()
        ));
    };
    let mut names = BTreeSet::new();
    for entry in text.split('\0') {
        let key = entry.split('\n').next().unwrap_or_default();
        let Some(name) = key
            .strip_prefix("filter.")
            .and_then(|k| k.rsplit_once('.'))
            .filter(|(name, var)| {
                !name.is_empty() && ["clean", "smudge", "process", "required"].contains(var)
            })
            .map(|(name, _)| name)
        else {
            continue;
        };
        // `-c name=value` cuts at the first `=`: such a name cannot be cleared, so nothing runs
        if name.contains('=') {
            return Err(format!(
                "{} defines a filter called {name}, which eye cannot turn off",
                dir.display()
            ));
        }
        names.insert(name.to_string());
    }
    Ok(names
        .into_iter()
        .flat_map(|n| {
            ["clean=", "smudge=", "process=", "required=false"].map(|s| format!("filter.{n}.{s}"))
        })
        .collect())
}
