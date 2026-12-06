//! `eye decisions --read`: how many sessions a pass takes, how many calls run at once, what it
//! stores, how it stops, and that two passes never run together.

use super::budget::{long_lines, long_talk, sessions};
use super::*;

fn sid(i: usize) -> String {
    format!("bbbbbbbb-0000-4000-8000-{i:012}")
}

const SMALL: [(char, &str); 2] = [('u', "pick one"), ('a', "ok")];

/// `n` sessions of every length from two messages up, the newest last.
fn varied(e: &mut Env, n: usize) {
    for i in 0..n {
        e.write(&sid(i), CWD, &TALK[..2 + i % 7]);
        e.db.conn
            .execute(
                "UPDATE session SET last_activity_at=?2 WHERE id=?1",
                rusqlite::params![sid(i), START + i as i64 * 1000],
            )
            .unwrap();
    }
}

fn all_sequentially() -> Plan {
    Plan {
        parallel: 1,
        ..Plan::now(Take::All)
    }
}

#[test]
fn a_night_asks_one_at_a_time_and_read_asks_four() {
    let mut night = Env::new();
    sessions(&mut night, 10, &SMALL);
    night.agent.pace.take_ms.store(20, SeqCst);
    let out = night.run();
    assert_eq!((out.read, night.agent.peak()), (10, 1));

    let mut now = Env::new();
    sessions(&mut now, 10, &SMALL);
    now.agent.pace.take_ms.store(20, SeqCst);
    // the first four calls wait for each other, so four at once is seen, not hoped for
    now.agent.pace.meet.store(READ_PARALLEL, SeqCst);
    let (out, _) = now.run_plan(Plan::now(Take::First(NIGHTLY_SESSIONS)));
    assert_eq!((out.read, now.agent.peak()), (10, 4));
}

#[test]
fn reading_four_at_a_time_stores_what_reading_one_at_a_time_stores() {
    let one = {
        let mut e = Env::new();
        varied(&mut e, 12);
        let (out, _) = e.run_plan(all_sequentially());
        (e, out)
    };
    let four = {
        let mut e = Env::new();
        varied(&mut e, 12);
        e.agent.pace.take_ms.store(10, SeqCst);
        let (out, _) = e.run_plan(Plan::now(Take::All));
        (e, out)
    };
    assert_eq!((one.1.read, one.1.written), (12, four.1.written));
    assert_eq!(four.1, one.1);
    let stored = |e: &Env| {
        let mut rows = items::all(&e.db.conn).unwrap();
        rows.sort_by(|a, b| (&a.0, &a.1.key).cmp(&(&b.0, &b.1.key)));
        rows
    };
    assert!(stored(&one.0).len() > 12);
    assert_eq!(stored(&four.0), stored(&one.0));
    for i in 0..12 {
        assert_eq!(four.0.marker(&sid(i)), one.0.marker(&sid(i)), "session {i}");
    }
}

#[test]
fn all_reads_past_thirty_and_a_number_reads_that_many_newest_first() {
    let mut e = Env::new();
    sessions(&mut e, 35, &SMALL);
    let (out, said) = e.run_plan(Plan::now(Take::First(NIGHTLY_SESSIONS)));
    assert_eq!((out.read, out.waiting), (30, 5));
    assert_eq!(said[0], Said::Start(35, 30, 4));
    let waiting: Vec<usize> = (0..35).filter(|i| e.marker(&sid(*i)).is_none()).collect();
    assert_eq!(waiting, [0, 1, 2, 3, 4], "the five oldest wait");

    let (out, _) = e.run_plan(Plan::now(Take::All));
    assert_eq!((out.read, out.waiting), (5, 0));

    let mut e = Env::new();
    sessions(&mut e, 35, &SMALL);
    let (out, said) = e.run_plan(Plan::now(Take::First(32)));
    assert_eq!((out.read, out.waiting), (32, 3));
    assert_eq!(said[0], Said::Start(35, 32, 4));

    let mut e = Env::new();
    sessions(&mut e, 35, &SMALL);
    let (out, said) = e.run_plan(Plan::now(Take::All));
    assert_eq!((out.read, out.waiting), (35, 0));
    assert_eq!(said[0], Said::Start(35, 35, 4));
    // a night has not changed: thirty
    let mut e = Env::new();
    sessions(&mut e, 35, &SMALL);
    assert_eq!(e.run().read, NIGHTLY_SESSIONS);
}

