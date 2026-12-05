//! A refusal of yours that a session ends on: the call is counted as declined, once, whichever of
//! the scan and the back-fill reads it first, and it moves to stopped if the interrupt notice comes
//! later. In the session's own transcript, in a sub-agent's and in an archive copy.

#[allow(dead_code)]
#[path = "support/tools_world.rs"]
mod tools_world;
#[allow(dead_code)]
#[path = "support/world.rs"]
mod world;

use agent_eye::scan::scan;
use tools_world::*;
use world::World;

/// The calls refused by you in the session, `(declined, interrupted)`, of every tool.
fn refusals(e: &World) -> (i64, i64) {
    e.calls()
        .iter()
        .fold((0, 0), |a, c| (a.0 + c.2[3], a.1 + c.2[4]))
}

/// `MAIN` up to the refusal of its `Bash` call that the interrupt notice follows (line 13), and the
/// notice and the rest after it. Before it, the `Edit` call was declined (line 10, the agent went on).
const ENDS_ON_A_REFUSAL: usize = 13;

#[test]
fn a_session_that_ends_on_a_refusal_counts_it_once_and_the_notice_that_comes_later_moves_it() {
    // `p5_a_decline_at_the_end_of_the_file_is_never_counted` of the v0.6 review
    let mut done = env(MAIN, SUB);
    done.scan();
    done.backfill();
    assert_eq!(
        refusals(&done),
        (1, 1),
        "the whole file: one declined, one interrupted"
    );
    let whole = done.counted();
    let mut e = env(&head(MAIN, ENDS_ON_A_REFUSAL), SUB);
    e.scan();
    e.backfill();
    assert_eq!(
        refusals(&e),
        (2, 0),
        "the Edit the agent went on from, and the refusal the file ends on"
    );
    // the scan that carries the refusal changes nothing until a message comes
    e.scan();
    scan(&mut e.db, &e.cfg, false).unwrap();
    assert_eq!(refusals(&e), (2, 0));
    // the notice comes: the same call, now interrupted, and counted once
    append(&e.transcript(), &tail(MAIN, ENDS_ON_A_REFUSAL));
    e.scan();
    assert_eq!(refusals(&e), (1, 1));
    assert_eq!(e.counted(), whole);
    e.scan();
    assert_eq!(e.counted(), whole);
}

#[test]
fn a_counted_session_the_scan_reads_to_a_refusal_counts_it_at_once_and_the_notice_moves_it() {
    // a live session that ends on the refusal, found by the scan alone: no whole read ever sees it
    let mut e = env(&head(MAIN, ENDS_ON_A_REFUSAL - 1), SUB);
    e.scan();
    e.backfill();
    assert_eq!(refusals(&e), (1, 0), "the Edit the agent went on from");
    append(
        &e.transcript(),
        &tail(&head(MAIN, ENDS_ON_A_REFUSAL), ENDS_ON_A_REFUSAL - 1),
    );
    e.scan();
    assert_eq!(refusals(&e), (2, 0), "the refusal the file now ends on");
    e.scan();
    scan(&mut e.db, &e.cfg, false).unwrap();
    assert_eq!(
        refusals(&e),
        (2, 0),
        "a scan that finds nothing new changes nothing"
    );
    append(&e.transcript(), &tail(MAIN, ENDS_ON_A_REFUSAL));
    e.scan();
    assert_eq!(refusals(&e), (1, 1));
    assert_eq!(e.counted(), whole_read());
}

#[test]
fn a_session_the_scan_read_to_a_refusal_and_the_backfill_counts_later_is_counted_once_either_way() {
    // the scan first: it carries the refusal, the backfill reads the file as it ends
    let mut e = env(&head(MAIN, ENDS_ON_A_REFUSAL), SUB);
    e.scan();
    e.forget_tools();
    e.scan();
    e.backfill();
    assert_eq!(refusals(&e), (2, 0));
    e.scan();
    assert_eq!(refusals(&e), (2, 0));
    // the message comes after both, in two goes of the scan, with a line in between that says nothing
    append(
        &e.transcript(),
        "{\"type\":\"file-history-snapshot\",\"messageId\":\"m\"}\n",
    );
    e.scan();
    assert_eq!(
        refusals(&e),
        (2, 0),
        "a snapshot is no message: the refusal still waits"
    );
    append(&e.transcript(), &tail(MAIN, ENDS_ON_A_REFUSAL + 1));
    e.scan();
    e.scan();
    assert_eq!(refusals(&e), (1, 1));
}

#[test]
fn a_session_that_ended_on_a_refusal_is_counted_from_its_archive_copy() {
    let mut e = env(&head(MAIN, ENDS_ON_A_REFUSAL), SUB);
    e.scan();
    let agents = e.agents();
    agent_eye::archive::archive_all(&e.db, &e.paths, &agents, &e.cfg).unwrap();
    e.forget_tools();
    std::fs::remove_file(e.transcript()).unwrap();
    std::fs::remove_dir_all(e.dir.join("projects/-tmp-demo").join(SID)).unwrap();
    e.scan();
    assert_eq!(e.backfill().counted, 1);
    assert_eq!(refusals(&e), (2, 0), "nothing can follow a copy");
    e.scan();
    assert_eq!(refusals(&e), (2, 0));
}

#[test]
fn a_sub_agent_that_ends_on_a_refusal_is_counted_once_in_the_same_way() {
    let line = |ty: &str, at: &str, message: &str| {
        format!(
            "{{\"type\":\"{ty}\",\"isSidechain\":true,\"timestamp\":\"2026-11-02T10:03:{at}.000Z\",\"cwd\":\"/tmp/demo\",\"sessionId\":\"{SID}\",\"message\":{message}}}\n"
        )
    };
    let call = line(
        "assistant",
        "00",
        r#"{"role":"assistant","content":[{"type":"tool_use","id":"s9","name":"Write","input":{"file_path":"/work/app/b.rs"}}]}"#,
    );
    let refused = line(
        "user",
        "01",
        r#"{"role":"user","content":[{"type":"tool_result","tool_use_id":"s9","is_error":true,"content":"The user doesn't want to proceed with this tool use. The tool use was rejected."}]}"#,
    );
    let notice = line(
        "user",
        "02",
        r#"{"role":"user","content":[{"type":"text","text":"[Request interrupted by user for tool use]"}]}"#,
    );
    let in_sub = |e: &World| {
        e.calls()
            .iter()
            .filter(|c| c.1 == 1)
            .fold((0, 0), |a, c| (a.0 + c.2[3], a.1 + c.2[4]))
    };
    let mut e = env(MAIN, &format!("{SUB}{call}{refused}"));
    e.scan();
    e.backfill();
    assert_eq!(in_sub(&e), (1, 0), "the refusal its transcript ends on");
    e.scan();
    assert_eq!(in_sub(&e), (1, 0));
    append(&e.sub(), &notice);
    e.scan();
    assert_eq!(
        in_sub(&e),
        (0, 1),
        "the same call, interrupted, counted once"
    );
    e.scan();
    assert_eq!(in_sub(&e), (0, 1));
}
