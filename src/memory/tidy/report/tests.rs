use super::*;
use crate::memory::tidy::record::Record;
use std::collections::BTreeMap;

fn counts(lines: i64, bytes: i64, percent: i64) -> Counts {
    Counts {
        lines,
        bytes,
        line_limit: Some(200),
        byte_limit: Some(25_000),
        percent: Some(percent),
        entries: lines - 8,
        files: 100,
        oversized: 1,
        long_lines: 4,
    }
}

fn run(status: &str) -> Run {
    Run {
        id: 14,
        kind: "memory".into(),
        status: status.into(),
        ..Run::default()
    }
}

fn record(outcome: Option<Outcome>) -> Record {
    Record {
        agent: "claude".into(),
        store: "memory index".into(),
        title: "Claude · memory index (global)".into(),
        loaded: Some("MEMORY.md".into()),
        index_file: Some("MEMORY.md".into()),
        started_at: 0,
        day: "2026-12-04".into(),
        before: counts(139, 19_200, 77),
        files: BTreeMap::new(),
        stale: vec![],
        outcome,
        applied: None,
    }
}

fn outcome() -> Outcome {
    Outcome {
        after: counts(96, 13_400, 54),
        moved: 31,
        reordered: 4,
        shortened: 12,
        split: vec!["big.md".into()],
        merged: vec!["twin.md".into()],
        archive: Some("archive-2026-12-04.md".into()),
        near_duplicates: vec![["a.md".into(), "b.md".into()]],
        contradictions: vec![["c.md".into(), "d.md".into()]],
        checked: true,
        ..Outcome::default()
    }
}

fn here() -> Now {
    Now {
        live_unchanged: Some(true),
        copy_there: true,
    }
}

#[test]
fn a_result_that_fits_says_what_changed_in_counts_and_names() {
    let rec = record(Some(outcome()));
    let r = run("done");
    let st = status(&r, &rec, &here());
    assert_eq!((st.state, st.can_apply), ("proposed", true));
    let text = lines(&r, &rec, &st);
    assert_eq!(
        text,
        [
            "Index: 139 → 96 lines, 18.8 KB → 13.1 KB (77% → 54% of the limit).",
            "Index changes: 31 entries moved to archive-2026-12-04.md, 4 reordered, 12 lines shortened.",
            "Files: 1 split (big.md), 1 duplicate merged (twin.md).",
            "Checked against your folder: every line of every memory is still there, and nothing was deleted that is not a duplicate.",
            "Near-duplicates for you to look at, left as they are: a.md and b.md.",
            "Contradictions for you to look at, left as they are: c.md and d.md.",
            "Nothing is changed in your memory until you apply it: eye memory tidy apply 14. It is backed up first, and eye memory tidy undo 14 puts it back.",
        ]
    );
}

#[test]
fn a_result_that_broke_a_rule_names_the_files_and_cannot_be_applied() {
    let mut o = outcome();
    o.problems = vec![Problem {
        file: "who.md".into(),
        kind: "rewrote".into(),
    }];
    let rec = record(Some(o));
    let r = run("done");
    let st = status(&r, &rec, &here());
    assert_eq!((st.state, st.can_apply), ("not_safe", false));
    let text = lines(&r, &rec, &st).join("\n");
    assert!(
        text.contains("Not safe to apply: who.md changed what it says."),
        "{text}"
    );
    assert!(!text.contains("Checked against your folder"), "{text}");
}

