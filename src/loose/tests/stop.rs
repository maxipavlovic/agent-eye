//! Stopping a leftover, only when what is there is still what was found.

use super::*;

#[test]
fn stop_acts_only_when_pid_and_start_still_match() {
    let (_t, db) = open_db();
    let me = crate::platform::uid();
    let it = item(
        "proc:500:1000",
        "s1",
        Kind::Process,
        "node (pid 500, port 80)",
    );
    replace(&db, std::slice::from_ref(&it), NOW).unwrap();
    // the pid now belongs to a process that started later
    let mut fake = Fake::default();
    fake.infos.insert(
        500,
        Info {
            uid: me,
            start: 2000,
        },
    );
    let e = stop(&db, &fake, &it.key).unwrap_err().to_string();
    assert!(e.contains("another process"), "{e}");
    assert!(fake.killed.lock().unwrap().is_empty());
    assert!(
        get(&db, &it.key).unwrap().is_none(),
        "a stale item is forgotten"
    );
    // gone
    replace(&db, std::slice::from_ref(&it), NOW).unwrap();
    let e = stop(&db, &Fake::default(), &it.key)
        .unwrap_err()
        .to_string();
    assert!(e.contains("not running any more"));
    // someone else's process
    replace(&db, std::slice::from_ref(&it), NOW).unwrap();
    let mut fake = Fake::default();
    fake.infos.insert(
        500,
        Info {
            uid: me + 1,
            start: 1000,
        },
    );
    assert!(stop(&db, &fake, &it.key)
        .unwrap_err()
        .to_string()
        .contains("not yours"));
    assert!(fake.killed.lock().unwrap().is_empty());
    // a match is stopped, with SIGTERM only
    let mut fake = Fake::default();
    fake.infos.insert(
        500,
        Info {
            uid: me,
            start: 1000,
        },
    );
    let said = stop(&db, &fake, &it.key).unwrap();
    assert!(said.starts_with("sent SIGTERM to node (pid 500"));
    assert_eq!(*fake.killed.lock().unwrap(), vec![500]);
    // a key that no scan stored is refused, and so is the wrong kind
    assert!(stop(&db, &fake, "proc:1:1").is_err());
    let wt = item("worktree:/w", "s1", Kind::Worktree, "/w\nrepo /r");
    replace(&db, std::slice::from_ref(&wt), NOW).unwrap();
    assert!(stop(&db, &fake, &wt.key).is_err());
}

#[test]
fn a_container_is_stopped_only_when_id_and_creation_match() {
    let (_t, db) = open_db();
    let it = item(
        "box:abcdef:77",
        "s1",
        Kind::Container,
        "container web (abcdef)",
    );
    replace(&db, std::slice::from_ref(&it), NOW).unwrap();
    let mut fake = Fake::default();
    fake.boxes.push(Docker {
        id: "abcdef".into(),
        name: "web".into(),
        image: "i".into(),
        created: 78,
        workdir: None,
        mounts: vec![],
    });
    assert!(stop(&db, &fake, &it.key).is_err());
    assert!(fake.acted.lock().unwrap().is_empty());
    replace(&db, std::slice::from_ref(&it), NOW).unwrap();
    fake.boxes[0].created = 77;
    stop(&db, &fake, &it.key).unwrap();
    assert_eq!(
        *fake.acted.lock().unwrap(),
        vec!["docker stop abcdef".to_string()]
    );
}

#[test]
fn a_worktree_is_removed_without_force_and_a_refusal_is_passed_on() {
    let (_t, db) = open_db();
    let tmp = tempfile::tempdir().unwrap();
    let wt_dir = tmp.path().join("wt");
    std::fs::create_dir_all(&wt_dir).unwrap();
    let wt = wt_dir.display().to_string();
    let it = item(
        &format!("worktree:{wt}"),
        "s1",
        Kind::Worktree,
        &format!("{wt}\nrepo /r\nscratchpad"),
    );
    replace(&db, std::slice::from_ref(&it), NOW).unwrap();
    let mut fake = Fake::default();
    fake.git.insert(
        "/r worktree list --porcelain".into(),
        format!("worktree /r\nHEAD a\n\nworktree {wt}\nHEAD b\n"),
    );
    fake.act_fails =
        Some("fatal: contains modified or untracked files, use --force to delete it".into());
    let e = remove(&db, &fake, &it.key).unwrap_err().to_string();
    assert_eq!(
        e,
        "fatal: contains modified or untracked files, use --force to delete it"
    );
    let acted = fake.acted.lock().unwrap().clone();
    assert_eq!(acted, vec![format!("/r git worktree remove -- {wt}")]);
    assert!(!acted[0].contains("--force"));
    assert!(
        get(&db, &it.key).unwrap().is_some(),
        "a refused removal stays listed"
    );
    fake.act_fails = None;
    remove(&db, &fake, &it.key).unwrap();
    assert!(get(&db, &it.key).unwrap().is_none());
    // git does not list it any more: nothing is run
    replace(&db, std::slice::from_ref(&it), NOW).unwrap();
    let mut fake = Fake::default();
    fake.git.insert(
        "/r worktree list --porcelain".into(),
        "worktree /r\nHEAD a\n".into(),
    );
    assert!(remove(&db, &fake, &it.key).is_err());
    assert!(fake.acted.lock().unwrap().is_empty());
}

