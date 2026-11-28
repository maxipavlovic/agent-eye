use super::*;

#[test]
fn loose_stop_asks_first_and_ends_a_process_this_test_started() {
    if !have("sleep") {
        return;
    }
    let w = World::new();
    let id = w.session(1, "Run a server", &w.dir("srv"), None, 5);
    let mut child = Command::new("sleep").arg("600").spawn().unwrap();
    let info = System::new().proc_info(child.id()).expect("the child runs");
    let key = format!("proc:{}:{}", child.id(), info.start);
    w.loose_row(
        &id,
        &key,
        "process",
        "sleep is still running",
        &format!("sleep (pid {})", child.id()),
    );

    // without --yes and without a terminal, nothing is stopped
    let said = w.err(&["loose", "stop", &key]);
    assert!(said.contains("not a terminal"), "{said}");
    assert!(
        child.try_wait().unwrap().is_none(),
        "the process must still run"
    );

    let out = w.ok(&["loose", "stop", &key, "--yes"]);
    assert!(out.contains("SIGTERM"), "{out}");
    let status = child.wait().unwrap();
    assert!(!status.success());
    // the item is gone, and a second stop says so instead of killing a stranger
    let again = w.err(&["loose", "stop", &key, "--yes"]);
    assert!(
        again.contains("no such leftover") || again.contains("not running"),
        "{again}"
    );
}

#[test]
fn loose_stop_never_touches_a_pid_that_now_belongs_to_another_process() {
    if !have("sleep") {
        return;
    }
    let w = World::new();
    let id = w.session(1, "Run a server", &w.dir("srv"), None, 5);
    let mut child = Command::new("sleep").arg("600").spawn().unwrap();
    let info = System::new().proc_info(child.id()).unwrap();
    // the start time in the key is not the process's: it is a reused pid
    let key = format!("proc:{}:{}", child.id(), info.start - 1000);
    w.loose_row(&id, &key, "process", "sleep is still running", "sleep");
    let said = w.err(&["loose", "stop", &key, "--yes"]);
    assert!(said.contains("another process"), "{said}");
    assert!(
        child.try_wait().unwrap().is_none(),
        "a stranger's process was stopped"
    );
    child.kill().unwrap();
    child.wait().unwrap();
}

/// A repo with a worktree `wt` on branch `side`; returns (repo, worktree).
fn repo_with_worktree(w: &World) -> (PathBuf, PathBuf) {
    let repo = w.dir("repo");
    git(&repo, &["init", "-q", "-b", "main"]);
    std::fs::write(repo.join("a.txt"), "one").unwrap();
    git(&repo, &["add", "a.txt"]);
    git(&repo, &["commit", "-q", "-m", "first"]);
    let wt = w.root.join("work/wt");
    git(
        &repo,
        &["worktree", "add", "-q", "-b", "side", wt.to_str().unwrap()],
    );
    (repo, wt)
}

#[test]
fn loose_remove_takes_a_clean_worktree_away_after_a_yes_and_refuses_a_dirty_one() {
    if !have("git") {
        return;
    }
    let w = World::new();
    let (repo, wt) = repo_with_worktree(&w);
    let id = w.session(1, "Try a side branch", &repo, None, 5);
    let key = format!("worktree:{}", wt.display());
    w.loose_row(
        &id,
        &key,
        "worktree",
        "worktree wt is not in a folder you work in",
        &format!("wt (side)\nrepo {}", repo.display()),
    );

    let said = w.err(&["loose", "remove", &key]);
    assert!(said.contains("not a terminal"), "{said}");
    assert!(wt.exists());

    // an untracked file makes git refuse; eye passes its words on and removes nothing
    std::fs::write(wt.join("scratch.txt"), "x").unwrap();
    let refused = w.err(&["loose", "remove", &key, "--yes"]);
    assert!(
        refused.to_lowercase().contains("untracked") || refused.contains("scratch"),
        "{refused}"
    );
    assert!(wt.exists());

    std::fs::remove_file(wt.join("scratch.txt")).unwrap();
    let out = w.ok(&["loose", "remove", &key, "--yes"]);
    assert!(out.to_lowercase().contains("remov"), "{out}");
    assert!(!wt.exists());
    assert_eq!(git(&repo, &["worktree", "list"]).lines().count(), 1);
}

#[test]
fn loose_remove_and_stop_refuse_the_wrong_kind_and_an_unknown_key() {
    let w = World::new();
    let id = w.session(1, "Work", &w.dir("repo"), None, 5);
    w.loose_row(
        &id,
        "uncommitted:/x",
        "uncommitted",
        "3 files not committed",
        "3 files\nrepo /x",
    );
    assert!(w
        .err(&["loose", "stop", "uncommitted:/x", "--yes"])
        .contains("does not act on"));
    assert!(w
        .err(&["loose", "remove", "worktree:/nowhere", "--yes"])
        .contains("no such leftover"));
}

#[test]
fn loose_ignore_by_key_and_send_dry_run_name_the_session() {
    let w = World::new();
    let cwd = w.dir("repo");
    let id = w.session(1, "Work", &cwd, None, 5);
    w.loose_row(
        &id,
        "uncommitted:/x",
        "uncommitted",
        "3 files not committed",
        "3 files\nrepo /x",
    );
    assert!(w
        .ok(&["loose", "ignore", "uncommitted:/x"])
        .contains("ignored"));
    let j = w.json(&["loose", "--json"]);
    assert!(
        j.as_array()
            .unwrap()
            .iter()
            .all(|i| i["key"] != "uncommitted:/x"),
        "{j}"
    );
    // nothing left for the session now
    assert!(w
        .ok(&["loose", "send", &id[..8], "--dry-run"])
        .contains("no leftovers"));
}
