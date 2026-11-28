use super::*;

#[test]
fn a_session_is_open_while_codex_holds_its_writer_lock() {
    let mut w = world();
    let locks = w.dir.join("thread-writer-locks");
    std::fs::create_dir_all(&locks).unwrap();
    let hold = |id: &str| {
        let f = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(locks.join(format!("{id}.lock")))
            .unwrap();
        f.try_lock().unwrap();
        f
    };
    w.scan();
    assert_eq!(
        w.session(E).live_status,
        None,
        "no lock held, no live session"
    );
    // E has a turn open (task_started, nothing after it), A's last turn is complete, B is not open
    let (_e, _a) = (hold(E), hold(A));
    w.scan();
    assert_eq!(w.session(E).live_status.as_deref(), Some("busy"));
    assert_eq!(w.session(A).live_status.as_deref(), Some("idle"));
    assert_eq!(w.session(B).live_status, None);
    // the board puts the working one in Running
    let rt = tokio::runtime::Runtime::new().unwrap();
    let board = rt.block_on(call(&w.app(), "GET", "/api/board", None));
    let running: Vec<&str> = board["columns"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["id"] == "running")
        .unwrap()["cards"]
        .as_array()
        .unwrap()
        .iter()
        .map(|c| c["id"].as_str().unwrap())
        .collect();
    assert_eq!(running, [E]);
    // a caller that never scanned (`eye mark --current`) sees the open sessions too
    let fresh = w.agents();
    let live = fresh[0].live_sessions();
    let got: Vec<(&str, Option<&str>)> = live
        .iter()
        .map(|l| (l.session_id.as_str(), l.status.as_deref()))
        .collect();
    assert_eq!(got, [(A, Some("idle")), (E, Some("busy"))]);
    // Codex closes them. A test that starts a program at this moment lends it our descriptors until
    // it runs, and a lock lives as long as one of them does, so give it a moment.
    drop((_e, _a));
    for _ in 0..100 {
        w.scan();
        if w.session(E).live_status.is_none() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    assert_eq!(w.session(E).live_status, None);
}

/// The board's card of a session: its column, whether a prompt blocks it, and the next step.
pub(super) fn card_of(w: &World, id: &str) -> (String, bool, Option<String>) {
    let rt = tokio::runtime::Runtime::new().unwrap();
    let c = rt.block_on(call(&w.app(), "GET", &format!("/api/cards/{id}"), None));
    (
        c["column"].as_str().unwrap().to_string(),
        c["blocked"].as_bool().unwrap(),
        c["next"].as_str().map(String::from),
    )
}

/// One prompt and no outputs is archive material once the session is closed; while Codex holds
/// its lock the session is open and somebody's work in progress.
#[test]
fn an_open_session_with_one_prompt_is_paused_not_archived() {
    let mut w = empty();
    let id = "019a7000-0000-7000-8000-0000000000aa";
    let dir = w.dir.join("sessions/2026/11/09");
    std::fs::create_dir_all(&dir).unwrap();
    let line = |t: &str, p: Value| {
        json!({"timestamp": "2026-11-09T10:00:00.000Z", "type": t, "payload": p}).to_string()
    };
    std::fs::write(
        dir.join(format!("rollout-2026-11-09T11-00-00-{id}.jsonl")),
        [
            line(
                "session_meta",
                json!({"id": id, "cwd": "/w/x", "source": "cli"}),
            ),
            line(
                "event_msg",
                json!({"type": "user_message", "message": "Look at the logs"}),
            ),
            line(
                "event_msg",
                json!({"type": "agent_message", "message": "Nothing odd in them."}),
            ),
            line(
                "event_msg",
                json!({"type": "task_complete", "turn_id": "t1"}),
            ),
        ]
        .join("\n")
            + "\n",
    )
    .unwrap();
    w.scan();
    assert_eq!(card_of(&w, id).0, "archive", "closed and trivial");

    let locks = w.dir.join("thread-writer-locks");
    std::fs::create_dir_all(&locks).unwrap();
    let held = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(locks.join(format!("{id}.lock")))
        .unwrap();
    held.try_lock().unwrap();
    w.scan();
    assert_eq!(w.session(id).live_status.as_deref(), Some("idle"));
    assert_eq!(card_of(&w, id).0, "paused", "open now");
    drop(held);
}

#[test]
fn a_session_stopped_on_a_permission_prompt_needs_you_until_a_tool_runs() {
    let mut w = world();
    let locks = w.dir.join("thread-writer-locks");
    std::fs::create_dir_all(&locks).unwrap();
    let held = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(locks.join(format!("{E}.lock")))
        .unwrap();
    held.try_lock().unwrap();
    // what the daemon does on a tick: drain the hook lines, then scan
    let tick = |w: &mut World, event: &str, payload: Value| {
        let agents = w.agents();
        agent_eye::hook::run(
            &w.paths,
            agents[0].as_ref(),
            event,
            payload.to_string().as_bytes(),
        );
        agent_eye::daemon::drain_queue(&w.db, &w.paths, &agents).unwrap();
        w.scan();
    };
    w.scan();
    // the rollout says a turn is open: working
    assert_eq!(w.session(E).live_status.as_deref(), Some("busy"));
    assert_eq!(card_of(&w, E), ("running".into(), false, None));

    // Codex stops on an approval prompt and writes nothing to the rollout: the hook is all there is
    tick(
        &mut w,
        "PermissionRequest",
        json!({"session_id": E, "turn_id": "t4", "tool_name": "Bash",
               "tool_input": {"command": "cargo test --all"}}),
    );
    assert_eq!(w.session(E).live_status.as_deref(), Some("waiting"));
    assert_eq!(
        card_of(&w, E),
        (
            "needs_you".into(),
            true,
            Some("You: allow Bash: cargo test --all".into())
        )
    );
    // another scan with nothing new keeps it so
    w.scan();
    assert_eq!(card_of(&w, E).0, "needs_you");

    // the tool ran, so the prompt was answered: working again
    tick(
        &mut w,
        "PostToolUse",
        json!({"session_id": E, "tool_name": "Bash", "tool_input": {"command": "cargo test --all"},
               "tool_response": {"output": "test result: ok"}}),
    );
    assert_eq!(w.session(E).live_status.as_deref(), Some("busy"));
    assert_eq!(card_of(&w, E), ("running".into(), false, None));
    let s = w.session(E);
    assert!(s.waiting_since.is_none() && !s.waiting_prompt);
    let queued = std::fs::read_to_string(agent_eye::hook::queue_path(&w.paths)).unwrap();
    assert!(
        !queued.contains("test result"),
        "tool output is not stored: {queued}"
    );

    // a second prompt blocks again, and the turn ending clears it
    tick(
        &mut w,
        "PermissionRequest",
        json!({"session_id": E, "tool_name": "apply_patch",
               "tool_input": {"command": "*** Begin Patch\n*** Update File: a.py\n*** End Patch"}}),
    );
    assert_eq!(card_of(&w, E).0, "needs_you");
    tick(
        &mut w,
        "Stop",
        json!({"session_id": E, "last_assistant_message": "Done."}),
    );
    assert_eq!(card_of(&w, E), ("running".into(), false, None));
    drop(held);
}

#[test]
fn an_idea_started_in_codex_is_linked_to_the_session_that_begins_in_its_folder() {
    let mut w = world();
    w.scan();
    let rt = tokio::runtime::Runtime::new().unwrap();
    let app = w.app();
    let idea = rt.block_on(call(
        &app,
        "POST",
        "/api/ideas",
        Some(json!({"title": "Jitter", "folder": "/Users/you/code/app", "prompt": "Try a jittered backoff instead"})),
    ));
    assert_eq!(
        (idea["agent"].clone(), idea["agent_name"].clone()),
        (Value::Null, json!("Codex"))
    );
    let id = idea["idea_id"].as_i64().unwrap();
    let start = |body: Value| {
        rt.block_on(call(
            &app,
            "POST",
            &format!("/api/ideas/{id}/start"),
            Some(body),
        ))
    };
    // the folder is not there on this machine: a start says so instead of opening a broken terminal
    let refused = start(json!({"dry_run": true}));
    assert!(
        refused["error"]
            .as_str()
            .unwrap()
            .contains("does not exist"),
        "{refused}"
    );
    // in a folder that exists, the same idea plans its command
    let here = w.tmp.path().to_string_lossy().into_owned();
    rt.block_on(call(
        &app,
        "POST",
        &format!("/api/ideas/{id}"),
        Some(json!({"folder": here})),
    ));
    let plan = start(json!({"dry_run": true}));
    assert_eq!(
        plan["command"],
        format!("cd '{here}' && codex 'Try a jittered backoff instead'")
    );
    assert!(plan["session_id"].is_null(), "Codex picks the id itself");
    let bg = start(json!({"dry_run": true, "background": true}));
    assert!(bg["error"].as_str().unwrap().contains("no --bg"), "{bg}");
    rt.block_on(call(
        &app,
        "POST",
        &format!("/api/ideas/{id}"),
        Some(json!({"folder": "/Users/you/code/app"})),
    ));

    // what a start does before the terminal opens, a minute before E began in that folder
    agent_eye::ideas::record_start(&w.db, id, None).unwrap();
    let before_e = agent_eye::util::iso_to_ms("2026-11-09T17:59:00.000Z").unwrap();
    w.db.conn
        .execute(
            "UPDATE meta SET value=?2 WHERE key=?1",
            rusqlite::params![format!("idea_fg:{id}"), before_e.to_string()],
        )
        .unwrap();
    w.scan();
    let linked = agent_eye::ideas::get(&w.db, id).unwrap().unwrap();
    assert_eq!(linked.session_id.as_deref(), Some(E));
    assert_eq!(w.session(E).idea_id, Some(id));
    assert!(agent_eye::ideas::list_open(&w.db).unwrap().is_empty());
}
