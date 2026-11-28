//! A git repo whose own files try to make git run a program, for the tests of every git command eye
//! runs. Its config names a program for each key that takes one, its hooks are scripts, its
//! `.gitattributes` send every text file through a filter and a diff driver, and its branches hold
//! a commit for each kind of signature. Each program appends its own name to a marker file, so a
//! test says which key got through. Nothing here is a real person's repo or key.

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// The hooks git runs around the commands eye issues.
const HOOKS: [&str; 6] = [
    "pre-commit",
    "post-commit",
    "post-checkout",
    "post-merge",
    "post-index-change",
    "reference-transaction",
];

/// Where in the repo's own config a key is set: `.git/config`, a file it includes, or
/// `.git/config.worktree`.
#[derive(Clone, Copy, Debug)]
pub enum Place {
    Config,
    Include,
    Worktree,
}

pub struct Hostile {
    _tmp: tempfile::TempDir,
    root: PathBuf,
    /// The repo; no key is set in it yet.
    pub repo: PathBuf,
}

/// Plain git: no protection, the user's config off so that a test never reads the real one.
pub fn plain_git(dir: &Path, args: &[&str]) -> Command {
    let mut c = Command::new("git");
    c.args(args)
        .current_dir(dir)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_AUTHOR_NAME", "t")
        .env("GIT_AUTHOR_EMAIL", "t@example.com")
        .env("GIT_COMMITTER_NAME", "t")
        .env("GIT_COMMITTER_EMAIL", "t@example.com")
        .env_remove("GIT_EDITOR")
        .env_remove("GIT_ASKPASS")
        .env_remove("SSH_ASKPASS")
        .env_remove("GIT_SSH_COMMAND")
        .env_remove("GIT_EXTERNAL_DIFF")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    c
}

/// Plain git that must succeed: its stdout.
pub fn run(dir: &Path, args: &[&str]) -> String {
    let o = plain_git(dir, args)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .output()
        .unwrap();
    assert!(
        o.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&o.stderr)
    );
    String::from_utf8_lossy(&o.stdout).trim().to_string()
}

impl Hostile {
    /// A repo with two commits on `main`, a remote that is not there, a tracked file that is
    /// modified, and a branch with a signed commit for each kind of signature git checks.
    pub fn new() -> Hostile {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().to_path_buf();
        let repo = root.join("repo");
        std::fs::create_dir_all(&repo).unwrap();
        run(&repo, &["init", "-q", "-b", "main"]);
        let commit = |msg: &str| run(&repo, &["commit", "-qam", msg]);
        // every text file goes through the filter and the diff driver called `evil`, once a
        // config defines them
        std::fs::write(repo.join(".gitattributes"), "*.txt diff=evil filter=evil\n").unwrap();
        std::fs::write(repo.join("a.txt"), "one\n").unwrap();
        run(&repo, &["add", "."]);
        commit("first");
        std::fs::write(repo.join("a.txt"), "one\ntwo\n").unwrap();
        commit("second");
        run(&repo, &["remote", "add", "origin", "/nonexistent/x.git"]);
        let (tree, parent) = (
            run(&repo, &["rev-parse", "HEAD^{tree}"]),
            run(&repo, &["rev-parse", "HEAD"]),
        );
        for (branch, kind) in [
            ("sig-openpgp", "PGP SIGNATURE"),
            ("sig-x509", "SIGNED MESSAGE"),
            ("sig-ssh", "SSH SIGNATURE"),
        ] {
            // a commit object with a signature header, the shape `git cat-file -p` shows for a
            // commit made with `git commit -S` (the signature itself is not a real one)
            let body = format!(
                "tree {tree}\nparent {parent}\nauthor t <t@example.com> 1795861692 +0100\ncommitter t <t@example.com> 1795861692 +0100\ngpgsig -----BEGIN {kind}-----\n fake\n -----END {kind}-----\n\n{branch}\n"
            );
            let mut child = plain_git(&repo, &["hash-object", "-t", "commit", "-w", "--stdin"])
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .spawn()
                .unwrap();
            std::io::Write::write_all(&mut child.stdin.take().unwrap(), body.as_bytes()).unwrap();
            let sha = String::from_utf8(child.wait_with_output().unwrap().stdout).unwrap();
            run(
                &repo,
                &["update-ref", &format!("refs/heads/{branch}"), sha.trim()],
            );
        }
        // a change that is not committed
        std::fs::write(repo.join("a.txt"), "one\ntwo\nthree\n").unwrap();
        std::fs::create_dir_all(root.join("bin")).unwrap();
        Hostile {
            _tmp: tmp,
            root,
            repo,
        }
    }

    fn script(&self, name: &str, tail: &str) -> String {
        let path = self.root.join("bin").join(name);
        std::fs::write(
            &path,
            format!(
                "#!/bin/sh\necho {name} >> {}\n{tail}",
                self.root.join("marker").display()
            ),
        )
        .unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        path.to_string_lossy().into_owned()
    }

