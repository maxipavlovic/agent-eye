use super::*;
use crate::db::Db;
use crate::util::DAY_MS;

const D0: i64 = 20_000 * DAY_MS;

fn names(list: &[&str]) -> Vec<String> {
    list.iter().map(|p| p.to_string()).collect()
}

/// A call whose programs all started a command.
fn call(ts: i64, tool: &str, outcome: ToolOutcome, programs: &[&str]) -> ToolCall {
    ToolCall {
        ts,
        tool: tool.into(),
        outcome,
        programs: names(programs),
        starts: names(programs),
        out_bytes: 10,
        provisional: false,
    }
}

/// A shell call that ran `started` as commands of their own and `piped` only after a pipe.
fn shell(ts: i64, outcome: ToolOutcome, started: &[&str], piped: &[&str]) -> ToolCall {
    let mut c = call(ts, "Bash", outcome, &[started, piped].concat());
    c.starts = names(started);
    c
}

/// `(tool, sub, calls, errors, blocked, declined, interrupted, unknown, out_bytes)` of a session.
type Row = (String, i64, i64, i64, i64, i64, i64, i64, i64);

fn rows(db: &Db, sid: &str) -> Vec<Row> {
    db.conn
        .prepare(
            "SELECT tool, sub, calls, errors, blocked, declined, interrupted, unknown, out_bytes
             FROM tool_day WHERE session_id=?1 ORDER BY tool, sub",
        )
        .unwrap()
        .query_map([sid], |r| {
            Ok((
                r.get(0)?,
                r.get(1)?,
                r.get(2)?,
                r.get(3)?,
                r.get(4)?,
                r.get(5)?,
                r.get(6)?,
                r.get(7)?,
                r.get(8)?,
            ))
        })
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap()
}

