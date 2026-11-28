//! The rules the barrier gives a night run for the user's refs and for the run's own git pointer,
//! and the credentials the sandbox may not read. The repos are real and temporary.

use super::outside_tests::{denied, edit_denied, world};
use super::tests::{git, repo};
use super::*;
use crate::loose::System;
use std::path::PathBuf;

// ---------- the barrier: where git looks, and the user's refs ----------

#[test]
fn a_worktree_run_may_not_rewrite_its_git_pointer_or_where_it_points() {
    let w = world(Mode::Worktree);
    let b = w.plan();
    let admin = w.admin();
    for p in [
        w.made.root.join(".git"),
        admin.join("commondir"),
        admin.join("gitdir"),
        admin.join("config.worktree"),
    ] {
        assert!(denied(&b, &p), "{} is writable", p.display());
        assert!(
            edit_denied(&b, &p),
            "{} is open to the file tools",
            p.display()
        );
    }
    // git needs the rest of its own folder for a commit
    assert!(b.allow_write.contains(&admin));
    assert!(!denied(&b, &admin));
    // a file for the rule to hold, empty: git reads it as no settings
    assert_eq!(
        std::fs::read_to_string(admin.join("config.worktree")).unwrap(),
        ""
    );
    // and the settings the run is started with say so
    let v: serde_json::Value =
        serde_json::from_str(&barrier::settings(&b, &launch::DENY, &[], true)).unwrap();
    let deny = v["sandbox"]["filesystem"]["denyWrite"].as_array().unwrap();
    assert!(deny
        .iter()
        .any(|d| d.as_str() == w.made.root.join(".git").to_str()));
}

#[test]
fn a_worktree_run_may_not_move_the_users_branches_tags_or_reflog() {
    let tmp = tempfile::tempdir().unwrap();
    let base = tmp.path().canonicalize().unwrap();
    let orig = base.join("proj");
    repo(&orig);
    // what a clone leaves: every branch, tag and remote-tracking ref in `packed-refs` only
    git(&orig, &["branch", "feature/x"]);
    git(&orig, &["branch", "other"]);
    git(&orig, &["branch", "night/old"]);
    git(&orig, &["tag", "v1"]);
    git(&orig, &["update-ref", "refs/remotes/origin/main", "HEAD"]);
    git(&orig, &["pack-refs", "--all", "--prune"]);
    git(&orig, &["branch", "late"]);
    let made = iso::prepare(
        &System::new(),
        &base.join("eye/night/1"),
        &orig,
        "2026-11-21",
        "x",
        1,
        Mode::Worktree,
    )
    .unwrap();
    let b = barrier::plan(&made.root, std::slice::from_ref(&orig), false);
    let heads = orig.join(".git/refs/heads");
    assert!(
        !heads.join("main").exists(),
        "the branch has no file of its own: a new file would move it"
    );
    for p in [
        heads.join("main"),
        heads.join("other"),
        heads.join("feature/x"),
        heads.join("late"),
        orig.join(".git/refs/tags"),
        orig.join(".git/refs/remotes"),
        orig.join(".git/packed-refs"),
        orig.join(".git/logs/HEAD"),
    ] {
        assert!(denied(&b, &p), "{} is writable", p.display());
        assert!(
            edit_denied(&b, &p),
            "{} is open to the file tools",
            p.display()
        );
    }
    // the run's own branches stay writable: it commits on `night/...`
    for p in [heads.join("night"), heads.join("night/old"), heads.clone()] {
        assert!(!denied(&b, &p), "{} is denied", p.display());
    }
    assert!(b.allow_write.contains(&heads.join("night")));
}

#[test]
fn a_repo_without_packed_refs_has_them_denied_too() {
    let w = world(Mode::Worktree);
    assert!(!w.orig.join(".git/packed-refs").exists());
    // a file made there could add tags that no `refs/tags` rule sees
    assert!(denied(&w.plan(), &w.orig.join(".git/packed-refs")));
}

#[test]
fn the_other_worktrees_and_the_submodules_of_the_repo_are_denied_but_not_the_runs_own() {
    let w = world(Mode::Worktree);
    let other = w.orig.parent().unwrap().join("other");
    git(
        &w.orig,
        &["worktree", "add", other.to_str().unwrap(), "-b", "b2"],
    );
    std::fs::create_dir_all(w.orig.join(".git/modules/sub")).unwrap();
    let b = w.plan();
    assert!(denied(&b, &w.orig.join(".git/worktrees/other")));
    assert!(denied(&b, &w.orig.join(".git/modules/sub")));
    assert!(!denied(&b, &w.admin()));
}

#[test]
fn a_worktree_of_the_same_name_in_another_protected_repo_is_not_taken_for_the_runs_own() {
    // a continued session whose original folder is in another repo, which has a worktree `wt` too
    let w = world(Mode::Worktree);
    let elsewhere = w.orig.parent().unwrap().join("elsewhere");
    repo(&elsewhere);
    let theirs = w.orig.parent().unwrap().join("theirs/wt");
    git(
        &elsewhere,
        &["worktree", "add", theirs.to_str().unwrap(), "-b", "t"],
    );
    let b = barrier::plan(&w.made.root, &[w.orig.clone(), elsewhere.clone()], false);
    assert!(denied(&b, &elsewhere.join(".git/worktrees/wt")));
    assert!(!denied(&b, &w.admin()));
}

