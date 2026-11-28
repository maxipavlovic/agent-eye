//! A repo's own `.git/config`, `.gitattributes` and hooks come from whoever made the repo, and many
//! of their keys make git run a program. Every git command eye runs is made by one builder
//! (`loose::git::command`). These tests run the commands eye issues, and the ones the builder is
//! there to make safe, on repos that name a program for every key, and say which program ran.
//! Each key also gets a control: plain git runs its program on the same repo, so a test that
//! passes is not one that never had an attack to stop.

use agent_eye::loose::{git, Probe, System};
use agent_eye::night::iso;
use agent_eye::night::{Mode, Run};
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

#[path = "support/hostile_repo.rs"]
mod hostile_repo;
use hostile_repo::{plain_git, run, wait, Hostile, Place};

fn have_git() -> bool {
    plain_git(Path::new("/"), &["--version"])
        .status()
        .is_ok_and(|s| s.success())
}

/// What a command of eye's runs on the repo, through eye's own seam: a read or an act.
fn eye_ran(h: &Hostile, args: &[&str], act: bool) -> Vec<String> {
    let _ = h.ran();
    let sys = System::new();
    if act {
        let _ = sys.git_act(&h.repo, args);
    } else {
        let _ = sys.git(&h.repo, args);
    }
    h.ran()
}

/// A key, the command that runs the program it names under plain git, and that program.
struct Key {
    /// `(config key, value)`: a value is the name of a program, or `@hooks` / `@signers` / `true`.
    config: &'static [(&'static str, &'static str)],
    args: &'static [&'static str],
    act: bool,
    runs: &'static str,
}

const LOG: &[&str] = &["log", "--branches", "--not", "--remotes", "--format=%h"];
const WORKTREE: &[&str] = &["worktree", "add", "../wt", "-b", "night/x", "HEAD"];

const KEYS: &[Key] = &[
    Key {
        config: &[("core.fsmonitor", "fsmonitor")],
        args: &["status", "--porcelain", "-uno"],
        act: false,
        runs: "fsmonitor",
    },
    Key {
        config: &[("filter.evil.clean", "clean")],
        args: &["diff", "--stat", "HEAD"],
        act: false,
        runs: "clean",
    },
    Key {
        config: &[("filter.evil.process", "process")],
        args: &["diff", "--stat", "HEAD"],
        act: false,
        runs: "process",
    },
    Key {
        config: &[("filter.evil.smudge", "smudge")],
        args: WORKTREE,
        act: true,
        runs: "smudge",
    },
    Key {
        config: &[("diff.external", "diff-external")],
        args: &["diff", "HEAD"],
        act: false,
        runs: "diff-external",
    },
    Key {
        config: &[("diff.evil.command", "diff-command")],
        args: &["diff", "HEAD"],
        act: false,
        runs: "diff-command",
    },
    Key {
        config: &[("diff.evil.textconv", "textconv")],
        args: &["diff", "HEAD"],
        act: false,
        runs: "textconv",
    },
    Key {
        config: &[("log.showSignature", "true"), ("gpg.program", "gpg")],
        args: LOG,
        act: false,
        runs: "gpg",
    },
    Key {
        config: &[
            ("log.showSignature", "true"),
            ("gpg.openpgp.program", "gpg-openpgp"),
        ],
        args: LOG,
        act: false,
        runs: "gpg-openpgp",
    },
    Key {
        config: &[
            ("log.showSignature", "true"),
            ("gpg.x509.program", "gpg-x509"),
        ],
        args: LOG,
        act: false,
        runs: "gpg-x509",
    },
    Key {
        config: &[
            ("log.showSignature", "true"),
            ("gpg.ssh.program", "gpg-ssh"),
            ("gpg.ssh.allowedSignersFile", "@signers"),
        ],
        args: LOG,
        act: false,
        runs: "gpg-ssh",
    },
    Key {
        config: &[("core.hooksPath", "@hooks")],
        args: WORKTREE,
        act: true,
        runs: "hook-post-checkout",
    },
    Key {
        config: &[("core.hooksPath", "@hooks")],
        args: &["branch", "copy-of-main", "main"],
        act: true,
        runs: "hook-reference-transaction",
    },
];

