//! Leftovers in git: unpushed work and worktrees, on plain lines and in a real repo.

use super::*;

/// Real temp folders for sessions, and git answers keyed `dir args`.
fn git_world() -> (tempfile::TempDir, Input, Fake) {
    let tmp = tempfile::tempdir().unwrap();
    let repo = tmp.path().join("repo");
    let scratch = tmp.path().join("scratch/proj/s-git/wt");
    std::fs::create_dir_all(&repo).unwrap();
    std::fs::create_dir_all(&scratch).unwrap();
    let r = repo.display().to_string();
    let wl = format!(
        "worktree {r}\nHEAD abc\nbranch refs/heads/main\n\nworktree {}\nHEAD def\nbranch refs/heads/x\n\nworktree /gone/place\nHEAD 111\ndetached\nprunable gitdir file points to non-existent location\n",
        scratch.display()
    );
    let mut git = HashMap::new();
    git.insert(format!("{r} worktree list --porcelain"), wl);
    git.insert(format!("{r} remote"), "origin\n".into());
    git.insert(
        format!("{r} log --branches --not --remotes --format=%h%x09%ct%x09%s"),
        "aaa1111\t1799999000\tnewest\nbbb2222\t1799990000\toldest\n".into(),
    );
    git.insert(
        format!("{r} status --porcelain -uno"),
        " M src/a.rs\nM  src/b.rs\n?? scratch.txt\n".into(),
    );
    let inp = input(
        vec![Sess {
            id: "s-git".into(),
            cwd: Some(r.clone()),
            repo_root: Some(r),
            last: NOW,
            live: false,
        }],
        &[],
    );
    let fake = Fake {
        git,
        roots: vec![tmp.path().join("scratch")],
        ..Fake::default()
    };
    (tmp, inp, fake)
}

#[test]
fn git_leftovers_are_found_with_plain_lines() {
    let (_tmp, inp, fake) = git_world();
    let found = find(&inp, &fake, NOW);
    let kinds: Vec<Kind> = found.iter().map(|f| f.kind).collect();
    assert_eq!(
        kinds,
        vec![
            Kind::Worktree,
            Kind::Worktree,
            Kind::Unpushed,
            Kind::Uncommitted
        ]
    );
    let by = |k: Kind| found.iter().filter(|f| f.kind == k).collect::<Vec<_>>();
    assert!(by(Kind::Unpushed)[0]
        .line
        .starts_with("2 commits in repo are on no remote"));
    assert_eq!(by(Kind::Unpushed)[0].since_ms, 1_799_990_000_000);
    assert!(by(Kind::Unpushed)[0].key.ends_with(":aaa1111"));
    let u = by(Kind::Uncommitted)[0];
    assert!(
        u.line
            .starts_with("2 modified files in repo are not committed"),
        "{}",
        u.line
    );
    assert!(!u.detail.contains("scratch.txt"));
    let w: Vec<&str> = by(Kind::Worktree)
        .iter()
        .map(|f| f.detail.lines().last().unwrap())
        .collect();
    assert!(w.contains(&"scratchpad") && w.contains(&"folder gone"));
    // the copy commands are plain git, never run
    assert!(copy_command(by(Kind::Unpushed)[0])
        .unwrap()
        .ends_with("&& git push --all"));
    assert!(copy_command(u).unwrap().ends_with("&& git commit -a"));
    assert_eq!(copy_command(by(Kind::Worktree)[0]), None);
}

#[test]
fn a_repo_with_no_remote_has_no_unpushed_and_an_open_session_owns_nothing() {
    let (_tmp, inp, mut fake) = git_world();
    let key = fake
        .git
        .keys()
        .find(|k| k.ends_with(" remote"))
        .unwrap()
        .clone();
    fake.git.insert(key, String::new());
    let kinds: Vec<Kind> = find(&inp, &fake, NOW).iter().map(|f| f.kind).collect();
    assert!(!kinds.contains(&Kind::Unpushed));
    let mut live = inp.clone();
    live.sessions[0].live = true;
    assert!(find(&live, &fake, NOW).is_empty());
}

