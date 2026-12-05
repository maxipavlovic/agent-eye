//! Tool calls from the files to the database: the normal read of a session and its sub-agents, the
//! backfill of sessions an older eye already read (from the transcript, its sub-agents, or the
//! archive copy), and the rule that keeps a call from being counted twice, whichever of the two
//! comes first and wherever the first read stopped.

#[allow(dead_code)]
#[path = "support/world.rs"]
mod world;

use agent_eye::asked::backfill as asked_backfill;
use agent_eye::config::Config;
use agent_eye::scan::scan;
use agent_eye::tools::backfill;
use std::io::Write;
use std::path::{Path, PathBuf};
use world::World;

const SID: &str = "cccccccc-0000-4000-8000-000000000007";
const MAIN: &str = include_str!("fixtures/claude-tools.jsonl");
const SUB: &str = include_str!("fixtures/claude-tools-sub.jsonl");
/// The two fixtures in one transcript: the questions of `claude-asked.jsonl` come while the agent
/// call of `MAIN` waits for its answer. Both readers keep a carry, and a question is a tool call too.
const BOTH: &str = include_str!("fixtures/claude-tools-asked.jsonl");

/// A Claude Code session whose transcript is `main` and whose sub-agent's is `sub`, in a temp folder
/// eye is told to index.
fn env(main: &str, sub: &str) -> World {
    let tmp = tempfile::tempdir().unwrap();
    let claude = tmp.path().join("claude");
    let proj = claude.join("projects/-tmp-demo");
    std::fs::create_dir_all(proj.join(SID).join("subagents")).unwrap();
    std::fs::write(proj.join(format!("{SID}.jsonl")), main).unwrap();
    std::fs::write(proj.join(SID).join("subagents/agent-1.jsonl"), sub).unwrap();
    World::around(tmp, claude.clone(), |paths| {
        let mut cfg = Config::load_or_create(&paths.config_path()).unwrap();
        // the test's sessions live in temp folders, which eye leaves out by default
        cfg.exclude.temp = false;
        cfg.override_agent_dir("claude", claude);
        cfg
    })
}

/// The first `n` lines of `text`, each with its line break.
fn head(text: &str, n: usize) -> String {
    text.lines().take(n).map(|l| format!("{l}\n")).collect()
}

fn tail(text: &str, n: usize) -> String {
    text.lines().skip(n).map(|l| format!("{l}\n")).collect()
}

impl World {
    fn transcript(&self) -> PathBuf {
        self.dir
            .join("projects/-tmp-demo")
            .join(format!("{SID}.jsonl"))
    }

    fn sub(&self) -> PathBuf {
        self.dir
            .join("projects/-tmp-demo")
            .join(SID)
            .join("subagents/agent-1.jsonl")
    }

    /// The database as it was before schema 19: sessions read, no tool calls.
    fn forget_tools(&self) {
        for t in ["tool_day", "program_day", "tool_state"] {
            self.db
                .conn
                .execute(&format!("DELETE FROM {t}"), [])
                .unwrap();
        }
    }

    fn backfill(&mut self) -> backfill::Pass {
        backfill::run_all(&mut self.db, &self.paths, &self.cfg).unwrap()
    }

    /// The session's calls by tool and `sub`, whatever day: `(tool, sub, calls, errors, blocked,
    /// declined, interrupted, unknown, out_bytes)`.
    fn calls(&self) -> Vec<(String, i64, [i64; 7])> {
        self.db
            .conn
            .prepare(
                "SELECT tool, sub, sum(calls), sum(errors), sum(blocked), sum(declined), sum(interrupted),
                        sum(unknown), sum(out_bytes) FROM tool_day WHERE session_id=?1
                 GROUP BY tool, sub ORDER BY tool, sub",
            )
            .unwrap()
            .query_map([SID], |r| {
                let mut n = [0; 7];
                for (i, v) in n.iter_mut().enumerate() {
                    *v = r.get(i + 2)?;
                }
                Ok((r.get(0)?, r.get(1)?, n))
            })
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap()
    }