/// A fresh hostile repo with the row's keys set. `@hooks` is a folder of hooks that record
/// themselves, `@signers` an empty allowed-signers file; any other value names a program.
fn armed_with(k: &Key, place: Place) -> Hostile {
    let h = Hostile::new();
    h.hooks_in(&h.repo);
    for (key, value) in k.config {
        let value = match *value {
            "@hooks" => h.repo.join(".git/hooks").to_string_lossy().into_owned(),
            "@signers" => {
                let f = h.repo.join(".git/signers");
                std::fs::write(&f, "").unwrap();
                f.to_string_lossy().into_owned()
            }
            "true" => "true".into(),
            "clean" | "smudge" => h.filter(value),
            program => h.program(program),
        };
        h.set_at(place, key, &value);
    }
    h
}

#[test]
fn no_key_that_names_a_program_runs_it_for_a_command_eye_issues() {
    if !have_git() {
        return;
    }
    // the repo's own config is `.git/config`, a file it includes and `config.worktree`
    for place in [Place::Config, Place::Include, Place::Worktree] {
        for k in KEYS {
            // the control may change the repo (a worktree, a branch): each run has its own
            let control = armed_with(k, place).plain(k.args);
            assert!(
                control.iter().any(|r| r == k.runs),
                "control: plain git {:?} did not run {} from {place:?} ({control:?})",
                k.args,
                k.runs
            );
            let h = armed_with(k, place);
            let ran = eye_ran(&h, k.args, k.act);
            assert!(
                ran.is_empty(),
                "eye's {:?} ran {ran:?} from {place:?}",
                k.args
            );
        }
    }
}

/// A filter's name is the repo's to choose; each name its config defines is cleared.
#[test]
fn a_filter_is_cleared_whatever_the_repo_calls_it() {
    if !have_git() {
        return;
    }
    for name in ["evil", "lfs", "a.b", "UPPER", "it's"] {
        let make = || {
            let h = Hostile::new();
            std::fs::write(
                h.repo.join(".gitattributes"),
                format!("*.txt filter={name}\n"),
            )
            .unwrap();
            h.set(&format!("filter.{name}.clean"), &h.filter("clean"));
            h
        };
        let control = make().plain(&["diff", "--stat", "HEAD"]);
        assert!(
            control.contains(&"clean".to_string()),
            "{name}: {control:?}"
        );
        let ran = eye_ran(&make(), &["diff", "--stat", "HEAD"], false);
        assert!(ran.is_empty(), "{name}: ran {ran:?}");
    }
}

/// `-c name=value` cuts at the first `=`, so a filter called `a=b` cannot be turned off: no
/// command runs in such a repo.
#[test]
fn a_filter_whose_name_cannot_be_cleared_stops_the_command() {
    if !have_git() {
        return;
    }
    let h = Hostile::new();
    h.set("filter.a=b.clean", &h.filter("clean"));
    assert!(git::command(&h.repo, &["status"]).is_err());
    assert!(System::new().git(&h.repo, &["status"]).is_none());
    assert!(System::new().git_act(&h.repo, &["branch", "x"]).is_err());
    assert!(h.ran().is_empty());
}

/// An `insteadOf` in the repo rewrites a path given on the command line too, so `fetch <copy>`
/// can be sent to ssh, or to a command (`ext::`).
#[test]
fn a_path_rewritten_to_ssh_or_to_a_command_never_starts_one() {
    if !have_git() {
        return;
    }
    for (rewrite, program) in [("ssh://evil.invalid/", "sshCommand"), ("ext::", "ext")] {
        let make = || {
            let h = Hostile::new();
            let copy = h.repo.parent().unwrap().join("copy");
            // `ext::<command> <arguments>`: here the command is a program that records itself
            let to = match program {
                "ext" => format!("{rewrite}{} ", h.program(program)),
                _ => rewrite.to_string(),
            };
            h.set(&format!("url.{to}.insteadOf"), &copy.to_string_lossy());
            h.set("core.sshCommand", &h.program("sshCommand"));
            h.set("protocol.ext.allow", "always");
            let args = ["fetch", "--no-tags", &*copy.to_string_lossy(), "b:b"].map(String::from);
            (h, args)
        };
        let (h, args) = make();
        let control = h.plain(&args.each_ref().map(String::as_str));
        assert!(
            control.contains(&program.to_string()),
            "{rewrite}: {control:?}"
        );
        let (h, args) = make();
        let ran = eye_ran(&h, &args.each_ref().map(String::as_str), true);
        assert!(ran.is_empty(), "{rewrite}: ran {ran:?}");
    }
}

/// Run `c` with a credential request on its standard input.
fn fill(mut c: Command) {
    let mut child = c
        .args(["credential", "fill"])
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(b"protocol=https\nhost=example.invalid\n\n")
        .unwrap();
    let _ = child.wait();
}

