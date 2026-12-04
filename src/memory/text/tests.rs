use super::*;
use crate::agents::RecordedUse;
use crate::memory::health::{CutEntry, Loaded, OpenUse};
use crate::memory::testing::{strings, CANARY, LIMIT, NOW};
use crate::util::DAY_MS;

fn say() -> Say<'static> {
    Say {
        now: NOW,
        offset: &|_| 0,
    }
}

fn loaded(lines: i64, bytes: i64) -> Loaded {
    Loaded {
        file: "MEMORY.md".into(),
        lines,
        bytes,
        limit: Some(LIMIT),
        read_lines: lines.min(200),
        read_bytes: bytes.min(25_000),
        cut: vec![],
        tail: vec![("reference".into(), 9), ("feedback".into(), 1)],
        tail_entries: 10,
        entries: lines as usize,
    }
}

fn names(prefix: &str, n: usize) -> Vec<String> {
    (0..n).map(|i| format!("{prefix}{i:02}.md")).collect()
}

/// A store as the report finds Max's: 139 lines and 18.7 KB, nothing cut, 28 never opened.
fn health() -> Health {
    Health {
        agent: "claude".into(),
        agent_name: "Claude".into(),
        store: "memory index".into(),
        from: "global".into(),
        project_dir: None,
        loaded: Some(loaded(139, 19_149)),
        files: 132,
        bytes: 705_000,
        uses: Use::Opens(OpenUse {
            covered_days: 30,
            opened: 104,
            used: vec![],
            never: names("never", 28),
            last: Some(NOW - DAY_MS),
        }),
        recorded: None,
        stale: Some(vec![]),
        oversized: vec![("big.md".into(), 60_000)],
        similar: Some(vec![]),
        links_checked: true,
        missing: vec![],
        unlisted: vec![],
        trend: Trend::Growing {
            days: 12,
            bytes_per_day: 150.0,
            weeks_left: Some(5.2),
        },
        complete: true,
    }
}

#[test]
fn the_note_says_how_full_how_long_it_lasts_and_how_much_is_unused() {
    assert_eq!(
        health().note(),
        "77% of its limit · about 5 weeks left · 28 never opened"
    );
}

#[test]
fn the_note_leads_with_what_a_cut_would_drop() {
    let mut h = health();
    let l = h.loaded.as_mut().unwrap();
    l.lines = 203;
    l.cut = vec![
        CutEntry {
            file: "a.md".into(),
            kind: None,
        },
        CutEntry {
            file: "b.md".into(),
            kind: None,
        },
    ];
    assert_eq!(
        h.note(),
        "2 entries past the cut · 102% of its limit · about 5 weeks left · 28 never opened"
    );
    h.loaded.as_mut().unwrap().cut.pop();
    assert!(h.note().starts_with("1 entry past the cut · "));
}

#[test]
fn a_store_with_no_limit_says_so_and_a_codex_store_says_what_codex_recorded() {
    let mut h = health();
    h.loaded.as_mut().unwrap().limit = None;
    h.uses = Use::NotReported;
    h.trend = Trend::TooShort { days: 1 };
    h.recorded = Some(RecordedUse {
        memories: 12,
        never_used: 7,
        last_used: None,
    });
    assert_eq!(h.note(), "no limit documented · 7 never used");
}

#[test]
fn a_store_with_nothing_to_say_counts_its_files() {
    let mut h = health();
    h.loaded = None;
    h.uses = Use::NotRead;
    h.trend = Trend::TooShort { days: 1 };
    assert_eq!(h.note(), "132 files.");
}

#[test]
fn weeks_are_said_in_words_a_person_would_use() {
    assert_eq!(weeks(0.0), "less than a week");
    assert_eq!(weeks(0.9), "less than a week");
    assert_eq!(weeks(1.0), "about 1 week");
    assert_eq!(weeks(4.6), "about 5 weeks");
    assert_eq!(weeks(51.9), "about 52 weeks");
    assert_eq!(weeks(60.0), "more than a year");
}