    /// The session's programs, whatever day: `(program, lines, starts)`.
    fn programs(&self) -> Vec<(String, i64, i64)> {
        self.db
            .conn
            .prepare(
                "SELECT program, sum(lines), sum(starts) FROM program_day WHERE session_id=?1
                 GROUP BY program ORDER BY program",
            )
            .unwrap()
            .query_map([SID], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap()
    }

    /// Everything the session's calls came to: its tools and its programs.
    fn counted(&self) -> Counted {
        (self.calls(), self.programs())
    }

    fn all_rows(&self) -> i64 {
        ["tool_day", "program_day", "tool_state"]
            .iter()
            .map(|t| {
                self.db
                    .conn
                    .query_row(&format!("SELECT count(*) FROM {t}"), [], |r| {
                        r.get::<_, i64>(0)
                    })
                    .unwrap()
            })
            .sum()
    }
}

fn append(path: &Path, text: &str) {
    let mut f = std::fs::OpenOptions::new().append(true).open(path).unwrap();
    f.write_all(text.as_bytes()).unwrap();
}

/// The calls and the programs of a session, as `World::calls` and `World::programs` give them.
type Counted = (Vec<(String, i64, [i64; 7])>, Vec<(String, i64, i64)>);

/// What the fixtures hold once every call has its result: 13 calls of the session's own and 3 of
/// its sub-agent (each file ends with a call that has none yet).
fn the_fixtures() -> Vec<(String, i64, [i64; 7])> {
    let row = |tool: &str, sub: i64, n: [i64; 7]| (tool.to_string(), sub, n);
    vec![
        row("Agent", 0, [1, 0, 0, 0, 0, 0, 27]),
        row("Bash", 0, [8, 3, 3, 0, 1, 0, 0]).with_bytes(),
        row("Bash", 1, [1, 0, 0, 0, 0, 0, 2]),
        row("Edit", 0, [1, 0, 0, 1, 0, 0, 0]).with_bytes(),
        row("Read", 1, [1, 0, 0, 0, 0, 0, 12]),
        row("WebSearch", 1, [1, 1, 0, 0, 0, 0, 27]),
        row("bash", 0, [1, 0, 0, 0, 0, 1, 0]).with_bytes(),
        row(
            "mcp__claude_ai_Gmail__search_threads",
            0,
            [1, 1, 0, 0, 0, 0, 0],
        )
        .with_bytes(),
        row(
            "mcp__claude_ai_Slack__slack_search_public",
            0,
            [1, 0, 0, 0, 0, 0, 9],
        ),
    ]
}

/// The sizes of results are not what these tests are about: take them from the store.
trait WithBytes {
    fn with_bytes(self) -> Self;
}

impl WithBytes for (String, i64, [i64; 7]) {
    fn with_bytes(mut self) -> Self {
        self.2[6] = -1;
        self
    }
}

/// Rows with the size column set aside where the expectation says `-1`.
fn matching(got: &[(String, i64, [i64; 7])]) -> Vec<(String, i64, [i64; 7])> {
    let want = the_fixtures();
    got.iter()
        .zip(&want)
        .map(|(g, w)| {
            let mut g = g.clone();
            if w.2[6] == -1 {
                g.2[6] = -1;
            }
            g
        })
        .collect()
}

#[test]
fn a_session_read_for_the_first_time_is_counted_by_the_backfill_with_its_sub_agents() {
    let mut e = env(MAIN, SUB);
    e.scan();
    // a first read leaves the session to the backfill
    assert_eq!(e.all_rows(), 0);
    assert_eq!(backfill::waiting(&e.db, &e.agents()).unwrap(), 1);
    let pass = e.backfill();
    assert_eq!((pass.counted, pass.unreadable, pass.left), (1, 0, 0));
    assert_eq!(matching(&e.calls()), the_fixtures());
    // a name is counted once per line that ran it, and once more as a start when it began a
    // command: `head`, `tail` and `wc` only came after a pipe
    let programs: Vec<(String, i64, i64)> = [
        ("(script)", 1, 1),
        ("cat", 1, 1),
        ("echo", 1, 1),
        ("git", 2, 2),
        ("grep", 1, 1),
        ("head", 1, 0),
        ("ls", 1, 1),
        ("make", 1, 1),
        ("npm", 1, 1),
        ("python3", 1, 1),
        ("rm", 1, 1),
        ("sleep", 1, 1),
        ("tail", 1, 0),
        ("wc", 1, 0),
    ]
    .iter()
    .map(|(p, n, s)| (p.to_string(), *n, *s))
    .collect();
    assert_eq!(e.programs(), programs);
    // done once: another pass finds nothing, and writes the mark
    assert_eq!(e.backfill().counted, 0);
    assert!(e.db.meta_get(backfill::DONE_KEY).unwrap().is_some());
}

#[test]
fn a_scan_that_finds_nothing_new_changes_nothing() {
    let mut e = env(MAIN, SUB);
    e.scan();
    e.backfill();
    let before = e.counted();
    e.scan();
    e.scan();
    scan(&mut e.db, &e.cfg, false).unwrap();
    assert_eq!(e.counted(), before);
}

#[test]
fn a_counted_session_that_grows_gets_only_what_is_new_from_the_normal_read() {
    let whole = whole_read();
    let mut e = env(&head(MAIN, 12), &head(SUB, 4));
    e.scan();
    e.backfill();
    assert_ne!(e.calls(), whole.0);
    append(&e.transcript(), &tail(MAIN, 12));
    append(&e.sub(), &tail(SUB, 4));
    e.scan();
    assert_eq!(e.counted(), whole);
    e.scan();
    assert_eq!(e.counted(), whole);
}

/// What a session that was read, lost its tool calls (as before the upgrade) and then grew holds
/// when the whole files are read at once.
fn whole_read() -> Counted {
    let mut e = env(MAIN, SUB);
    e.scan();
    e.backfill();
    e.counted()
}

/// A session read up to `main_at` lines of its transcript and `sub_at` of its sub-agent's, without
/// tool calls, that then grew by the rest.
fn grown_without_tools(main_at: usize, sub_at: usize) -> World {
    let e = env(&head(MAIN, main_at), &head(SUB, sub_at));
    let mut e = e;
    e.scan();
    e.forget_tools();
    append(&e.transcript(), &tail(MAIN, main_at));
    append(&e.sub(), &tail(SUB, sub_at));
    e
}

/// Every order of the scan, the backfill and a file that grows: each gives the whole read.
fn assert_every_order_gives(whole: &Counted, main_at: usize, sub_at: usize) {
    let at = format!("main split after line {main_at}, sub-agent after {sub_at}");
    // the scan first: it adds nothing to a session without tool calls, the backfill then reads it whole
    let mut e = grown_without_tools(main_at, sub_at);
    e.scan();
    e.backfill();
    e.scan();
    assert_eq!(&e.counted(), whole, "scan first, {at}");

    // the backfill first: it waits for the scan if that has not read the new lines yet
    let mut e = grown_without_tools(main_at, sub_at);
    e.backfill();
    e.scan();
    e.backfill();
    e.scan();
    assert_eq!(&e.counted(), whole, "backfill first, {at}");

    // counted early, the rest read by the normal read
    let mut e = env(&head(MAIN, main_at), &head(SUB, sub_at));
    e.scan();
    e.backfill();
    append(&e.transcript(), &tail(MAIN, main_at));
    append(&e.sub(), &tail(SUB, sub_at));
    e.scan();
    e.backfill();
    e.scan();
    assert_eq!(&e.counted(), whole, "counted early, {at}");
}

#[test]
fn a_session_that_grew_before_the_backfill_got_to_it_is_counted_once_whichever_comes_first() {
    let whole = whole_read();
    // wherever the first read of the session's own transcript stopped
    for at in 1..MAIN.lines().count() {
        assert_every_order_gives(&whole, at, SUB.lines().count());
    }
    // and wherever the first read of the sub-agent's stopped
    for at in 1..SUB.lines().count() {
        assert_every_order_gives(&whole, MAIN.lines().count(), at);
    }
    // both in the middle
    assert_every_order_gives(&whole, 22, 3);
}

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

#[test]
fn a_big_session_that_is_still_being_written_does_not_hold_the_backfill_back() {
    let mut e = env(MAIN, SUB);
    // a newer session, bigger than the bytes a pass reads, whose transcript grew after the scan
    let id = "cccccccc-0000-4000-8000-000000000008";
    let line = |at: &str, text: &str| {
        format!(
            "{{\"type\":\"user\",\"isSidechain\":false,\"timestamp\":\"2026-11-03T10:00:{at}.000Z\",\"cwd\":\"/tmp/demo\",\"sessionId\":\"{id}\",\"message\":{{\"role\":\"user\",\"content\":\"{text}\"}}}}\n"
        )
    };
    let big = e.dir.join("projects/-tmp-demo").join(format!("{id}.jsonl"));
    let mut text = line("00", "start");
    for _ in 0..33 {
        text += &line("01", &"x".repeat(1 << 20));
    }
    std::fs::write(&big, text).unwrap();
    e.scan();
    append(&big, &line("02", "more"));
    let pass = e.backfill();
    assert_eq!(
        (pass.counted, pass.left),
        (1, 1),
        "the session that waits for its scan is passed over, and the other is counted"
    );
    assert_eq!(matching(&e.calls()), the_fixtures());
    // once the scan has caught up with it, it is counted too
    e.scan();
    assert_eq!(e.backfill().counted, 1);
}

#[test]
fn a_session_in_a_folder_excluded_after_it_was_indexed_gets_no_calls_from_the_backfill() {
    let mut e = env(MAIN, SUB);
    e.scan();
    e.cfg.exclude.paths = vec!["/tmp/demo".into()];
    assert_eq!(e.backfill().counted, 1);
    assert_eq!(e.calls(), vec![]);
    assert_eq!(backfill::waiting(&e.db, &e.agents()).unwrap(), 0);
}

#[test]
fn a_folder_excluded_after_a_session_was_counted_adds_no_more_calls() {
    let mut e = env(&head(MAIN, 12), &head(SUB, 4));
    e.scan();
    e.backfill();
    let before = e.calls();
    e.cfg.exclude.paths = vec!["/tmp/demo".into()];
    append(&e.transcript(), &tail(MAIN, 12));
    append(&e.sub(), &tail(SUB, 4));
    e.scan();
    assert_eq!(e.calls(), before);
}

#[test]
fn a_full_scan_and_a_rewritten_transcript_leave_the_session_to_the_backfill_again() {
    let mut e = env(MAIN, SUB);
    e.scan();
    e.backfill();
    scan(&mut e.db, &e.cfg, true).unwrap();
    assert_eq!(e.all_rows(), 0, "a full scan starts over");
    e.backfill();
    assert_eq!(matching(&e.calls()), the_fixtures());

    // shorter than before: the adapter reads it again from the start
    std::fs::write(e.transcript(), head(MAIN, 4)).unwrap();
    e.scan();
    assert!(
        e.calls().iter().all(|c| c.1 == 1),
        "the session's own calls are gone"
    );
    e.backfill();
    let own: i64 = e.calls().iter().filter(|c| c.1 == 0).map(|c| c.2[0]).sum();
    assert_eq!(own, 1, "one call with its result in the first four lines");
}

#[test]
fn an_old_session_gets_its_calls_from_its_files_and_nothing_else_changes() {
    let mut e = env(MAIN, SUB);
    e.scan();
    let cursors = |e: &World| -> Vec<String> {
        e.db.conn
            .prepare("SELECT path||'|'||COALESCE(marker,'') FROM cursor ORDER BY path")
            .unwrap()
            .query_map([], |r| r.get(0))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap()
    };
    let before = cursors(&e);
    e.forget_tools();
    e.backfill();
    assert_eq!(cursors(&e), before);
    assert_eq!(matching(&e.calls()), the_fixtures());
}

#[test]
fn a_session_whose_transcript_is_gone_is_counted_from_its_archive_copy_without_its_sub_agents() {
    let mut e = env(MAIN, SUB);
    e.scan();
    let agents = e.agents();
    agent_eye::archive::archive_all(&e.db, &e.paths, &agents, &e.cfg).unwrap();
    e.forget_tools();
    std::fs::remove_file(e.transcript()).unwrap();
    std::fs::remove_dir_all(e.dir.join("projects/-tmp-demo").join(SID)).unwrap();
    e.scan();
    assert_eq!(e.backfill().counted, 1);
    let own: i64 = e.calls().iter().filter(|c| c.1 == 0).map(|c| c.2[0]).sum();
    let sub: i64 = e.calls().iter().filter(|c| c.1 == 1).map(|c| c.2[0]).sum();
    assert_eq!((own, sub), (13, 0));
    assert_eq!(backfill::waiting(&e.db, &e.agents()).unwrap(), 0);
}

#[test]
fn a_sub_agent_file_the_scan_has_not_read_yet_makes_the_backfill_wait() {
    let mut e = env(MAIN, SUB);
    e.scan();
    e.forget_tools();
    // a second sub-agent appears after the scan
    std::fs::write(
        e.dir
            .join("projects/-tmp-demo")
            .join(SID)
            .join("subagents/agent-2.jsonl"),
        SUB,
    )
    .unwrap();
    assert_eq!(e.backfill().counted, 0);
    assert_eq!(e.all_rows(), 0);
    e.scan();
    assert_eq!(e.backfill().counted, 1);
    let sub: i64 = e.calls().iter().filter(|c| c.1 == 1).map(|c| c.2[0]).sum();
    assert_eq!(sub, 6);
}

#[test]
fn an_unreadable_session_is_marked_and_not_asked_for_again() {
    use std::os::unix::fs::PermissionsExt;
    let mut e = env(MAIN, SUB);
    e.scan();
    e.forget_tools();
    std::fs::set_permissions(e.transcript(), std::fs::Permissions::from_mode(0o000)).unwrap();
    if std::fs::File::open(e.transcript()).is_ok() {
        return; // running as root: nothing is unreadable
    }
    let pass = e.backfill();
    assert_eq!((pass.counted, pass.unreadable), (0, 1));
    assert_eq!(e.backfill().unreadable, 0);
    assert_eq!(backfill::waiting(&e.db, &e.agents()).unwrap(), 0);
    assert_eq!(e.all_rows(), 1, "only the mark");
}

/// A question as the tests compare it: the key, the question, how it ended and what was picked.
type Question = (String, String, String, String);

impl World {
    fn questions(&self) -> Vec<Question> {
        self.db
            .conn
            .prepare(
                "SELECT key, title, status, COALESCE(detail,'') FROM stream
                 WHERE session_id=?1 AND kind='asked' ORDER BY sort, key",
            )
            .unwrap()
            .query_map([SID], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap()
    }

    /// The database as it was before 0.6: sessions read, no tool calls and no questions kept.
    fn forget_both(&self) {
        self.forget_tools();
        self.db
            .conn
            .execute("DELETE FROM stream WHERE kind='asked'", [])
            .unwrap();
        self.db
            .conn
            .execute("DELETE FROM meta WHERE key LIKE 'asked_seen:%'", [])
            .unwrap();
    }

    fn backfill_questions(&mut self) -> asked_backfill::Pass {
        asked_backfill::run_all(&mut self.db, &self.paths, &self.cfg).unwrap()
    }

    /// Nothing is left for either back-fill.
    fn nothing_waits(&self) -> bool {
        backfill::waiting(&self.db, &self.agents()).unwrap() == 0
            && asked_backfill::waiting(&self.db, &self.agents()).unwrap() == 0
    }
}

/// What a session holds in both readers' tables: its calls and its questions.
type Both = (Vec<(String, i64, [i64; 7])>, Vec<Question>);

fn both_of(e: &World) -> Both {
    (e.calls(), e.questions())
}

/// The session as one read of `BOTH` and its sub-agent leaves it, with both back-fills done.
fn both_whole() -> Both {
    let mut e = env(BOTH, SUB);
    e.scan();
    e.backfill();
    e.backfill_questions();
    assert!(e.nothing_waits());
    both_of(&e)
}

/// Every order of the scan, the two back-fills and a file that grows, for a transcript that holds
/// calls and questions, gives the whole read: the shared carry holds both readers' waiting calls
/// at the split, and neither reader may lose or repeat what the other one keeps.
fn assert_every_order_gives_both(whole: &Both, at: usize) {
    let grown = || {
        let mut e = env(&head(BOTH, at), SUB);
        e.scan();
        e.forget_both();
        append(&e.transcript(), &tail(BOTH, at));
        e
    };
    // the scan first: it adds nothing to a session without calls and questions, the back-fills read it whole
    let mut e = grown();
    e.scan();
    e.backfill();
    e.backfill_questions();
    e.scan();
    assert_eq!(&both_of(&e), whole, "scan first, split after line {at}");
    assert!(e.nothing_waits());

    // a back-fill first (the questions', then the calls'): each waits for the scan if that has not
    // read the new lines yet
    let mut e = grown();
    e.backfill_questions();
    e.backfill();
    e.scan();
    e.backfill();
    e.backfill_questions();
    e.scan();
    assert_eq!(
        &both_of(&e),
        whole,
        "back-fills first, split after line {at}"
    );
    assert!(e.nothing_waits());

    // kept early by both back-fills, the rest read by the normal read
    let mut e = env(&head(BOTH, at), SUB);
    e.scan();
    e.backfill();
    e.backfill_questions();
    append(&e.transcript(), &tail(BOTH, at));
    e.scan();
    e.backfill();
    e.backfill_questions();
    e.scan();
    assert_eq!(&both_of(&e), whole, "kept early, split after line {at}");
    assert!(e.nothing_waits());
}

#[test]
fn a_session_with_calls_and_questions_keeps_both_once_whichever_comes_first_and_wherever_the_read_stopped(
) {
    let whole = both_whole();
    // the fixture holds what both readers are there for
    assert_eq!(whole.1.len(), 7);
    assert!(whole.0.iter().any(|c| c.0 == "AskUserQuestion" && c.1 == 0));
    for at in 1..BOTH.lines().count() {
        assert_every_order_gives_both(&whole, at);
    }
}