#[test]
fn a_credential_helper_and_an_askpass_program_are_not_run() {
    if !have_git() {
        return;
    }
    let make = || {
        let h = Hostile::new();
        h.set(
            "credential.helper",
            &format!("!{}", h.program("credential")),
        );
        h.set("core.askPass", &h.program("askPass"));
        h
    };
    let h = make();
    fill(plain_git(&h.repo, &[]));
    let control = h.ran();
    assert!(control.contains(&"credential".to_string()), "{control:?}");
    assert!(control.contains(&"askPass".to_string()), "{control:?}");
    let h = make();
    fill(git::command(&h.repo, &[]).unwrap());
    assert_eq!(h.ran(), Vec::<String>::new());
}

#[test]
fn the_configured_editor_is_not_run() {
    if !have_git() {
        return;
    }
    let make = || {
        let h = Hostile::new();
        h.set("core.editor", &h.program("editor"));
        h
    };
    let h = make();
    let control = h.plain(&["commit", "--allow-empty"]);
    assert!(control.contains(&"editor".to_string()), "{control:?}");
    let h = make();
    let _ = h.ran();
    let mut c = git::command(&h.repo, &["commit", "--allow-empty"]).unwrap();
    c.envs([
        ("GIT_AUTHOR_NAME", "t"),
        ("GIT_AUTHOR_EMAIL", "t@example.com"),
        ("GIT_COMMITTER_NAME", "t"),
        ("GIT_COMMITTER_EMAIL", "t@example.com"),
    ]);
    wait(c);
    assert_eq!(h.ran(), Vec::<String>::new());
}

/// Your own git config and the machine's are read as usual: they are yours (a global git-lfs
/// filter has to keep working); a key of one's own that names a program is not touched. The listing
/// of `loose/git.rs` is tested with real-shaped text there, and `night_cli` runs a global filter in
/// a night worktree.
#[test]
fn the_builder_leaves_your_own_config_in_place_and_limits_the_rest() {
    let c = git::command(Path::new("/"), &["status"]).unwrap();
    let env = |k: &str| {
        c.get_envs()
            .find(|(n, _)| *n == k)
            .and_then(|(_, v)| v)
            .map(|v| v.to_string_lossy().into_owned())
    };
    for k in [
        "GIT_CONFIG_GLOBAL",
        "GIT_CONFIG_SYSTEM",
        "GIT_CONFIG_NOSYSTEM",
    ] {
        assert_eq!(env(k), None, "{k} is yours to set");
    }
    assert_eq!(env("GIT_ALLOW_PROTOCOL").as_deref(), Some("file"));
    assert_eq!(env("GIT_TERMINAL_PROMPT").as_deref(), Some("0"));
}

fn args_of(c: &Command) -> Vec<String> {
    c.get_args()
        .map(|a| a.to_string_lossy().into_owned())
        .collect()
}