#[test]
fn the_states_a_run_can_be_in() {
    let rec = record(Some(outcome()));
    let s = |r: &Run, rec: &Record, now: &Now| status(r, rec, now).state;
    assert_eq!(s(&run("running"), &record(None), &here()), "waiting");
    assert_eq!(s(&run("failed"), &record(None), &here()), "failed");
    assert_eq!(s(&run("stopped"), &rec, &here()), "failed");
    assert_eq!(s(&run("done"), &record(None), &here()), "failed");
    assert_eq!(
        s(
            &run("done"),
            &rec,
            &Now {
                live_unchanged: Some(false),
                copy_there: true
            }
        ),
        "live_changed"
    );
    assert_eq!(
        s(
            &run("done"),
            &rec,
            &Now {
                live_unchanged: None,
                copy_there: true
            }
        ),
        "live_changed"
    );
    assert_eq!(
        s(
            &run("done"),
            &rec,
            &Now {
                live_unchanged: Some(true),
                copy_there: false
            }
        ),
        "discarded"
    );
    let mut applied = rec.clone();
    applied.applied = Some(Applied {
        at: 1_796_385_600_000,
        backup: "b".into(),
        hash_after: String::new(),
        files_after: BTreeMap::new(),
        undone_at: None,
        undo_backup: None,
    });
    let st = status(&run("done"), &applied, &here());
    assert_eq!(
        (st.state, st.can_apply, st.can_undo),
        ("applied", false, true)
    );
    applied.applied.as_mut().unwrap().undone_at = Some(1_796_385_700_000);
    let st = status(&run("done"), &applied, &here());
    assert_eq!(
        (st.state, st.can_apply, st.can_undo),
        ("undone", true, false)
    );
}

#[test]
fn a_run_that_has_not_ended_says_how_the_memory_stands_and_that_it_waits() {
    let rec = record(None);
    let r = run("running");
    let st = status(&r, &rec, &here());
    assert_eq!(
        lines(&r, &rec, &st),
        [
            "Index now: 139 lines, 18.8 KB (77% of the limit).",
            "Waiting for the run to finish."
        ]
    );
}

#[test]
fn nothing_moved_and_no_limit_are_said_plainly() {
    let mut o = outcome();
    o.moved = 0;
    o.reordered = 0;
    o.shortened = 0;
    o.split.clear();
    o.merged.clear();
    o.near_duplicates.clear();
    o.contradictions.clear();
    o.after = Counts {
        percent: None,
        ..o.after
    };
    let mut rec = record(Some(o));
    rec.before.percent = None;
    let r = run("done");
    let st = status(&r, &rec, &here());
    let text = lines(&r, &rec, &st);
    assert_eq!(text[0], "Index: 139 → 96 lines, 18.8 KB → 13.1 KB.");
    assert_eq!(text[1], "Nothing moved in the index.");
}

#[test]
fn the_json_carries_the_numbers_the_state_and_the_sentences() {
    let rec = record(Some(outcome()));
    let r = run("done");
    let st = status(&r, &rec, &here());
    let v = json(&r, &rec, &st);
    assert_eq!(v["state"], "proposed");
    assert_eq!(v["can_apply"], true);
    assert_eq!(v["before"]["percent"], 77);
    assert_eq!(v["after"]["percent"], 54);
    assert_eq!(v["moved"], 31);
    assert_eq!(v["split"], serde_json::json!(["big.md"]));
    assert_eq!(v["near_duplicates"], serde_json::json!([["a.md", "b.md"]]));
    assert_eq!(v["store"], "Claude · memory index (global)");
    assert_eq!(v["text"].as_array().unwrap().len(), 7);
    // a run that has not ended has no result yet, and that is not zero
    let v = json(
        &run("running"),
        &record(None),
        &status(&run("running"), &record(None), &here()),
    );
    assert!(v["after"].is_null() && v["moved"].is_null() && v["problems"].is_null());
}

#[test]
fn a_long_list_of_names_says_how_many_more_there_are() {
    let mut o = outcome();
    o.near_duplicates = (0..12)
        .map(|i| [format!("a{i}.md"), format!("b{i}.md")])
        .collect();
    let rec = record(Some(o));
    let r = run("done");
    let st = status(&r, &rec, &here());
    let text = lines(&r, &rec, &st).join("\n");
    assert!(text.contains("a7.md and b7.md; and 4 more."), "{text}");
}