fn real_git(dir: &Path, args: &[&str]) -> bool {
    std::process::Command::new("git")
        .args(["-c", "user.email=t@example.com", "-c", "user.name=t"])
        .args(args)
        .current_dir(dir)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .output()
        .is_ok_and(|o| o.status.success())
}

/// Real git in temp folders: a worktree in a scratchpad is found, git itself refuses to remove it
/// while it has changes, and removes it once it has none. A worktree whose folder was deleted is
/// found as prunable and cleared.
#[test]
fn real_git_finds_and_removes_a_scratch_worktree_and_refuses_one_with_changes() {
    if !real_git(Path::new("/"), &["--version"]) {
        return;
    }
    let tmp = tempfile::tempdir().unwrap();
    let repo = tmp.path().join("work/repo");
    let sid = "99999999-0000-4000-8000-000000000009";
    let wt = tmp.path().join("claude-501/proj").join(sid).join("wt");
    let gone = tmp.path().join("elsewhere/gone");
    std::fs::create_dir_all(&repo).unwrap();
    assert!(real_git(&repo, &["init", "-q", "-b", "main"]));
    std::fs::write(repo.join("a.txt"), "1").unwrap();
    assert!(real_git(&repo, &["add", "a.txt"]));
    assert!(real_git(&repo, &["commit", "-q", "-m", "first"]));
    std::fs::create_dir_all(wt.parent().unwrap()).unwrap();
    assert!(real_git(
        &repo,
        &[
            "worktree",
            "add",
            "-q",
            "-b",
            "scratch",
            &wt.display().to_string()
        ]
    ));
    std::fs::create_dir_all(gone.parent().unwrap()).unwrap();
    assert!(real_git(
        &repo,
        &[
            "worktree",
            "add",
            "-q",
            "-b",
            "other",
            &gone.display().to_string()
        ]
    ));
    std::fs::remove_dir_all(&gone).unwrap();
    std::fs::write(wt.join("a.txt"), "changed").unwrap();

    let sys = System::with_roots(vec![tmp.path().join("claude-501")]);
    let r = repo.display().to_string();
    let inp = input(
        vec![Sess {
            id: sid.into(),
            cwd: Some(r.clone()),
            repo_root: Some(r),
            last: NOW,
            live: false,
        }],
        &[],
    );
    let found: Vec<LooseEnd> = find(&inp, &sys, NOW)
        .into_iter()
        .filter(|f| f.kind == Kind::Worktree)
        .collect();
    assert_eq!(found.len(), 2, "{found:?}");
    let scratch = found
        .iter()
        .find(|f| f.detail.ends_with("scratchpad"))
        .unwrap();
    let missing = found
        .iter()
        .find(|f| f.detail.ends_with("folder gone"))
        .unwrap();
    let (_t, db) = open_db();
    replace(&db, &found, NOW).unwrap();
    // git refuses, and says so; the folder and the item stay
    let e = remove(&db, &sys, &scratch.key).unwrap_err().to_string();
    assert!(e.contains("contains modified or untracked files"), "{e}");
    assert!(wt.exists() && get(&db, &scratch.key).unwrap().is_some());
    // once nothing is modified, it goes (without --force)
    assert!(real_git(&wt, &["checkout", "--", "a.txt"]));
    remove(&db, &sys, &scratch.key).unwrap();
    assert!(!wt.exists() && get(&db, &scratch.key).unwrap().is_none());
    // a folder that is gone: eye drops its item, says what to run, and git's record stays
    let said = remove(&db, &sys, &missing.key).unwrap();
    assert!(
        said.contains("the folder is gone") && said.contains("git worktree prune"),
        "{said}"
    );
    assert!(said.contains(&repo.display().to_string()), "{said}");
    assert!(get(&db, &missing.key).unwrap().is_none());
    let left = System::new()
        .git(&repo, &["worktree", "list", "--porcelain"])
        .unwrap();
    assert_eq!(left.matches("worktree ").count(), 2, "{left}");
}