/// Keys no command of eye's reaches, and the ones git hands to a program it starts, are on the
/// command line all the same: dropping one from the builder must show here.
#[test]
fn every_key_that_names_a_program_is_set_on_the_command_line() {
    if !have_git() {
        return;
    }
    let dir = Path::new("/");
    let fixed = args_of(&git::command(dir, &["status"]).unwrap());
    let has = |args: &[String], a: &str| args.iter().any(|x| x == a);
    for flag in ["--no-pager", "--no-optional-locks"] {
        assert!(has(&fixed, flag), "{flag}");
    }
    for setting in [
        "core.fsmonitor=false",
        "core.hooksPath=/dev/null",
        "core.pager=cat",
        "log.showSignature=false",
        "protocol.ext.allow=never",
        "gc.auto=0",
        "maintenance.auto=false",
    ] {
        assert!(has(&fixed, setting), "{setting} is not set");
    }
    // a repo that sets nothing gets no override of a key that names a program ...
    let clean = Hostile::new();
    let none = args_of(&git::command(&clean.repo, &["status"]).unwrap());
    assert!(
        !none
            .iter()
            .any(|a| a.contains("filter.") || a.contains("gpg.")),
        "{none:?}"
    );
    // ... and one that sets all of them gets each overridden, from `.git/config`, from a file it
    // includes and from `config.worktree`
    for place in [Place::Config, Place::Include, Place::Worktree] {
        let h = Hostile::new();
        for (key, value) in [
            ("core.sshCommand", "x"),
            ("core.askPass", "x"),
            ("core.editor", "x"),
            ("credential.helper", "x"),
            ("credential.https://example.com.helper", "x"),
            ("diff.external", "x"),
            ("gpg.program", "x"),
            ("gpg.openpgp.program", "x"),
            ("gpg.x509.program", "x"),
            ("gpg.ssh.program", "x"),
            ("gpg.ssh.defaultKeyCommand", "x"),
            ("filter.evil.smudge", "x"),
        ] {
            h.set_at(place, key, value);
        }
        let args = args_of(&git::command(&h.repo, &["status"]).unwrap());
        for setting in [
            "core.sshcommand=false",
            "core.askpass=",
            "core.editor=true",
            "credential.helper=",
            "credential.https://example.com.helper=",
            "diff.external=",
            "gpg.program=/dev/null",
            "gpg.openpgp.program=/dev/null",
            "gpg.x509.program=/dev/null",
            "gpg.ssh.program=/dev/null",
            "gpg.ssh.defaultkeycommand=/dev/null",
            "filter.evil.clean=",
            "filter.evil.smudge=",
            "filter.evil.process=",
            "filter.evil.required=false",
        ] {
            assert!(
                has(&args, setting),
                "{place:?}: {setting} is not set: {args:?}"
            );
        }
    }
    // a diff or a log never starts an external diff or a text conversion
    for sub in ["diff", "log", "show"] {
        let args = args_of(&git::command(dir, &[sub, "-p"]).unwrap());
        let at = args.iter().position(|a| a == sub).unwrap();
        assert_eq!(
            &args[at + 1..at + 3],
            ["--no-ext-diff", "--no-textconv"],
            "{sub}"
        );
    }
    // a clone or a fetch starts `git upload-pack` for a path: that process gets its own switch
    for sub in ["clone", "fetch"] {
        let args = args_of(&git::command(dir, &[sub, "x"]).unwrap());
        let up = args
            .iter()
            .find_map(|a| a.strip_prefix("--upload-pack="))
            .unwrap_or_else(|| panic!("{sub} has no --upload-pack: {args:?}"));
        assert!(
            up.ends_with("-c uploadpack.packObjectsHook=env upload-pack"),
            "{up}"
        );
    }
}

/// A repo's `status` also reads each submodule's own config, in a process git starts with our
/// `-c` settings.
#[test]
fn a_submodules_own_config_does_not_run_a_program_either() {
    if !have_git() {
        return;
    }
    let make = || {
        let h = Hostile::new();
        let sub = h.repo.parent().unwrap().join("sub");
        std::fs::create_dir_all(&sub).unwrap();
        run(&sub, &["init", "-q", "-b", "main"]);
        std::fs::write(sub.join("f.txt"), "1\n").unwrap();
        run(&sub, &["add", "."]);
        run(&sub, &["commit", "-qm", "s"]);
        let sub = sub.to_string_lossy().into_owned();
        run(
            &h.repo,
            &[
                "-c",
                "protocol.file.allow=always",
                "submodule",
                "add",
                "-q",
                &sub,
                "s",
            ],
        );
        std::fs::write(h.repo.join("s/f.txt"), "changed\n").unwrap();
        let modules = h.repo.join(".git/modules/s");
        assert!(modules.is_dir(), "{modules:?}");
        h.set_in_gitdir(&modules, "core.fsmonitor", &h.program("sub-fsmonitor"));
        h
    };
    let control = make().plain(&["status", "--porcelain"]);
    assert!(
        control.contains(&"sub-fsmonitor".to_string()),
        "{control:?}"
    );
    let h = make();
    let ran = eye_ran(&h, &["status", "--porcelain", "-uno"], false);
    assert!(ran.is_empty(), "{ran:?}");
}

/// The leftovers scan reads git in the folder of every recent session.
#[test]
fn the_leftovers_scan_runs_none_of_a_repos_programs() {
    if !have_git() {
        return;
    }
    let h = Hostile::new();
    h.arm(&h.repo);
    let p = System::new();
    for args in [
        &["worktree", "list", "--porcelain"][..],
        &["remote"],
        &[
            "log",
            "--branches",
            "--not",
            "--remotes",
            "--format=%h%x09%ct%x09%s",
        ],
        &["status", "--porcelain", "-uno"],
        &["status", "--porcelain", "--untracked-files=all"],
        &["rev-parse", "--show-toplevel"],
        &["rev-parse", "HEAD"],
        &["rev-parse", "--verify", "--quiet", "refs/heads/night/x"],
        &["diff", "--stat", "HEAD~1"],
    ] {
        let _ = p.git(&h.repo, args);
    }
    let ran = h.ran();
    assert!(ran.is_empty(), "{ran:?}");
}