#[test]
fn every_finding_is_a_sentence_with_names_and_numbers() {
    let lines = health().lines(&say());
    let text = lines.join("\n");
    for want in [
        "MEMORY.md loads 139 of 200 lines and 18.7 KB of 24.4 KB (77%), about 4.8k tokens in every session.",
        "Nothing is past the cut.",
        "The last 10 entries, the first a cut would drop, are 9 reference, 1 feedback.",
        "It grows by about 150 B a day (12 days of readings); at that pace it reaches its limit in about 5 weeks.",
        "132 files, 688 KB.",
        "104 of 132 files were opened in the last 30 days, last on 2026-12-03.",
        "28 files were never opened: never00.md, never01.md",
        "No file is stale.",
        "1 file is over 10 KB (about 2,500 tokens each time one is opened): big.md (59 KB).",
        "Every entry has its file and every file is listed.",
    ] {
        assert!(text.contains(want), "missing: {want}\n{text}");
    }
}

#[test]
fn a_store_close_to_its_limit_says_so_before_anything_is_cut() {
    let mut h = health();
    h.loaded = Some(loaded(170, 21_000));
    assert!(h
        .lines(&say())
        .contains(&"Nothing is past the cut yet, but it is close to its limit.".to_string()));
}

#[test]
fn a_cut_names_the_entries_and_their_kinds() {
    let mut h = health();
    let l = h.loaded.as_mut().unwrap();
    l.lines = 203;
    l.read_lines = 200;
    l.cut = vec![
        CutEntry {
            file: "a.md".into(),
            kind: Some("reference".into()),
        },
        CutEntry {
            file: "b.md".into(),
            kind: Some("reference".into()),
        },
        CutEntry {
            file: "c.md".into(),
            kind: Some("project".into()),
        },
    ];
    let text = h.lines(&say()).join("\n");
    assert!(
        text.contains(
            "3 entries are past the cut and not loaded (2 reference, 1 project): a.md, b.md, c.md."
        ),
        "{text}"
    );
}

#[test]
fn a_long_list_of_names_stops_and_says_how_many_more() {
    let mut h = health();
    if let Use::Opens(u) = &mut h.uses {
        u.never = names("n", 60);
    }
    let line = h
        .lines(&say())
        .into_iter()
        .find(|l| l.contains("never opened"))
        .unwrap();
    assert!(
        line.starts_with("60 files were never opened: n00.md"),
        "{line}"
    );
    assert!(line.ends_with("n39.md and 20 more."), "{line}");
}

#[test]
fn growth_is_explained_for_every_state() {
    let mut h = health();
    h.trend = Trend::TooShort { days: 1 };
    assert!(h
        .growth_line()
        .starts_with("Growth shows after 7 days of readings; there is 1 so far."));
    h.trend = Trend::TooShort { days: 3 };
    assert!(h.growth_line().contains("there are 3 so far"));
    h.trend = Trend::Flat { days: 9 };
    assert_eq!(h.growth_line(), "It did not grow over the last 9 days.");
    h.trend = Trend::Growing {
        days: 9,
        bytes_per_day: 2048.0,
        weeks_left: None,
    };
    assert_eq!(
        h.growth_line(),
        "It grows by about 2 KB a day (9 days of readings)."
    );
}

#[test]
fn what_eye_cannot_see_is_said_and_not_shown_as_zero() {
    let mut h = health();
    h.uses = Use::NotReported;
    h.stale = None;
    let text = h.lines(&say()).join("\n");
    assert!(
        text.contains("eye cannot see which of its files Claude opens."),
        "{text}"
    );
    assert!(!text.contains("never opened") && !text.contains("stale"));
    h.uses = Use::NotRead;
    assert!(h.lines(&say()).join("\n").contains("is not read yet"));
}

