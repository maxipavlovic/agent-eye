//! A database 0.6.0-rc.1 counted (schema 19, its parser, no refusal a session ends on) is counted
//! again by the current rules, once, the first time a back-fill runs.

#[allow(dead_code)]
#[path = "support/tools_world.rs"]
mod tools_world;
#[allow(dead_code)]
#[path = "support/world.rs"]
mod world;

use agent_eye::tools::recount;
use tools_world::*;
use world::World;

/// A session that ends on a refusal, counted by the current rules, and the same home as rc.1 left it:
/// a program that is no program, the refusal not counted, no list of what was counted ahead, and no
/// version of the rules.
fn rc1_home() -> World {
    let mut e = env(&head(MAIN, ENDS_ON_A_REFUSAL), SUB);
    e.scan();
    e.backfill();
    let c = &e.db.conn;
    // a `case` arm read as a filter (`NONE)` after a pipe)
    c.execute(
        "INSERT INTO program_day(session_id, day, program, lines, starts) SELECT session_id, day, 'NONE', 1, 0 FROM program_day LIMIT 1",
        [],
    )
    .unwrap();
    c.execute(
        "UPDATE tool_day SET calls=calls-1, declined=declined-1 WHERE tool='Bash' AND sub=0",
        [],
    )
    .unwrap();
    c.execute(
        "DELETE FROM meta WHERE key LIKE 'tools_waiting:%' OR key=?1",
        [recount::KEY],
    )
    .unwrap();
    e
}

fn version(e: &World) -> Option<String> {
    e.db.meta_get(recount::KEY).unwrap()
}

#[test]
fn a_home_counted_by_rc1_is_counted_by_the_current_rules_after_one_round_and_the_next_changes_nothing(
) {
    let mut want = env(&head(MAIN, ENDS_ON_A_REFUSAL), SUB);
    want.scan();
    want.backfill();
    let mut e = rc1_home();
    assert!(e.programs().iter().any(|p| p.0 == "NONE"));
    assert_eq!(
        refusals(&e),
        (1, 0),
        "the refusal the file ends on is missing"
    );
    assert_ne!(e.counted(), want.counted());
    // one round: the scan, and the back-fill the daemon and `eye usage` run
    e.scan();
    let pass = e.backfill();
    assert_eq!((pass.counted, pass.left), (1, 0));
    assert_eq!(e.counted(), want.counted());
    assert!(e.programs().iter().all(|p| p.0 != "NONE"));
    assert_eq!(refusals(&e), (2, 0));
    assert_eq!(version(&e), Some(recount::VERSION.to_string()));
    // the next round finds nothing to do and changes nothing
    let (counted, rows) = (e.counted(), e.all_rows());
    e.scan();
    assert_eq!(e.backfill().counted, 0);
    assert_eq!((e.counted(), e.all_rows()), (counted, rows));
    assert_eq!(version(&e), Some(recount::VERSION.to_string()));
}

#[test]
fn what_is_counted_by_the_rules_of_now_is_not_forgotten_by_the_next_start() {
    let mut e = env(MAIN, SUB);
    e.scan();
    e.backfill();
    assert_eq!(version(&e), Some(recount::VERSION.to_string()));
    let before = (e.counted(), e.all_rows());
    // a daemon and a command that start again run the back-fill at once
    for _ in 0..3 {
        assert!(!recount::once(&mut e.db).unwrap());
        e.backfill();
    }
    assert_eq!((e.counted(), e.all_rows()), before);
}

#[test]
fn the_back_fill_of_an_old_home_clears_it_before_it_counts_whatever_the_limit_of_the_pass() {
    // the daemon counts a few sessions a tick: the forgetting is done once, in the first tick
    let mut e = rc1_home();
    let pass = agent_eye::tools::backfill::run_batch(&mut e.db, &e.paths, &e.cfg, 0).unwrap();
    assert_eq!((pass.counted, pass.left), (0, 1));
    assert_eq!(e.all_rows(), 0, "forgotten, and waiting for the pass");
    assert_eq!(version(&e), Some(recount::VERSION.to_string()));
}
