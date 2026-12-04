use super::*;

#[test]
fn merging_adds_new_sessions_takes_newer_rows_and_adds_only_new_ideas() {
    let t = tempfile::tempdir().unwrap();
    let (a, c) = (Local::new(t.path(), "a"), Local::new(t.path(), "c"));
    // S1 is on both, newer in the pack (A); S2 only in A; S3 only in C; S4 on both, newer in C
    a.session(S1, "alpha newer", 12);
    a.session(S2, "beta only here", 10);
    c.session(S1, "alpha older", 9);
    c.session(S3, "gamma local", 10);
    const S4: &str = "dddddddd-0000-4000-8000-000000000004";
    a.session(S4, "delta in a", 8);
    c.session(S4, "delta in c", 13);
    let da = a.scan();
    let dc = c.scan();
    for (db, title, folder, at) in [
        (&da, "shared idea", "/tmp/demo", 100),
        (&da, "idea only in a", "/tmp/demo", 200),
        (&dc, "shared idea", "/tmp/demo", 100),
    ] {
        db.conn
            .execute(
                "INSERT INTO idea(title, folder, created_at, archived) VALUES(?1,?2,?3,0)",
                rusqlite::params![title, folder, at],
            )
            .unwrap();
    }
    da.conn
        .execute(
            "INSERT INTO correction(session_id, prompt_ts, verdict) VALUES(?1, 1, 'fix')",
            [S2],
        )
        .unwrap();
    // what the session did and carried travels with it, as its turns do
    for (db, id, calls) in [(&da, S2, 7), (&da, S1, 5), (&dc, S1, 1)] {
        for q in [
            "INSERT INTO tool_day(session_id, day, agent, tool, sub, calls) VALUES(?1,'2026-11-01','claude','Bash',0,?2)",
            "INSERT INTO program_day(session_id, day, program, lines, starts) VALUES(?1,'2026-11-01','git',?2,?2)",
            "INSERT INTO context_seen(session_id, kind, name, items, chars) VALUES(?1,'server','Slack',?2,900)",
        ] {
            db.conn.execute(q, rusqlite::params![id, calls]).unwrap();
        }
        db.conn
            .execute("INSERT INTO tool_state(session_id) VALUES(?1)", [id])
            .unwrap();
        db.conn
            .execute(
                "INSERT INTO decision_state(session_id, messages, at) VALUES(?1, ?2, 1)",
                rusqlite::params![id, calls],
            )
            .unwrap();
    }
    // night runs belong to the machine that ran them: here S1 and S2 were continued by runs, and
    // C has a run of its own for S1
    for (db, session, folder) in [
        (&da, S1, "/a/work"),
        (&da, S2, "/a/work"),
        (&dc, S1, "/c/work"),
    ] {
        db.conn
            .execute(
                "INSERT INTO night_run(kind, session_id, agent, folder, prompt, night, status, created_at)
                 VALUES('continue', ?1, 'claude', ?2, 'go on', '2026-11-01', 'done', 1)",
                [session, folder],
            )
            .unwrap();
    }
    agent_eye::archive::archive_all(&da, &a.paths, &agent_eye::agents::enabled(&a.cfg), &a.cfg)
        .unwrap();
    let pack_file = t.path().join("a.eyepack");
    export_to(&a, &da, &pack_file);
    drop((da, dc));

    let plan = import_in(&c, &pack_file);
    assert!(!plan.fresh);
    assert_eq!(plan.new_sessions, vec![S2.to_string()]);
    assert_eq!(plan.updated_sessions, vec![S1.to_string()]);
    assert_eq!(plan.unchanged_sessions, 1);
    assert_eq!(plan.new_ideas, 1);
    assert_eq!(plan.files_copy, 3);
    let done = pack::apply(&opts(&c.paths), &c.cfg, plan).unwrap();
    assert_eq!(done.ideas_added, 1);
    assert_eq!(done.files_copied, 3);
    assert!(done.applied.pre_restore.is_some());

    let db = Db::open(&c.paths.db_path()).unwrap();
    assert_eq!(count(&db, "SELECT COUNT(*) FROM session"), 4);
    assert_eq!(count(&db, "SELECT COUNT(*) FROM idea"), 2);
    let first = |id: &str| db.session_by_id(id).unwrap().unwrap().first_prompt.unwrap();
    assert_eq!(first(S1), "alpha newer", "the pack's row is newer");
    assert_eq!(first(S4), "delta in c", "the local row is newer");
    assert_eq!(first(S2), "beta only here");
    // the text index follows the rows: an imported and an updated session are found
    let found = |word: &str| -> i64 {
        db.conn
            .query_row(
                "SELECT COUNT(*) FROM session s JOIN session_fts f ON f.rowid=s.rowid WHERE session_fts MATCH ?1",
                [word],
                |r| r.get(0),
            )
            .unwrap()
    };
    assert_eq!(found("beta"), 1);
    assert_eq!(found("newer"), 1);
    assert_eq!(found("older"), 0, "the replaced row's text is gone");
    assert_eq!(found("gamma"), 1);
    // the night runs of this machine stay as they were, and the pack's are not brought in
    let runs: Vec<(String, String)> = db
        .conn
        .prepare("SELECT session_id, folder FROM night_run ORDER BY id")
        .unwrap()
        .query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap();
    assert_eq!(runs, [(S1.to_string(), "/c/work".to_string())]);
    // the turns travel with their session: a new session brings them, a newer one replaces them
    let turns = |id: &str| {
        count(
            &db,
            &format!("SELECT COUNT(*) FROM turn WHERE session_id='{id}'"),
        )
    };
    assert_eq!(
        turns(S2),
        1,
        "a prompt; its turn has no end until another prompt follows"
    );
    assert_eq!(turns(S1), 1, "not added to the local turns of the old row");
    assert_eq!(
        count(
            &db,
            &format!("SELECT COUNT(*) FROM correction WHERE session_id='{S2}'")
        ),
        1
    );
    // a new session brings its tool calls and what it carried, a newer one replaces them
    let of = |table: &str, col: &str, id: &str| -> i64 {
        db.conn
            .query_row(
                &format!("SELECT COALESCE(sum({col}),0) FROM {table} WHERE session_id='{id}'"),
                [],
                |r| r.get(0),
            )
            .unwrap()
    };
    assert_eq!(of("tool_day", "calls", S2), 7);
    assert_eq!(of("program_day", "lines", S2), 7);
    assert_eq!(of("program_day", "starts", S2), 7);
    assert_eq!(of("context_seen", "items", S2), 7);
    assert_eq!(
        count(
            &db,
            &format!("SELECT COUNT(*) FROM tool_state WHERE session_id='{S2}'")
        ),
        1
    );
    assert_eq!(of("decision_state", "messages", S2), 7);
    assert_eq!(
        of("tool_day", "calls", S1),
        5,
        "replaced, not added to the local 1"
    );
    assert_eq!(of("decision_state", "messages", S1), 5);
    // a pre-import snapshot was made, and the archive files came across
    assert!(backup::list(&backup::dir(&c.paths))
        .iter()
        .any(|e| e.reason == Reason::PreImport));
    assert!(c
        .paths
        .home
        .join("archive/-tmp-demo")
        .join(format!("{S2}.jsonl.zst"))
        .exists());
    // importing the same pack again changes nothing
    let again = import_in(&c, &pack_file);
    assert!(again.new_sessions.is_empty() && again.updated_sessions.is_empty());
    assert_eq!((again.new_ideas, again.files_copy), (0, 0));
}
