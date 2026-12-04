//! The sessions a pass leaves out, and the one that tidied memory.

use super::*;
use crate::util::DAY_MS;

#[test]
fn the_sessions_a_pass_leaves_out() {
    let mut e = Env::new();
    for (i, cwd) in [
        "/work/demo",
        "/work/secret",
        "/tmp/scratch-x",
        "/work/hidden",
        "/work/app",
        "/work/own",
    ]
    .iter()
    .enumerate()
    {
        let sid = format!("dddddddd-0000-4000-8000-{i:012}");
        e.write(&sid, cwd, &TALK[..2]);
    }
    let id = |i: usize| format!("dddddddd-0000-4000-8000-{i:012}");
    e.cfg.exclude.paths = vec!["/work/secret".into()];
    e.cfg.exclude.temp = true;
    e.cfg.board.quiet = vec!["app".into()];
    let set = |sql: &str, i: usize| e.db.conn.execute(sql, [id(i)]).unwrap();
    set("UPDATE session SET hidden=1 WHERE id=?1", 3);
    set("UPDATE session SET origin='app' WHERE id=?1", 4);
    set("UPDATE session SET origin='headless' WHERE id=?1", 5);
    let due = |e: &Env| -> Vec<String> {
        candidates(&e.db, &e.cfg, &e.agents(), NOW)
            .unwrap()
            .into_iter()
            .map(|s| s.id)
            .collect()
    };
    assert_eq!(due(&e), [id(0)]);
    // busy, too recent, history only, an agent that is off, too old, already read
    set("UPDATE session SET live_status='busy' WHERE id=?1", 0);
    assert!(due(&e).is_empty());
    set("UPDATE session SET live_status=NULL WHERE id=?1", 0);
    assert_eq!(
        candidates(&e.db, &e.cfg, &e.agents(), START + 3 * MINUTE)
            .unwrap()
            .len(),
        0,
        "still quiet for ten minutes"
    );
    set("UPDATE session SET kind='history_only' WHERE id=?1", 0);
    assert!(due(&e).is_empty());
    set("UPDATE session SET kind=NULL WHERE id=?1", 0);
    let at = |weeks: i64, days: i64| START + weeks * 7 * DAY_MS + days * DAY_MS;
    let on = |e: &Env, now: i64| candidates(&e.db, &e.cfg, &e.agents(), now).unwrap().len();
    assert_eq!(
        on(&e, at(LOOKBACK_WEEKS, 0)),
        1,
        "the last day of the lookback"
    );
    assert_eq!(on(&e, at(LOOKBACK_WEEKS, 1)), 0, "older than the lookback");
    assert_eq!(LOOKBACK_WEEKS, 12, "docs/decisions.md says twelve weeks");
    assert_eq!(
        NIGHTLY_SESSIONS, 30,
        "docs/decisions.md says thirty sessions"
    );
    set("UPDATE session SET agent='codex' WHERE id=?1", 0);
    assert!(due(&e).is_empty());
    set("UPDATE session SET agent='claude' WHERE id=?1", 0);
    assert_eq!(due(&e), [id(0)]);
    e.run();
    assert!(due(&e).is_empty(), "read, and nothing grew");
    // only the session that was due was asked about
    assert_eq!(e.agent.calls().len(), 1);
}

#[test]
fn a_session_that_tidied_memory_is_never_read_for_decisions() {
    let mut e = Env::new();
    let (own, tidy) = (
        "dddddddd-0000-4000-8000-00000000000a",
        "dddddddd-0000-4000-8000-00000000000b",
    );
    e.write(own, "/work/demo", &TALK[..2]);
    e.write(tidy, "/work/memory", &TALK[..2]);
    let due = |e: &Env| -> Vec<String> {
        candidates(&e.db, &e.cfg, &e.agents(), NOW)
            .unwrap()
            .into_iter()
            .map(|s| s.id)
            .collect()
    };
    assert_eq!(due(&e).len(), 2);
    // a night run of kind memory made the second session: it is left out, the other is not
    e.db.conn
        .execute(
            "INSERT INTO night_run(kind, agent, folder, prompt, night, status, run_session_id, created_at, isolation)
             VALUES('memory','claude','/memory','Tidy memory: x','2026-11-01','done',?1,1,'copy')",
            [tidy],
        )
        .unwrap();
    assert_eq!(due(&e), [own]);
    // a run of another kind does not leave its session out
    e.db.conn
        .execute("UPDATE night_run SET kind='idea'", [])
        .unwrap();
    assert_eq!(due(&e).len(), 2);
    // and the whole pass reads only the one
    e.db.conn
        .execute("UPDATE night_run SET kind='memory'", [])
        .unwrap();
    assert_eq!(e.run().read, 1);
    assert_eq!(e.agent.calls().len(), 1);
}