#[test]
fn the_character_budget_is_the_nights_scaled_to_the_count() {
    let chars = |take| Plan::now(take).chars;
    assert_eq!(chars(Take::First(NIGHTLY_SESSIONS)), Some(NIGHTLY_CHARS));
    assert_eq!(chars(Take::First(1)), Some(100_000));
    assert_eq!(chars(Take::First(15)), Some(NIGHTLY_CHARS / 2));
    assert_eq!(chars(Take::First(60)), Some(2 * NIGHTLY_CHARS));
    assert_eq!(chars(Take::First(200)), Some(20_000_000));
    assert_eq!(chars(Take::All), None);
    // an absurd count is no overflow
    assert_eq!(Plan::now(Take::First(usize::MAX)).sessions, usize::MAX);
    assert_eq!(Plan::NIGHT.chars, Some(NIGHTLY_CHARS));
    assert_eq!(Plan::NIGHT.parallel, 1);
}

#[test]
fn a_bigger_count_fits_more_long_sessions_and_all_has_no_limit() {
    let make = || {
        let mut e = Env::new();
        // 50 messages of 4,000 characters: about 200,000 for each session
        let talk = long_talk(50);
        for i in 0..8 {
            e.write(&sid(i), CWD, &long_lines(&talk));
            e.db.conn
                .execute(
                    "UPDATE session SET last_activity_at=?2 WHERE id=?1",
                    rusqlite::params![sid(i), START + i as i64 * 1000],
                )
                .unwrap();
        }
        e
    };
    // 15 sessions: 1,500,000 characters, which seven of them use up
    let (out, _) = make().run_plan(Plan::now(Take::First(15)));
    assert_eq!((out.read, out.waiting), (7, 1));
    // 17: 1,700,000, which all eight fit in
    let (out, _) = make().run_plan(Plan::now(Take::First(17)));
    assert_eq!((out.read, out.waiting), (8, 0));
    // the first session is read however long it is, and the others wait for the next run
    let (out, _) = make().run_plan(Plan::now(Take::First(1)));
    assert_eq!((out.read, out.waiting), (1, 7));
    let (out, _) = make().run_plan(Plan::now(Take::All));
    assert_eq!((out.read, out.waiting), (8, 0));
}

#[test]
fn a_stop_in_the_middle_lets_the_calls_running_finish_and_starts_no_more() {
    let mut e = Env::new();
    sessions(&mut e, 10, &SMALL);
    let pace = &e.agent.pace;
    pace.meet.store(READ_PARALLEL, SeqCst);
    // the second call fails at once; the other three take a while, so it is seen first
    pace.take_ms.store(300, SeqCst);
    *pace.fail_call.lock().unwrap() = Some(1);
    let (out, said) = e.run_plan(Plan::now(Take::All));
    assert_eq!(
        e.agent.calls().len(),
        4,
        "nothing was started after the stop"
    );
    assert_eq!((out.read, out.failed, out.waiting), (3, 0, 7));
    assert!(out.stopped.as_deref().unwrap().contains("usage limit"));
    // the three that were running were stored, and they are among the four newest
    let read: Vec<usize> = (0..10).filter(|i| e.marker(&sid(*i)).is_some()).collect();
    assert_eq!(read.len(), 3, "{read:?}");
    assert!(read.iter().all(|i| *i >= 6), "{read:?}");
    for i in &read {
        assert_eq!(e.standing(&sid(*i)).0.len(), 1, "session {i}");
    }
    let lines: Vec<usize> = said
        .iter()
        .filter_map(|s| match s {
            Said::Session { n, .. } => Some(*n),
            Said::Start(..) => None,
        })
        .collect();
    assert_eq!(lines, [1, 2, 3]);

    // the next run reads the seven that waited
    *e.agent.pace.fail_call.lock().unwrap() = None;
    let (out, _) = e.run_plan(Plan::now(Take::All));
    assert_eq!((out.read, out.waiting, out.stopped), (7, 0, None));
}

