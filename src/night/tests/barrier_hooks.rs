//! The barrier of a Claude run: its hooks, its settings and the network it reaches.

use super::*;

use super::barrier;

/// Run the hook command of the barrier on one tool call, as Claude Code does: JSON on stdin.
fn hook_says(cmd: &str, input: &str) -> i32 {
    use std::io::Write;
    let mut c = Command::new("sh")
        .args(["-c", cmd])
        .stdin(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()
        .unwrap();
    c.stdin.take().unwrap().write_all(input.as_bytes()).unwrap();
    c.wait().unwrap().code().unwrap()
}

#[test]
fn the_hook_blocks_the_file_tools_and_bash_in_a_guarded_folder_only() {
    let guard = vec![
        PathBuf::from("/Users/me/my code"),
        PathBuf::from("/Users/me/app"),
    ];
    let files = barrier::hook_command(&guard, false).unwrap();
    let bash = barrier::hook_command(&guard, true).unwrap();
    for p in [
        "/Users/me/app/src/a.rs",
        "/Users/me/my code/new.txt",
        "/run/wt/../../Users/me/app/x",
        "../app/x",
    ] {
        assert_eq!(hook_says(&files, &call("file_path", p)), 2, "{p}");
    }
    assert_eq!(
        hook_says(&files, &call("notebook_path", "/Users/me/app/n.ipynb")),
        2
    );
    for p in [
        "/run/wt/a.rs",
        "/Users/me/app2/a.rs",
        "/Users/me/application",
    ] {
        assert_eq!(hook_says(&files, &call("file_path", p)), 0, "{p}");
    }
    for c in [
        "touch /Users/me/app/x",
        "cd /Users/me/app && ls",
        "echo z > '/Users/me/my code/x'",
        "ls /Users/me/app; ls",
        "(cd /Users/me/app)",
    ] {
        assert_eq!(hook_says(&bash, &call("command", c)), 2, "{c}");
    }
    for c in [
        "ls",
        "git add -A && git commit -m x",
        "touch /Users/me/app2/x",
        "cat /run/wt/app/x",
    ] {
        assert_eq!(hook_says(&bash, &call("command", c)), 0, "{c}");
    }
    // a name the hook cannot quote safely is left to the rules, and with nothing left there is no hook
    assert!(barrier::hook_command(&[PathBuf::from("/a'b")], true).is_none());
}

#[test]
fn a_worktree_run_may_write_its_own_folder_and_its_git_but_not_the_original() {
    let tmp = tempfile::tempdir().unwrap();
    let orig = tmp.path().join("orig").canonicalize().unwrap_or_else(|_| {
        std::fs::create_dir_all(tmp.path().join("orig")).unwrap();
        tmp.path().join("orig").canonicalize().unwrap()
    });
    repo(&orig);
    let wt = tmp.path().canonicalize().unwrap().join("run/wt");
    std::fs::create_dir_all(wt.parent().unwrap()).unwrap();
    git(
        &orig,
        &["worktree", "add", &wt.to_string_lossy(), "-b", "night/x"],
    );
    let b = barrier::plan(&wt, std::slice::from_ref(&orig), false);
    let has = |v: &[PathBuf], p: PathBuf| v.contains(&p);
    assert!(has(&b.allow_write, wt.clone()));
    assert!(has(&b.allow_write, orig.join(".git/objects")));
    assert!(has(&b.allow_write, orig.join(".git/refs/heads/night")));
    assert!(b
        .allow_write
        .iter()
        .any(|p| p.starts_with(orig.join(".git/worktrees"))));
    // every entry but .git, and the parts of .git that change behaviour
    assert!(has(&b.deny_write, orig.join("a.txt")));
    assert!(has(&b.deny_write, orig.join("sub")));
    assert!(has(&b.deny_write, orig.join(".git/hooks")));
    assert!(has(&b.deny_write, orig.join(".git/config")));
    assert!(!has(&b.deny_write, orig.join(".git")));
    assert!(!has(&b.deny_write, orig.clone()));
    assert!(b
        .deny_edit
        .contains(&format!("Edit(/{}/**)", orig.join("sub").to_string_lossy())));
    assert!(b
        .deny_edit
        .contains(&format!("Edit(/{})", orig.join("a.txt").to_string_lossy())));
    assert_eq!(b.guard, vec![orig.clone()]);
    // a run that started in a sub-folder protects the whole repo
    let sub_only = barrier::plan(&wt, &[orig.join("sub")], false);
    assert!(sub_only.guard.contains(&orig));
    // the commit a run makes works with exactly what it may write? git itself decides; here only
    // that the pointer file was read: the worktree's own git folder is allowed
    let gitdir = std::fs::read_to_string(wt.join(".git")).unwrap();
    let gd = gitdir
        .trim()
        .trim_start_matches("gitdir:")
        .trim()
        .to_string();
    assert!(b.allow_write.iter().any(|p| p.to_string_lossy() == gd));
}

#[test]
fn a_plain_folder_is_denied_whole() {
    let tmp = tempfile::tempdir().unwrap();
    let orig = tmp.path().join("plain");
    std::fs::create_dir_all(&orig).unwrap();
    std::fs::write(orig.join("a.txt"), "x").unwrap();
    let work = tmp.path().join("run/work");
    std::fs::create_dir_all(&work).unwrap();
    let b = barrier::plan(&work, std::slice::from_ref(&orig), false);
    assert!(b.deny_write.contains(&orig));
    assert!(b
        .deny_edit
        .contains(&format!("Edit(/{}/**)", orig.to_string_lossy())));
    assert!(b.allow_write.contains(&work));
}

#[test]
fn the_settings_of_a_run_turn_the_sandbox_on_and_keep_the_push_deny_list() {
    let b = barrier::Barrier {
        allow_read: vec![],
        allow_write: vec![PathBuf::from("/run/wt")],
        deny_write: vec![PathBuf::from("/orig/a.txt")],
        deny_read: vec![PathBuf::from("/home/me/.ssh")],
        deny_edit: vec!["Edit(//orig/a.txt)".into()],
        guard: vec![PathBuf::from("/orig")],
    };
    let v: serde_json::Value = serde_json::from_str(&barrier::settings(
        &b,
        &launch::DENY,
        &Config::default().night.network_list(),
        true,
    ))
    .unwrap();
    let sb = &v["sandbox"];
    assert!(sb["enabled"].as_bool().unwrap());
    assert!(sb["failIfUnavailable"].as_bool().unwrap());
    assert!(!sb["allowUnsandboxedCommands"].as_bool().unwrap());
    assert_eq!(sb["filesystem"]["allowWrite"][0], "/run/wt");
    assert_eq!(sb["filesystem"]["denyWrite"][0], "/orig/a.txt");
    assert_eq!(sb["filesystem"]["denyRead"][0], "/home/me/.ssh");
    let deny = v["permissions"]["deny"].as_array().unwrap();
    assert!(deny.iter().any(|d| d == "Bash(git push*)"));
    assert!(deny.iter().any(|d| d == "Edit(//orig/a.txt)"));
    let hooks = v["hooks"]["PreToolUse"].as_array().unwrap();
    assert_eq!(hooks.len(), 2);
    // without a sandbox the rules and the hooks stay, the sandbox section goes
    let v: serde_json::Value =
        serde_json::from_str(&barrier::settings(&b, &launch::DENY, &[], false)).unwrap();
    assert!(v.get("sandbox").is_none() && v["permissions"]["deny"].is_array());
}

#[test]
fn a_run_without_a_sandbox_is_refused_unless_the_user_allows_it() {
    let no = cfg_with("");
    let yes = cfg_with("allow_unsandboxed = true");
    assert!(!Config::default().night.allow_unsandboxed);
    assert!(barrier::gate_with(&no, Ok(())).unwrap());
    let why = barrier::gate_with(&no, Err("it needs bwrap".into()))
        .unwrap_err()
        .to_string();
    assert!(
        why.contains("it needs bwrap") && why.contains("allow_unsandboxed"),
        "{why}"
    );
    assert!(!barrier::gate_with(&yes, Err("it needs bwrap".into())).unwrap());
    assert!(barrier::gate_with(&yes, Ok(())).unwrap());
}

#[test]
fn the_claude_command_carries_the_barrier_settings_and_codex_does_not() {
    let cfg = Config::default();
    let s = launch::build(
        &cfg,
        &run_of("claude", "session"),
        "claude",
        Path::new("/w"),
        Some("n"),
        Some("{\"sandbox\":{}}"),
    );
    assert_eq!(after(&s.args, "--settings"), "{\"sandbox\":{}}");
    assert!(after(&s.args, "--disallowedTools").contains("git push"));
    let c = launch::build(
        &cfg,
        &run_of("codex", "session"),
        "codex",
        Path::new("/w"),
        None,
        Some("{}"),
    );
    assert!(!c.args.contains(&"--settings".to_string()));
}

#[test]
fn git_acts_do_not_wait_for_the_repos_hooks_and_never_page() {
    use crate::loose::Probe;
    let tmp = tempfile::tempdir().unwrap();
    let dir = tmp.path().join("r");
    repo(&dir);
    git(&dir, &["branch", "night/gone"]);
    // a hook that stalls (an earlier DISCARD printed "git did not answer in time")
    let hook = dir.join(".git/hooks/reference-transaction");
    std::fs::write(&hook, "#!/bin/sh\nsleep 20\n").unwrap();
    {
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&hook, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let t = std::time::Instant::now();
    let out = System::new().git_act(&dir, &["branch", "-D", "night/gone"]);
    assert!(out.is_ok(), "{out:?}");
    assert!(t.elapsed().as_secs() < 10, "took {:?}", t.elapsed());
    let branches = git(&dir, &["branch", "--list", "night/*"]);
    assert!(branches.is_empty(), "{branches}");
}

/// The `sandbox.network` section of the settings of a run with this `[night] network`.
fn network_section(cfg: &Config) -> serde_json::Value {
    let b = barrier::Barrier::default();
    let v: serde_json::Value = serde_json::from_str(&barrier::settings(
        &b,
        &launch::DENY,
        &cfg.night.network_list(),
        true,
    ))
    .unwrap();
    v["sandbox"]["network"].clone()
}

#[test]
fn bash_in_a_run_reaches_no_host_unless_the_config_lists_one() {
    // a package registry takes uploads, so a run that can reach one can send out what it read
    let n = network_section(&Config::default());
    assert_eq!(n["allowedDomains"], serde_json::json!([]));
    assert!(n["strictAllowlist"].as_bool().unwrap());
    // `network = []` in a config is the same as no key
    let n = network_section(&Config::parse("[night]\nnetwork = []\n").unwrap());
    assert_eq!(n["allowedDomains"], serde_json::json!([]));
}

#[test]
fn a_config_that_lists_hosts_keeps_its_list_and_no_git_host_is_ever_reachable() {
    // the list of 0.4 and 0.5.0-rc.3, written out in a config
    let old = [
        "registry.npmjs.org",
        "pypi.org",
        "files.pythonhosted.org",
        "crates.io",
        "index.crates.io",
        "static.crates.io",
        "proxy.golang.org",
    ];
    let toml = format!(
        "[night]\nnetwork = [{}]\n",
        old.map(|h| format!("\"{h}\"")).join(", ")
    );
    let n = network_section(&Config::parse(&toml).unwrap());
    let allowed: Vec<&str> = n["allowedDomains"]
        .as_array()
        .unwrap()
        .iter()
        .map(|d| d.as_str().unwrap())
        .collect();
    assert_eq!(allowed, old);
    for h in ["github.com", "gitlab.com", "bitbucket.org"] {
        assert!(!allowed.contains(&h), "{h}");
        assert!(n["deniedDomains"]
            .as_array()
            .unwrap()
            .iter()
            .any(|d| d == h));
    }
    // without a sandbox there is no network section at all
    let b = barrier::Barrier::default();
    let v: serde_json::Value =
        serde_json::from_str(&barrier::settings(&b, &launch::DENY, &[], false)).unwrap();
    assert!(v.get("sandbox").is_none());
}

#[test]
fn publishing_and_remote_tools_are_denied() {
    for r in [
        "Bash(npm publish*)",
        "Bash(cargo publish*)",
        "Bash(twine upload*)",
        "Bash(gem push*)",
        "Bash(docker push*)",
        "Bash(gh*)",
        "Bash(ssh*)",
        "Bash(scp*)",
        "Bash(git push*)",
    ] {
        assert!(launch::DENY.contains(&r), "{r}");
    }
}

#[test]
fn accept_edits_allows_only_build_and_test_commands() {
    let cfg = Config::parse("[night]\nclaude_permission = \"acceptEdits\"\n").unwrap();
    let s = launch::build(
        &cfg,
        &run_of("claude", "idea"),
        "claude",
        Path::new("/w"),
        None,
        None,
    );
    let allow = after(&s.args, "--allowedTools");
    for broad in [
        "Bash(npm *)",
        "Bash(cargo *)",
        "Bash(npx *)",
        "Bash(python*)",
        "Bash(go *)",
        "Bash(make*)",
    ] {
        assert!(!allow.split(',').any(|a| a == broad), "{broad}");
    }
    for ok in [
        "Bash(npm test*)",
        "Bash(cargo test*)",
        "Bash(python -m pytest*)",
        "Bash(go test*)",
        "Bash(make test*)",
    ] {
        assert!(allow.split(',').any(|a| a == ok), "{ok}");
    }
}