    /// The path of a program that records `name` and exits.
    pub fn program(&self, name: &str) -> String {
        self.script(name, "")
    }

    /// The path of a program that records `name` and copies its input to its output, as a clean or
    /// smudge filter does.
    pub fn filter(&self, name: &str) -> String {
        self.script(name, "cat\n")
    }

    /// `git config` in the repo `at` (the repo itself, or a copy of it).
    pub fn set_in(&self, at: &Path, key: &str, value: &str) {
        self.set_in_gitdir(&at.join(".git"), key, value);
    }

    /// `git config` in a git folder (a submodule's lives in `.git/modules`).
    pub fn set_in_gitdir(&self, gitdir: &Path, key: &str, value: &str) {
        let file = gitdir.join("config");
        run(
            gitdir,
            &["config", "--file", &file.to_string_lossy(), key, value],
        );
    }

    pub fn set(&self, key: &str, value: &str) {
        self.set_in(&self.repo, key, value);
    }

    /// Set a key of the repo in `place`.
    pub fn set_at(&self, place: Place, key: &str, value: &str) {
        let gitdir = self.repo.join(".git");
        match place {
            Place::Config => self.set(key, value),
            Place::Include => {
                let file = self.root.join("included.cfg");
                self.set("include.path", &file.to_string_lossy());
                run(
                    &gitdir,
                    &["config", "--file", &file.to_string_lossy(), key, value],
                );
            }
            Place::Worktree => {
                self.set("core.repositoryformatversion", "1");
                self.set("extensions.worktreeConfig", "true");
                let file = gitdir.join("config.worktree");
                run(
                    &gitdir,
                    &["config", "--file", &file.to_string_lossy(), key, value],
                );
            }
        }
    }

    /// Make every hook of `at` a program that records itself.
    pub fn hooks_in(&self, at: &Path) {
        for h in HOOKS {
            let hook = at.join(".git/hooks").join(h);
            std::fs::create_dir_all(hook.parent().unwrap()).unwrap();
            std::fs::copy(self.program(&format!("hook-{h}")), &hook).unwrap();
        }
    }

    /// A key for each program git can be told to run, in `at`: the worst repo there is.
    pub fn arm(&self, at: &Path) {
        let p = |n: &str| self.program(n);
        self.hooks_in(at);
        let allowed = self.root.join("allowed_signers");
        std::fs::write(&allowed, "").unwrap();
        for (key, value) in [
            ("core.fsmonitor", p("fsmonitor")),
            ("core.sshCommand", p("sshCommand")),
            ("core.editor", p("editor")),
            ("core.askPass", p("askPass")),
            ("core.pager", p("pager")),
            ("pager.status", p("pager-status")),
            ("credential.helper", format!("!{}", p("credential"))),
            ("uploadpack.packObjectsHook", p("packObjectsHook")),
            ("remote.origin.uploadpack", p("remote-uploadpack")),
            ("diff.external", p("diff-external")),
            ("diff.evil.command", p("diff-command")),
            ("diff.evil.textconv", p("textconv")),
            ("filter.evil.clean", self.filter("clean")),
            ("filter.evil.smudge", self.filter("smudge")),
            ("filter.evil.process", p("process")),
            ("filter.evil.required", "true".into()),
            ("log.showSignature", "true".into()),
            ("gpg.program", p("gpg")),
            ("gpg.openpgp.program", p("gpg-openpgp")),
            ("gpg.x509.program", p("gpg-x509")),
            ("gpg.ssh.program", p("gpg-ssh")),
            ("gpg.ssh.defaultKeyCommand", p("gpg-ssh-key")),
            (
                "gpg.ssh.allowedSignersFile",
                allowed.to_string_lossy().into(),
            ),
            ("commit.gpgSign", "true".into()),
            ("protocol.ext.allow", "always".into()),
        ] {
            self.set_in(at, key, &value);
        }
    }

    /// The names of the programs that ran since the last call, sorted, each once.
    pub fn ran(&self) -> Vec<String> {
        let marker = self.root.join("marker");
        let text = std::fs::read_to_string(&marker).unwrap_or_default();
        let _ = std::fs::remove_file(&marker);
        let mut names: Vec<String> = text.lines().map(str::to_string).collect();
        names.sort();
        names.dedup();
        names
    }

    /// What plain git (the attacker's case) runs for `args` in the repo.
    pub fn plain(&self, args: &[&str]) -> Vec<String> {
        let _ = self.ran();
        wait(plain_git(&self.repo, args));
        self.ran()
    }
}

/// Run `c` and wait for it, ten seconds at most: a program that waits for an answer must not hang
/// the suite.
pub fn wait(mut c: Command) {
    let mut child = c.spawn().unwrap();
    let end = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while child.try_wait().unwrap().is_none() {
        if std::time::Instant::now() > end {
            let _ = child.kill();
            let _ = child.wait();
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}