#[test]
fn a_copy_run_may_not_rewrite_the_config_or_hooks_of_its_own_repo() {
    let w = world(Mode::Copy);
    let b = w.plan();
    for p in [
        w.made.root.join(".git/config"),
        w.made.root.join(".git/hooks"),
    ] {
        assert!(denied(&b, &p), "{} is writable", p.display());
    }
    // the run still commits: objects, refs, index and HEAD of the copy are its own
    assert!(!denied(&b, &w.made.root.join(".git/index")));
    assert!(!denied(&b, &w.made.root.join(".git/refs")));
}

// ---------- the sandbox may not read credentials or eye's transcripts ----------

/// A home with every credential file of the list and an eye folder with all of its parts.
fn secrets_world() -> (tempfile::TempDir, PathBuf, PathBuf) {
    let tmp = tempfile::tempdir().unwrap();
    let base = tmp.path().canonicalize().unwrap();
    let (home, eye) = (base.join("home"), base.join("home/.agent-eye"));
    for d in [
        ".ssh",
        ".aws",
        ".config/gh",
        ".docker",
        ".kube",
        ".gnupg",
        ".agent-eye/archive",
        ".agent-eye/backups",
        ".agent-eye/logs",
        ".agent-eye/queue",
        ".agent-eye/bin",
        ".agent-eye/night",
    ] {
        std::fs::create_dir_all(home.join(d)).unwrap();
    }
    for f in [
        ".netrc",
        ".npmrc",
        ".pypirc",
        ".cargo/credentials.toml",
        ".agent-eye/board.token",
        ".agent-eye/eye.db",
        ".agent-eye/config.toml",
    ] {
        std::fs::create_dir_all(home.join(f).parent().unwrap()).unwrap();
        std::fs::write(home.join(f), "x").unwrap();
    }
    (tmp, home, eye)
}

#[test]
fn the_sandbox_may_not_read_credentials_or_eyes_transcripts_but_eye_keeps_working() {
    let (_tmp, home, eye) = secrets_world();
    let got = barrier::secret_paths(Some(&home), &eye);
    for p in [
        ".ssh",
        ".aws",
        ".config/gh",
        ".netrc",
        ".npmrc",
        ".cargo/credentials.toml",
        ".pypirc",
        ".docker",
        ".kube",
        ".gnupg",
        ".agent-eye/archive",
        ".agent-eye/backups",
        ".agent-eye/board.token",
        ".agent-eye/logs",
        ".agent-eye/queue",
    ] {
        assert!(got.contains(&home.join(p)), "{p} can be read: {got:?}");
    }
    // `eye` and the /eye skill read the database, the config and the links of `bin`
    for p in [
        ".agent-eye/eye.db",
        ".agent-eye/bin",
        ".agent-eye/config.toml",
        ".agent-eye/night",
        ".agent-eye",
        ".cargo/credentials",
    ] {
        assert!(!got.contains(&home.join(p)), "{p} is listed: {got:?}");
    }
    assert_eq!(got.len(), 15, "{got:?}");
    // the settings of a run carry them as `denyRead`, next to `allowRead` for eye's own links
    let mut b = barrier::Barrier {
        deny_read: got.clone(),
        ..Default::default()
    };
    b.allow_reading(&eye.join("bin"));
    let v: serde_json::Value =
        serde_json::from_str(&barrier::settings(&b, &launch::DENY, &[], true)).unwrap();
    let fs = &v["sandbox"]["filesystem"];
    assert_eq!(fs["denyRead"].as_array().unwrap().len(), got.len());
    // the file-reading tool is not the sandbox's: it gets rules for a file and for a folder
    let rules: Vec<&str> = v["permissions"]["deny"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|r| r.as_str())
        .collect();
    let ssh = home.join(".ssh");
    for r in [
        format!("Read(/{})", ssh.display()),
        format!("Read(/{}/**)", ssh.display()),
    ] {
        assert!(rules.contains(&r.as_str()), "{r} is not in {rules:?}");
    }
    assert_eq!(
        rules.iter().filter(|r| r.starts_with("Read(")).count(),
        2 * got.len()
    );
    assert_eq!(fs["allowRead"], serde_json::json!([eye.join("bin")]));
}

#[test]
fn a_missing_credential_file_is_left_out_and_a_home_that_is_unknown_leaves_only_eyes_own() {
    let (_tmp, home, eye) = secrets_world();
    std::fs::remove_dir_all(home.join(".ssh")).unwrap();
    std::fs::remove_file(home.join(".agent-eye/board.token")).unwrap();
    let got = barrier::secret_paths(Some(&home), &eye);
    assert!(!got.contains(&home.join(".ssh")) && !got.contains(&eye.join("board.token")));
    let eye_only = barrier::secret_paths(None, &eye);
    assert!(eye_only.iter().all(|p| p.starts_with(&eye)), "{eye_only:?}");
    assert_eq!(eye_only.len(), 4);
    // an empty list leaves the key out of the settings
    let b = barrier::Barrier::default();
    let v: serde_json::Value =
        serde_json::from_str(&barrier::settings(&b, &launch::DENY, &[], true)).unwrap();
    assert!(v["sandbox"]["filesystem"].get("denyRead").is_none());
}

#[test]
fn a_folder_reached_through_a_link_is_listed_in_both_spellings() {
    let (tmp, home, eye) = secrets_world();
    let link = tmp.path().canonicalize().unwrap().join("link");
    std::os::unix::fs::symlink(&eye, &link).unwrap();
    let got = barrier::secret_paths(Some(&home), &link);
    assert!(got.contains(&link.join("archive")) && got.contains(&eye.join("archive")));
}