#[test]
fn a_pass_says_what_it_takes_and_each_session_as_it_finishes() {
    let mut e = Env::new();
    for i in 0..3usize {
        let id = format!("{i:08x}-0000-4000-8000-000000000000");
        e.write(&id, CWD, &TALK[..2]);
        e.db.conn
            .execute(
                "UPDATE session SET last_activity_at=?2 WHERE id=?1",
                rusqlite::params![id, START + i as i64 * 1000],
            )
            .unwrap();
    }
    let (out, said) = e.run_plan(Plan::NIGHT);
    assert_eq!((out.read, out.written), (3, 6));
    let done = |n, id: &str| Said::Session {
        n,
        of: 3,
        id: id.into(),
        items: Ok(2),
    };
    // one at a time is newest first
    assert_eq!(
        said,
        [
            Said::Start(3, 3, 1),
            done(1, "00000002"),
            done(2, "00000001"),
            done(3, "00000000"),
        ]
    );

    let mut e = Env::new();
    sessions(&mut e, 5, &SMALL);
    // five at a time are numbered as they finish, and the width is no more than the sessions
    let (_, said) = e.run_plan(Plan::now(Take::All));
    assert_eq!(said[0], Said::Start(5, 5, 4));
    let numbers: Vec<(usize, usize)> = said
        .iter()
        .filter_map(|s| match s {
            Said::Session { n, of, .. } => Some((*n, *of)),
            Said::Start(..) => None,
        })
        .collect();
    assert_eq!(numbers, [(1, 5), (2, 5), (3, 5), (4, 5), (5, 5)]);

    // nothing waits: nothing is said
    let (_, said) = Env::new().run_plan(Plan::now(Take::All));
    assert!(said.is_empty());
}

#[test]
fn a_session_whose_answer_could_not_be_used_is_a_line_and_one_of_the_sessions_a_run_takes() {
    let mut e = Env::new();
    sessions(&mut e, NIGHTLY_SESSIONS + 2, &SMALL);
    e.agent.breaks(Some(Break::Garble));
    let (out, said) = e.run_plan(Plan::NIGHT);
    assert_eq!(
        (out.read, out.failed, out.waiting, out.stopped.clone()),
        (0, NIGHTLY_SESSIONS, 2, None)
    );
    let failed: Vec<&Said> = said
        .iter()
        .filter(|s| matches!(s, Said::Session { items: Err(_), .. }))
        .collect();
    assert_eq!(failed.len(), NIGHTLY_SESSIONS);
    assert!(matches!(
        failed.last(),
        Some(Said::Session { n: 30, of: 30, .. })
    ));
}

#[test]
fn a_second_pass_is_refused_while_one_runs_and_asks_nobody() {
    let mut e = Env::new();
    e.write(SID, CWD, &TALK);
    e.agent.pace.hold.store(true, SeqCst);
    let (paths, cfg, agents) = (&e.paths, &e.cfg, e.agents());
    let first = std::thread::scope(|scope| {
        let first = scope.spawn(|| {
            // a connection of its own: the pass is another process in the field
            let db = Db::open(&paths.db_path()).unwrap();
            run(&db, paths, cfg, &agents, NOW, &mut |_| {}).unwrap()
        });
        let since = Instant::now();
        while e.agent.pace.active.load(SeqCst) == 0 {
            assert!(since.elapsed() < Duration::from_secs(10), "no call started");
            std::thread::sleep(Duration::from_millis(2));
        }
        for plan in [Plan::NIGHT, Plan::now(Take::All)] {
            let refused = run_plan(&e.db, paths, cfg, &agents, NOW, plan, &mut |_| {})
                .expect_err("one pass at a time");
            let said = format!("{refused:#}");
            assert!(said.contains("another read of sessions"), "{said}");
        }
        assert_eq!(e.agent.calls().len(), 1, "the second pass asked nobody");
        e.agent.pace.hold.store(false, SeqCst);
        first.join().unwrap()
    });
    assert_eq!((first.read, first.written), (1, 6));
    // the session was read once, and the lock went with the pass
    assert_eq!(e.agent.calls().len(), 1);
    assert_eq!(e.run().read, 0);
}

#[test]
fn an_agent_that_panics_is_one_that_cannot_be_asked_and_the_pass_does_not_wait_for_it() {
    let mut e = Env::new();
    sessions(&mut e, 3, &SMALL);
    e.agent.breaks(Some(Break::Panic));
    let (out, _) = e.run_plan(Plan::now(Take::All));
    assert_eq!((out.read, out.failed, out.waiting), (0, 0, 3));
    assert!(out.stopped.as_deref().unwrap().contains("panicked"));
    assert!(items::all(&e.db.conn).unwrap().is_empty());
}