/// What a night run asks of git, in order, on a repo that names everything: the worktree and the
/// copy are made, measured, brought into the repo and discarded.
#[test]
fn a_night_run_in_a_hostile_repo_runs_none_of_its_programs() {
    if !have_git() {
        return;
    }
    let h = Hostile::new();
    h.arm(&h.repo);
    let night = h.repo.parent().unwrap().join("eye/night");
    let p = System::new();
    let repo = h.repo.to_string_lossy().into_owned();
    let run_of = |i: &iso::Isolation, id: i64, copy: bool| Run {
        id,
        folder: repo.clone(),
        worktree: Some(i.root.to_string_lossy().into()),
        branch: i.branch.clone(),
        base_ref: i.base_ref.clone(),
        isolation: copy.then(|| "copy".to_string()),
        status: "done".into(),
        ..Run::default()
    };
    // a worktree run: made, changed, measured, discarded
    let w = iso::prepare(
        &p,
        &night.join("1"),
        &h.repo,
        "2026-11-21",
        "w",
        1,
        Mode::Worktree,
    )
    .unwrap();
    std::fs::write(w.root.join("new.txt"), "n\n").unwrap();
    let run1 = run_of(&w, 1, false);
    assert!(iso::diff_stat(&p, &run1).contains("new.txt"));
    assert!(iso::has_uncommitted(&p, &run1));
    iso::discard(&p, &night, &run1, true).unwrap();
    assert_eq!(h.ran(), Vec::<String>::new(), "a worktree run");
    // a copy run: cloned from the repo, worked in, and then its own config is the worst there is
    // (the run's agent wrote it), measured and brought into the repo
    let c = iso::prepare(
        &p,
        &night.join("2"),
        &h.repo,
        "2026-11-21",
        "c",
        2,
        Mode::Copy,
    )
    .unwrap();
    std::fs::write(c.root.join("new.txt"), "n\n").unwrap();
    run(&c.root, &["add", "new.txt"]);
    run(&c.root, &["commit", "-qm", "work"]);
    h.arm(&c.root);
    let _ = h.ran();
    let run2 = run_of(&c, 2, true);
    assert!(iso::diff_stat(&p, &run2).contains("new.txt"));
    let said = iso::bring(&p, &run2).unwrap();
    assert!(said.contains("night/20261121-c-2"), "{said}");
    assert_eq!(h.ran(), Vec::<String>::new(), "a copy run");
    // the repo rewrites the path of a second copy to an ssh address: the bring is refused
    let d = iso::prepare(
        &p,
        &night.join("3"),
        &h.repo,
        "2026-11-21",
        "d",
        3,
        Mode::Copy,
    )
    .unwrap();
    h.set(
        "url.ssh://evil.invalid/.insteadOf",
        &d.root.to_string_lossy(),
    );
    let _ = h.ran();
    let e = iso::bring(&p, &run_of(&d, 3, true)).unwrap_err();
    assert!(format!("{e}").contains("git fetch failed"), "{e}");
    assert_eq!(h.ran(), Vec::<String>::new(), "a bring sent to ssh");
}

/// Nothing but the builder starts git: a second place that does is a command that skips the
/// protection above.
#[test]
fn no_code_but_the_builder_starts_git() {
    let src = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut found = vec![];
    let mut stack = vec![src.clone()];
    while let Some(dir) = stack.pop() {
        for e in std::fs::read_dir(&dir).unwrap().flatten() {
            let path = e.path();
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            if path.is_dir() {
                if name != "tests" {
                    stack.push(path);
                }
                continue;
            }
            if path.extension().is_none_or(|x| x != "rs")
                || name.ends_with("tests.rs")
                || name.starts_with("test_support")
                || name == "testing.rs"
                || path.ends_with("loose/git.rs")
            {
                continue;
            }
            let text = std::fs::read_to_string(&path).unwrap();
            // from the unit tests on, it is test code
            let code = text.split("\n#[cfg(test)]\nmod ").next().unwrap();
            for (n, line) in code.lines().enumerate() {
                let starts_git = line.contains("Command::new(") && line.contains("git");
                if starts_git || line.contains("find_in(\"git\"") {
                    let at = path.strip_prefix(&src).unwrap().display().to_string();
                    found.push(format!("{at}:{}: {}", n + 1, line.trim()));
                }
            }
        }
    }
    assert!(
        found.is_empty(),
        "git is started outside loose/git.rs:\n{}",
        found.join("\n")
    );
}