#[test]
fn few_days_of_transcripts_say_that_stale_cannot_be_told() {
    let mut h = health();
    if let Use::Opens(u) = &mut h.uses {
        u.covered_days = 12;
    }
    h.stale = None;
    let text = h.lines(&say()).join("\n");
    assert!(
        text.contains("opened in the 12 days of transcripts there are"),
        "{text}"
    );
    assert!(
        text.contains("Stale files need 30 days of transcripts; there are 12."),
        "{text}"
    );
}

#[test]
fn a_pair_a_missing_file_and_an_unlisted_one_are_said_by_name() {
    let mut h = health();
    h.similar = Some(vec![("a.md".into(), "b.md".into())]);
    h.missing = vec!["gone.md".into()];
    h.unlisted = vec!["loose.md".into()];
    h.stale = Some(vec!["old.md".into()]);
    let text = h.lines(&say()).join("\n");
    for want in [
        "1 pair say nearly the same (at least 80% of their words): a.md and b.md.",
        "1 entry points to a file that is not there: gone.md.",
        "1 file is one the index does not list: loose.md.",
        "1 file is stale (not changed and not opened for 30 days): old.md.",
    ] {
        assert!(text.contains(want), "missing: {want}\n{text}");
    }
}

#[test]
fn codex_use_is_said_as_codex_counts_it() {
    let mut h = health();
    h.uses = Use::NotReported;
    h.agent_name = "Codex".into();
    h.recorded = Some(RecordedUse {
        memories: 12,
        never_used: 7,
        last_used: Some(NOW),
    });
    let text = h.lines(&say()).join("\n");
    assert!(
        text.contains("Codex counts use itself: 12 kept, 7 never used, the last on "),
        "{text}"
    );
    assert!(!text.contains("cannot see"));
}

#[test]
fn the_json_has_the_documented_fields() {
    let v = health().json(&say());
    for key in [
        "agent",
        "store",
        "from",
        "title",
        "note",
        "index",
        "files",
        "bytes",
        "use",
        "recorded",
        "stale",
        "oversized",
        "similar",
        "links",
        "trend",
        "text",
    ] {
        assert!(v.get(key).is_some(), "{key}");
    }
    for key in [
        "file",
        "lines",
        "bytes",
        "line_limit",
        "byte_limit",
        "percent",
        "tokens",
        "tokens_known",
        "entries",
        "read_lines",
        "read_bytes",
        "cut",
        "tail",
    ] {
        assert!(v["index"].get(key).is_some(), "index.{key}");
    }
    assert_eq!(v["index"]["percent"], 77);
    assert_eq!(v["index"]["cut"]["count"], 0);
    assert_eq!(v["use"]["never_count"], 28);
    assert_eq!(v["use"]["reported"], true);
    assert_eq!(v["trend"]["state"], "growing");
    assert_eq!(v["trend"]["weeks_left"], 5.2);
    assert_eq!(v["links"]["missing"], serde_json::json!([]));
}

#[test]
fn the_json_says_when_something_is_not_reported() {
    let mut h = health();
    h.uses = Use::NotRead;
    h.stale = None;
    h.similar = None;
    h.loaded = None;
    let v = h.json(&say());
    assert_eq!(
        v["use"],
        serde_json::json!({"reported": false, "state": "not_read"})
    );
    assert!(v["stale"].is_null() && v["similar"].is_null() && v["index"].is_null());
}

#[test]
fn a_list_in_the_json_stops_at_500_names() {
    let mut h = health();
    if let Use::Opens(u) = &mut h.uses {
        u.never = names("n", 700);
    }
    let v = h.json(&say());
    assert_eq!(v["use"]["never_opened"].as_array().unwrap().len(), 500);
    assert_eq!(v["use"]["never_count"], 700);
}

#[test]
fn no_sentence_or_json_value_holds_the_text_of_a_memory() {
    let mut h = health();
    h.missing = vec!["gone.md".into()];
    let all = strings(&h.json(&say())).join("\n") + &h.lines(&say()).join("\n");
    assert!(!all.contains(CANARY));
}
