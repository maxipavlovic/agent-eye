//! Every git command eye runs, read or act, is made here. A repo's own config (`.git/config`,
//! `config.worktree` and the files they include), its `.gitattributes` and its hooks come from
//! whoever made the repo (a clone, an unpacked archive), and many of its keys make git run a
//! program: a file-system monitor, a signature checker, a filter for a file's content, an external
//! diff, an ssh command. So every command gets a fixed set of safe values, and each key that names
//! a program and that the repo's own config sets is turned into a value that runs nothing. Your own
//! git config and the machine's are yours: they are read as usual, and a filter there (git-lfs)
//! keeps working. Anything else that runs `git` is a bug; a test looks for it.

use super::probe::run_timeout;
use crate::util::shell_quote;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

/// How long reading a repo's config may take.
/// Reading the config is part of the command it is for, so it has as long as that command.
const CONFIG_TIMEOUT: Duration = super::probe::GIT_TIMEOUT;

/// `-c key=value` for every command, whatever the repo says.
const CONFIG: [(&str, &str); 7] = [
    // a file-system monitor starts a daemon, or runs a hook, on every `status` and `diff`
    ("core.fsmonitor", "false"),
    // the repo's hooks: `post-checkout` and `reference-transaction` would run on an act
    ("core.hooksPath", "/dev/null"),
    ("core.pager", "cat"),
    // `git log` checks the signature of each commit it shows with `gpg.*.program`
    ("log.showSignature", "false"),
    ("protocol.ext.allow", "never"),
    // no automatic gc or maintenance after an act
    ("gc.auto", "0"),
    ("maintenance.auto", "false"),
];

/// The keys that name a program, with the value that runs nothing (`false` and `/dev/null` are
/// programs that do nothing, an empty value clears one). Each applies to a command only when the
/// repo's own config sets the key. As git lists them: the section and the variable in lower case.
/// Besides these: `credential.<url>.helper` (cleared) and `filter.<name>.clean`, `.smudge`,
/// `.process` (cleared) and `.required` (off).
const PROGRAMS: [(&str, &str); 9] = [
    ("core.sshcommand", "false"),
    ("core.askpass", ""),
    ("core.editor", "true"),
    ("diff.external", ""),
    ("gpg.program", "/dev/null"),
    ("gpg.openpgp.program", "/dev/null"),
    ("gpg.x509.program", "/dev/null"),
    ("gpg.ssh.program", "/dev/null"),
    ("gpg.ssh.defaultkeycommand", "/dev/null"),
];

/// A command for `git <args>` in `dir`, or why it must not run: the repo's own config cannot be
/// read in time, or sets a key that cannot be turned off.
pub fn command(dir: &Path, args: &[&str]) -> Result<Command, String> {
    let git = crate::util::find_in("git", &crate::platform::search_path())
        .unwrap_or_else(|| PathBuf::from("git"));
    let mut c = Command::new(&git);
    c.current_dir(dir)
        .args(["--no-pager", "--no-optional-locks"]);
    for (key, value) in CONFIG {
        c.arg("-c").arg(format!("{key}={value}"));
    }
    for setting in repo_settings(&git, dir)? {
        c.arg("-c").arg(setting);
    }
    // a local path is all eye ever names: ssh, git, http and `ext::` never start
    c.env("GIT_ALLOW_PROTOCOL", "file")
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

/// `-c` settings that turn off every program-naming key the repo's own config sets. The names of
/// a filter or of a credential url are the repo's to choose, so git has no switch for them all:
/// the config is read (`git config --list` runs no program) and each key found is overridden.
/// A folder that is no repo sets none.
fn repo_settings(git: &Path, dir: &Path) -> Result<Vec<String>, String> {
    // `--show-scope` (git 2.26) says which file an entry came from; an older git cannot, and all
    // its entries count as the repo's
    for scoped in [true, false] {
        let mut list = Command::new(git);
        list.current_dir(dir)
            .args(["config", "--list", "--includes", "-z"]);
        if scoped {
            list.arg("--show-scope");
        }
        match run_timeout(list, CONFIG_TIMEOUT) {
            Some((true, text, _)) => {
                return settings_for(&text, scoped).map_err(|key| {
                    format!(
                        "the git config of {} sets {key}, which eye cannot turn off",
                        dir.display()
                    )
                })
            }
            Some(_) => continue,
            None => break,
        }
    }
    Err(format!(
        "the git config of {} cannot be read",
        dir.display()
    ))
}

/// The overrides for what `git config --list --includes -z [--show-scope]` printed: entries from
/// the repo's own config (scope `local` or `worktree`, which also holds what its `include`s add)
/// are overridden when they name a program. Entries of your own and the machine's config (`system`,
/// `global`, and `command` for the environment) are left as they are. `Err` names a key that
/// cannot be overridden: `-c key=value` cuts at the first `=`.
fn settings_for(listing: &str, scoped: bool) -> Result<Vec<String>, String> {
    let mut tokens = listing.split('\0');
    let mut settings = BTreeSet::new();
    loop {
        // `scope NUL key NL value NUL` with a scope, `key NL value NUL` without
        let scope = if scoped {
            match tokens.next() {
                Some(scope) => scope,
                None => break,
            }
        } else {
            "local"
        };
        let Some(entry) = tokens.next() else { break };
        if ["system", "global", "command"].contains(&scope) {
            continue;
        }
        let key = entry.split('\n').next().unwrap_or_default();
        for (name, value) in neutral(key) {
            if name.contains('=') {
                return Err(name);
            }
            settings.insert(format!("{name}={value}"));
        }
    }
    Ok(settings.into_iter().collect())
}

/// The overrides for one key as git lists it, if it names a program.
fn neutral(key: &str) -> Vec<(String, &'static str)> {
    if let Some((_, value)) = PROGRAMS.iter().find(|(k, _)| *k == key) {
        return vec![(key.to_string(), value)];
    }
    // `credential.helper` and `credential.<url>.helper`: an empty value clears the list
    if key.starts_with("credential.") && key.ends_with(".helper") {
        return vec![(key.to_string(), "")];
    }
    match key.strip_prefix("filter.").and_then(|k| k.rsplit_once('.')) {
        Some((name, "clean" | "smudge" | "process" | "required")) if !name.is_empty() => {
            // `required` off, or git would refuse a file the cleared filter does not handle
            [
                ("clean", ""),
                ("smudge", ""),
                ("process", ""),
                ("required", "false"),
            ]
            .map(|(var, value)| (format!("filter.{name}.{var}"), value))
            .to_vec()
        }
        _ => vec![],
    }
}

#[cfg(test)]
mod tests;