/// `(program, lines, starts)` of a session.
fn programs(db: &Db, sid: &str) -> Vec<(String, i64, i64)> {
    db.conn
        .prepare(
            "SELECT program, lines, starts FROM program_day WHERE session_id=?1 ORDER BY program",
        )
        .unwrap()
        .query_map([sid], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap()
}

#[test]
fn a_session_that_was_not_counted_ignores_an_incremental_read() {
    let db = Db::open_memory().unwrap();
    add(
        &db.conn,
        "claude",
        "s",
        &[call(D0, "Bash", ToolOutcome::Ok, &["git"])],
        false,
    )
    .unwrap();
    assert!(!is_counted(&db.conn, "s").unwrap());
    assert!(rows(&db, "s").is_empty() && programs(&db, "s").is_empty());
}

#[test]
fn every_outcome_lands_in_its_own_column_and_every_call_in_calls() {
    let db = Db::open_memory().unwrap();
    let calls: Vec<ToolCall> = ToolOutcome::ALL
        .iter()
        .map(|o| call(D0 + 1, "Bash", *o, &[]))
        .collect();
    replace(&db.conn, "claude", "s", &calls, &[]).unwrap();
    assert_eq!(
        rows(&db, "s"),
        vec![("Bash".to_string(), 0, 6, 1, 1, 1, 1, 1, 60)]
    );
}

#[test]
fn a_replacing_store_counts_the_session_and_a_later_read_adds_to_it() {
    let db = Db::open_memory().unwrap();
    let a = shell(D0, ToolOutcome::Ok, &["git"], &["head"]);
    replace(&db.conn, "claude", "s", std::slice::from_ref(&a), &[]).unwrap();
    add(&db.conn, "claude", "s", std::slice::from_ref(&a), false).unwrap();
    add(
        &db.conn,
        "claude",
        "s",
        &[call(D0, "Bash", ToolOutcome::Error, &["git"])],
        true,
    )
    .unwrap();
    assert_eq!(
        rows(&db, "s"),
        vec![
            ("Bash".to_string(), 0, 2, 0, 0, 0, 0, 0, 20),
            ("Bash".to_string(), 1, 1, 1, 0, 0, 0, 0, 10),
        ]
    );
    // each program once per line that ran it, and once more in `starts` when it began a command
    assert_eq!(
        programs(&db, "s"),
        vec![("git".to_string(), 3, 3), ("head".to_string(), 2, 0)]
    );
    replace(&db.conn, "claude", "s", &[a], &[]).unwrap();
    assert_eq!(rows(&db, "s").len(), 1);
}

#[test]
fn a_program_that_starts_one_command_and_filters_another_in_a_line_starts_once() {
    let db = Db::open_memory().unwrap();
    let calls = [
        // `git log | head && head -3 x`
        shell(D0, ToolOutcome::Ok, &["git", "head"], &[]),
        // `git log | head`
        shell(D0, ToolOutcome::Ok, &["git"], &["head"]),
        // `git log | head | head`
        shell(D0, ToolOutcome::Ok, &["git"], &["head"]),
    ];
    replace(&db.conn, "claude", "s", &calls, &[]).unwrap();
    assert_eq!(
        programs(&db, "s"),
        vec![("git".to_string(), 3, 3), ("head".to_string(), 3, 1)]
    );
}

#[test]
fn storing_the_same_whole_session_twice_adds_nothing() {
    let db = Db::open_memory().unwrap();
    let calls = [
        call(D0, "Bash", ToolOutcome::Ok, &["ls"]),
        call(D0 + DAY_MS, "Read", ToolOutcome::Ok, &[]),
    ];
    replace(&db.conn, "claude", "s", &calls, &calls[..1]).unwrap();
    let once = (rows(&db, "s"), programs(&db, "s"));
    replace(&db.conn, "claude", "s", &calls, &calls[..1]).unwrap();
    assert_eq!((rows(&db, "s"), programs(&db, "s")), once);
}

#[test]
fn calls_are_split_by_local_day_and_the_offset_moves_a_late_call() {
    let mut d = Daily::default();
    let late = D0 + 23 * 3_600_000;
    let calls = [call(late, "Bash", ToolOutcome::Ok, &[])];
    d.add(&calls, false, &|_| 0);
    d.add(&calls, false, &|_| 2 * 3_600_000);
    let days: Vec<&String> = d.tools.keys().map(|k| &k.0).collect();
    assert_eq!(days.len(), 2);
    assert_ne!(days[0], days[1]);
}

#[test]
fn an_unreadable_session_ignores_incremental_reads_until_invalidated() {
    let db = Db::open_memory().unwrap();
    mark_unreadable(&db.conn, "s").unwrap();
    assert!(is_counted(&db.conn, "s").unwrap());
    let c = [call(D0, "Bash", ToolOutcome::Ok, &["ls"])];
    add(&db.conn, "claude", "s", &c, false).unwrap();
    assert!(rows(&db, "s").is_empty());
    invalidate(&db.conn, "s").unwrap();
    assert!(!is_counted(&db.conn, "s").unwrap());
}

#[test]
fn invalidating_drops_the_rows_the_programs_and_the_state() {
    let db = Db::open_memory().unwrap();
    replace(
        &db.conn,
        "claude",
        "s",
        &[call(D0, "Bash", ToolOutcome::Ok, &["ls"])],
        &[],
    )
    .unwrap();
    invalidate(&db.conn, "s").unwrap();
    assert!(rows(&db, "s").is_empty() && programs(&db, "s").is_empty());
    assert!(!is_counted(&db.conn, "s").unwrap());
}

#[test]
fn a_tool_name_that_is_too_long_is_cut() {
    let db = Db::open_memory().unwrap();
    let long = "x".repeat(500);
    replace(
        &db.conn,
        "claude",
        "s",
        &[call(D0, &long, ToolOutcome::Unknown, &[])],
        &[],
    )
    .unwrap();
    assert_eq!(rows(&db, "s")[0].0.chars().count(), MAX_TOOL_NAME);
}

#[test]
fn a_tool_name_that_reads_as_a_path_or_holds_a_line_break_is_one_row_named_unknown() {
    // `src/tools/store.rs` of the v0.6 review: names only, by construction
    let db = Db::open_memory().unwrap();
    let calls: Vec<ToolCall> = [
        "./scripts/deploy.sh",
        "C:\\tools\\x.exe",
        "two\nlines",
        "bash",
        "mcp__claude_ai_Gmail-get_thread",
    ]
    .iter()
    .map(|t| call(D0, t, ToolOutcome::Unknown, &[]))
    .collect();
    replace(&db.conn, "claude", "s", &calls, &[]).unwrap();
    let got: Vec<(String, i64)> = rows(&db, "s").into_iter().map(|r| (r.0, r.2)).collect();
    assert_eq!(
        got,
        vec![
            ("(unknown)".to_string(), 3),
            ("bash".to_string(), 1),
            ("mcp__claude_ai_Gmail-get_thread".to_string(), 1),
        ]
    );
}

/// The refusal a session ended on, as a whole read gives it, and as the read that goes on does.
fn ended_on(ts: i64, tool: &str, programs: &[&str]) -> ToolCall {
    let mut c = call(ts, tool, ToolOutcome::Declined, programs);
    c.provisional = true;
    c
}

fn settled(c: &ToolCall, outcome: ToolOutcome) -> ToolCall {
    ToolCall {
        outcome,
        provisional: false,
        ..c.clone()
    }
}

/// `(declined, interrupted)` of the session's rows, and what is kept as waiting.
fn refusals(db: &Db, sid: &str) -> ((i64, i64), bool) {
    let n = rows(db, sid)
        .iter()
        .fold((0, 0), |a, r| (a.0 + r.5, a.1 + r.6));
    let kept: i64 = db
        .conn
        .query_row(
            "SELECT count(*) FROM meta WHERE key=?1",
            [waiting_key(sid)],
            |r| r.get(0),
        )
        .unwrap();
    (n, kept == 1)
}

#[test]
fn a_refusal_a_whole_read_counted_ahead_is_not_counted_again_when_the_read_that_goes_on_reports_it()
{
    // the back-fill read a file that ends on a refusal, then the scan found the message after it
    let db = Db::open_memory().unwrap();
    let ahead = ended_on(D0, "Bash", &["rm"]);
    replace(&db.conn, "claude", "s", std::slice::from_ref(&ahead), &[]).unwrap();
    assert_eq!(refusals(&db, "s"), ((1, 0), true));
    add(
        &db.conn,
        "claude",
        "s",
        &[settled(&ahead, ToolOutcome::Declined)],
        false,
    )
    .unwrap();
    assert_eq!(refusals(&db, "s"), ((1, 0), false), "the same call, once");
    assert_eq!(rows(&db, "s")[0].2, 1);
    assert_eq!(programs(&db, "s"), vec![("rm".to_string(), 1, 1)]);
    // and the same message again is a call of its own
    add(
        &db.conn,
        "claude",
        "s",
        &[settled(&ahead, ToolOutcome::Declined)],
        false,
    )
    .unwrap();
    assert_eq!(rows(&db, "s")[0].2, 2);
}

#[test]
fn a_refusal_counted_ahead_moves_to_interrupted_when_the_notice_followed() {
    let db = Db::open_memory().unwrap();
    let ahead = ended_on(D0, "Bash", &[]);
    replace(&db.conn, "claude", "s", std::slice::from_ref(&ahead), &[]).unwrap();
    add(
        &db.conn,
        "claude",
        "s",
        &[
            call(D0 + 5, "Read", ToolOutcome::Ok, &[]),
            settled(&ahead, ToolOutcome::Interrupted),
        ],
        false,
    )
    .unwrap();
    assert_eq!(refusals(&db, "s"), ((0, 1), false));
    let calls: Vec<i64> = rows(&db, "s").iter().map(|r| r.2).collect();
    assert_eq!(
        calls,
        vec![1, 1],
        "Bash once, Read once: nothing counted twice"
    );
}

#[test]
fn a_refusal_nobody_counted_ahead_is_added_as_it_comes_and_two_alike_are_told_one_by_one() {
    let db = Db::open_memory().unwrap();
    replace(&db.conn, "claude", "s", &[], &[]).unwrap();
    // a call that was never counted ahead
    let plain = call(D0, "Bash", ToolOutcome::Declined, &[]);
    add(&db.conn, "claude", "s", std::slice::from_ref(&plain), false).unwrap();
    assert_eq!(refusals(&db, "s"), ((1, 0), false));
    // two calls of one message, the same tool at the same time, one counted ahead
    let ahead = ended_on(D0 + 9, "Bash", &["make"]);
    replace(&db.conn, "claude", "t", std::slice::from_ref(&ahead), &[]).unwrap();
    let both = [
        settled(&ahead, ToolOutcome::Declined),
        settled(&ahead, ToolOutcome::Declined),
    ];
    add(&db.conn, "claude", "t", &both, false).unwrap();
    assert_eq!(
        refusals(&db, "t"),
        ((2, 0), false),
        "one was counted, one is new"
    );
}

#[test]
fn a_sub_agents_refusal_and_the_sessions_own_are_not_taken_for_each_other() {
    let db = Db::open_memory().unwrap();
    let ahead = ended_on(D0, "Bash", &[]);
    replace(&db.conn, "claude", "s", &[], std::slice::from_ref(&ahead)).unwrap();
    // the session's own call alike is not the sub-agent's
    add(
        &db.conn,
        "claude",
        "s",
        &[settled(&ahead, ToolOutcome::Declined)],
        false,
    )
    .unwrap();
    assert_eq!(refusals(&db, "s"), ((2, 0), true));
    add(
        &db.conn,
        "claude",
        "s",
        &[settled(&ahead, ToolOutcome::Declined)],
        true,
    )
    .unwrap();
    assert_eq!(refusals(&db, "s"), ((2, 0), false));
}

#[test]
fn what_waits_goes_with_the_rows_it_was_counted_in() {
    let db = Db::open_memory().unwrap();
    let ahead = ended_on(D0, "Bash", &[]);
    replace(&db.conn, "claude", "s", std::slice::from_ref(&ahead), &[]).unwrap();
    assert!(refusals(&db, "s").1);
    // counted again from the files: the list is made again, with what the whole read ended on
    replace(&db.conn, "claude", "s", &[], &[]).unwrap();
    assert!(!refusals(&db, "s").1);
    replace(&db.conn, "claude", "s", std::slice::from_ref(&ahead), &[]).unwrap();
    invalidate(&db.conn, "s").unwrap();
    assert!(!refusals(&db, "s").1);
    replace(&db.conn, "claude", "s", std::slice::from_ref(&ahead), &[]).unwrap();
    mark_unreadable(&db.conn, "s").unwrap();
    assert!(!refusals(&db, "s").1);
}

#[test]
fn a_session_cannot_make_the_list_of_what_waits_grow_without_end() {
    let db = Db::open_memory().unwrap();
    let calls: Vec<ToolCall> = (0..100).map(|i| ended_on(D0 + i, "Bash", &[])).collect();
    replace(&db.conn, "claude", "s", &calls, &[]).unwrap();
    let kept: String = db
        .conn
        .query_row(
            "SELECT value FROM meta WHERE key=?1",
            [waiting_key("s")],
            |r| r.get(0),
        )
        .unwrap();
    let list: Vec<serde_json::Value> = serde_json::from_str(&kept).unwrap();
    assert_eq!(list.len(), 64);
    // the newest are kept
    assert_eq!(list[63]["ts"], D0 + 99);
}