#[test]
fn a_session_with_nothing_new_is_counted_has_no_line_and_holds_no_place() {
    let mut e = Env::new();
    let at = |e: &Env, i: usize, ms: i64| {
        e.db.conn
            .execute(
                "UPDATE session SET last_activity_at=?2 WHERE id=?1",
                rusqlite::params![sid(i), START + ms],
            )
            .unwrap();
    };
    sessions(&mut e, 4, &TALK[..2]);
    assert_eq!(e.run_plan(Plan::now(Take::All)).0.read, 4);
    // the two oldest go on talking; the two newest move with no new words
    for i in 0..2 {
        e.write(&sid(i), CWD, &TALK[..4]);
        at(&e, i, 10_000 + i as i64 * 1000);
    }
    for i in 2..4 {
        at(&e, i, 20_000 + i as i64 * 1000);
    }
    let (out, said) = e.run_plan(Plan::now(Take::First(1)));
    assert_eq!(
        (out.read, out.unchanged, out.waiting, out.failed),
        (1, 2, 1, 0),
        "the two with nothing new cost no place: the newest one with words is read, the other waits"
    );
    assert_eq!(e.agent.calls().len(), 5);
    let lines: Vec<usize> = said
        .iter()
        .filter_map(|s| match s {
            Said::Session { n, .. } => Some(*n),
            Said::Start(..) => None,
        })
        .collect();
    assert_eq!(said[0], Said::Start(4, 1, 1));
    assert_eq!(lines, [1], "one line, for the one read");
    // they were marked read to their end, so the next run reads only the one that waits
    let out = e.run_plan(Plan::now(Take::All)).0;
    assert_eq!((out.read, out.unchanged, out.waiting), (1, 0, 0));
}

#[test]
fn a_session_that_fails_before_any_call_is_a_line_and_holds_no_place() {
    let mut e = Env::new();
    sessions(&mut e, NIGHTLY_SESSIONS + 2, &SMALL);
    // the 30 newest lose their transcript after the scan, so they are still candidates and
    // `archive::readable` fails for each before a model is asked
    for i in 2..NIGHTLY_SESSIONS + 2 {
        let path = e
            .tmp
            .path()
            .join(format!("claude/projects/-work-demo/{}.jsonl", sid(i)));
        std::fs::remove_file(path).unwrap();
    }
    let (out, said) = e.run_plan(Plan::NIGHT);
    assert_eq!(
        e.agent.calls().len(),
        2,
        "the two readable sessions were asked about"
    );
    assert_eq!(
        (out.read, out.failed, out.waiting, out.stopped.clone()),
        (2, NIGHTLY_SESSIONS, 0, None),
        "a failure before the call is a line, not one of the 30 the night takes"
    );
    // the failures are lines with no number; the two calls are 1 and 2 of the 30
    let numbers: Vec<(usize, bool)> = said
        .iter()
        .filter_map(|s| match s {
            Said::Session { n, items, .. } => Some((*n, items.is_ok())),
            Said::Start(..) => None,
        })
        .collect();
    assert_eq!(
        numbers.iter().filter(|(n, ok)| *n == 0 && !ok).count(),
        NIGHTLY_SESSIONS
    );
    assert_eq!(
        numbers
            .iter()
            .filter(|(_, ok)| *ok)
            .map(|(n, _)| *n)
            .collect::<Vec<_>>(),
        [1, 2]
    );
    // and the night after reads nothing new: the two are read to their end
    assert_eq!(e.run().read, 0);
}

#[test]
fn an_agent_that_asks_one_question_at_a_time_is_started_one_at_a_time_and_says_so() {
    let mut e = Env::new();
    sessions(&mut e, 6, &SMALL);
    e.agent.at_once.store(1, SeqCst);
    e.agent.pace.take_ms.store(20, SeqCst);
    let (out, said) = e.run_plan(Plan::now(Take::All));
    assert_eq!((out.read, e.agent.peak()), (6, 1));
    assert_eq!(said[0], Said::Start(6, 6, 1));
}