#[test]
fn a_git_that_does_not_answer_keeps_the_worktree_item_and_says_so() {
    let (_t, db) = open_db();
    let tmp = tempfile::tempdir().unwrap();
    let wt = tmp.path().join("wt").display().to_string();
    let it = item(
        &format!("worktree:{wt}"),
        "s1",
        Kind::Worktree,
        &format!("{wt}\nrepo /r\nscratchpad"),
    );
    replace(&db, std::slice::from_ref(&it), NOW).unwrap();
    // no answer for `worktree list`: the fake's git returns nothing, as a timed-out one does
    let fake = Fake::default();
    let e = remove(&db, &fake, &it.key).unwrap_err().to_string();
    assert!(e.contains("did not answer"), "{e}");
    assert!(!e.contains("no longer lists"), "{e}");
    assert!(get(&db, &it.key).unwrap().is_some(), "the item stays");
    assert!(fake.acted.lock().unwrap().is_empty());
}

#[test]
fn the_message_sent_back_is_one_plain_line() {
    let items = vec![
        item("proc:1:1", "s", Kind::Process, "node (pid 1)"),
        item(
            "uncommitted:/r",
            "s",
            Kind::Uncommitted,
            "2 modified files in r",
        ),
    ];
    let p = send_prompt(&items);
    assert!(!p.contains('\n'));
    assert!(p.contains("node (pid 1) line; 2 modified files in r line"));
    assert!(p.contains("instead of pushing anything"));
}

/// The one test that starts a real process: its own `sleep`, in a folder named like a session
/// scratchpad. It is found, stopped, and a key with another start time is refused.
#[test]
fn a_process_of_our_own_is_found_and_stopped_only_on_a_matching_start() {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().join("claude-501");
    let sid = "11111111-2222-3333-4444-555555555555";
    let dir = root.join("proj").join(sid);
    std::fs::create_dir_all(&dir).unwrap();
    let mut child = std::process::Command::new("sleep")
        .arg("120")
        .current_dir(&dir)
        .spawn()
        .unwrap();
    let pid = child.id();
    let sys = System::with_roots(vec![root]);
    let inp = input(vec![sess(sid, "/Users/zed/code/none", NOW)], &[]);
    // the process table needs a moment to show a new process with its folder
    let mut mine = vec![];
    for _ in 0..40 {
        mine = find(&inp, &sys, crate::util::now_ms())
            .into_iter()
            .filter(|f| f.key.starts_with(&format!("proc:{pid}:")))
            .collect();
        if !mine.is_empty() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    let outcome = std::panic::catch_unwind(|| {
        assert_eq!(mine.len(), 1, "the scan finds the throwaway process");
        assert_eq!(mine[0].session_id, sid);
        let (_t, db) = open_db();
        // a key with the wrong start time is refused and nothing is signalled
        let wrong = format!("proc:{pid}:1");
        let bad = LooseEnd {
            key: wrong.clone(),
            ..mine[0].clone()
        };
        replace(&db, &[bad], NOW).unwrap();
        assert!(stop(&db, &sys, &wrong)
            .unwrap_err()
            .to_string()
            .contains("another process"));
        // the right key stops it
        replace(&db, &mine, NOW).unwrap();
        stop(&db, &sys, &mine[0].key).unwrap();
    });
    match outcome {
        Ok(()) => {
            let st = child.wait().unwrap();
            use std::os::unix::process::ExitStatusExt;
            assert_eq!(st.signal(), Some(libc::SIGTERM));
        }
        Err(panic) => {
            // only our own throwaway child is ever killed here
            let _ = child.kill();
            let _ = child.wait();
            std::panic::resume_unwind(panic);
        }
    }
}

#[test]
fn a_command_that_just_started_and_listens_on_no_port_is_not_a_leftover_yet() {
    let dir = "/Users/zed/code/a";
    let start = NOW / 1000 - 30;
    let hour = worked::hour_of(start * 1000);
    let fake = Fake {
        procs: vec![
            proc(1, start, "ugrep -r thing .", dir, &[]),
            proc(2, start, "node server.js", dir, &[3000]),
            proc(3, NOW / 1000 - 600, "tail -f log", dir, &[]),
        ],
        ..Fake::default()
    };
    let mut inp = input(
        vec![sess("s1", dir, NOW)],
        &[("s1", hour, 3), ("s1", worked::hour_of(NOW - 600_000), 3)],
    );
    inp.quiet_min_age_s = 120;
    let keys: Vec<String> = find(&inp, &fake, NOW).into_iter().map(|f| f.key).collect();
    assert_eq!(keys.len(), 2, "{keys:?}");
    assert!(
        keys.iter().any(|k| k.starts_with("proc:2:"))
            && keys.iter().any(|k| k.starts_with("proc:3:"))
    );
    let line = &find(&inp, &fake, NOW)
        .into_iter()
        .find(|f| f.key.starts_with("proc:2:"))
        .unwrap()
        .line;
    assert!(line.ends_with("started just now"), "{line}");
}
