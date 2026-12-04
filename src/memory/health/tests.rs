use super::*;
use crate::agents::Agent;
use crate::memory::opens;
use crate::memory::testing::{
    read_record, store, topic, touch, write_store, World, CANARY, DAY_MS, NOW,
};

fn health(s: &MemoryStore, opens: Option<&Opens>) -> Health {
    build(Inputs {
        agent: "claude",
        agent_name: "Claude",
        store: s,
        opens,
        readings: &[],
        now: NOW,
    })
}

fn plain(w: &World) -> Health {
    health(&store(&w.mem), None)
}

/// The files of the made-up store: `n` memories, named `n001.md`.
fn many(w: &World, n: usize, kinds: &[(usize, &str)]) {
    let kind = |i: usize| {
        kinds
            .iter()
            .rev()
            .find(|(from, _)| i >= *from)
            .map_or("project", |k| k.1)
    };
    let notes: Vec<(String, &str)> = (1..=n).map(|i| (format!("n{i:03}.md"), kind(i))).collect();
    let refs: Vec<(&str, &str)> = notes.iter().map(|(f, k)| (f.as_str(), *k)).collect();
    write_store(&w.mem, &[("Notes", &refs)]);
}

/// Opens of a store whose transcripts reach back `reach` days: each of `read` was opened `ago`
/// days ago by a session.
fn opened(w: &World, reach: i64, read: &[(&str, i64)]) -> Opens {
    w.transcript("-p", "old", &[], NOW - reach * DAY_MS);
    for (i, (file, ago)) in read.iter().enumerate() {
        w.transcript(
            "-p",
            &format!("s{i}"),
            &[read_record(NOW - ago * DAY_MS, &w.mem.join(file))],
            NOW - ago * DAY_MS,
        );
    }
    opens::refresh(&w.db, &w.agent(), &w.agent().memory_stores(), NOW).unwrap()
}

// ---- the limit and the cut

#[test]
fn an_index_of_203_lines_cuts_the_entries_past_line_200_by_name() {
    let w = World::new();
    many(&w, 201, &[]);
    // the index also has a heading and a blank line, so 203 lines: the entries on lines 201 and
    // 202 go
    let h = plain(&w);
    let l = h.loaded.unwrap();
    assert_eq!((l.lines, l.read_lines), (203, 200));
    let cut: Vec<&str> = l.cut.iter().map(|c| c.file.as_str()).collect();
    assert_eq!(cut, ["n200.md", "n201.md"]);
    assert_eq!(l.cut[0].kind.as_deref(), Some("project"));
}

#[test]
fn an_index_under_both_limits_has_no_cut_and_says_how_full_it_is() {
    let w = World::new();
    many(&w, 98, &[]);
    let l = plain(&w).loaded.unwrap();
    assert!(l.cut.is_empty());
    // 98 entries, a heading and a blank line: 100 of 200 lines; its bytes are about 4 KB of 25,000
    assert_eq!(l.lines, 100);
    assert_eq!(l.percent(), Some(50));
    assert_eq!(l.tokens(), (l.bytes + 2) / 4);
}

#[test]
fn the_nearer_limit_sets_the_percent() {
    let l = Loaded {
        file: "MEMORY.md".into(),
        lines: 100,
        bytes: 20_000,
        limit: Some(crate::memory::testing::LIMIT),
        read_lines: 100,
        read_bytes: 20_000,
        cut: vec![],
        tail: vec![],
        tail_entries: 0,
        entries: 100,
    };
    assert_eq!(l.percent(), Some(80));
    assert_eq!(Loaded { limit: None, ..l }.percent(), None);
}

#[test]
fn the_kinds_the_index_ends_with_are_counted_over_its_last_ten_entries() {
    let w = World::new();
    // 3 user, then 10 feedback, then 12 reference at the end: the last ten are all reference
    many(&w, 25, &[(1, "user"), (4, "feedback"), (14, "reference")]);
    let l = plain(&w).loaded.unwrap();
    assert_eq!(
        (l.tail_entries, l.tail),
        (10, vec![("reference".to_string(), 10)])
    );
    // with the last section mixed
    many(&w, 25, &[(1, "feedback"), (20, "reference")]);
    let l = plain(&w).loaded.unwrap();
    assert_eq!(
        l.tail,
        [("reference".to_string(), 6), ("feedback".to_string(), 4)]
    );
}

#[test]
fn an_index_that_is_not_there_has_no_loaded_file_and_no_link_check() {
    let w = World::new();
    std::fs::write(w.mem.join("a.md"), topic("user", None, "a", 40)).unwrap();
    let h = plain(&w);
    assert!(h.loaded.is_none() && !h.links_checked);
    assert_eq!(h.files, 1);
    assert!(h.missing.is_empty() && h.unlisted.is_empty());
}

// ---- links

#[test]
fn entries_without_a_file_and_files_the_index_does_not_list_are_found_by_name() {
    let w = World::new();
    write_store(&w.mem, &[("A", &[("a.md", "user"), ("b.md", "user")])]);
    std::fs::remove_file(w.mem.join("b.md")).unwrap();
    std::fs::write(w.mem.join("orphan.md"), topic("project", None, "o", 40)).unwrap();
    // an entry that names a file that is not markdown but is there is not missing
    std::fs::write(w.mem.join("notes.txt"), "text").unwrap();
    let mut index = std::fs::read_to_string(w.mem.join("MEMORY.md")).unwrap();
    index += "- [Plain](notes.txt) — x\n";
    std::fs::write(w.mem.join("MEMORY.md"), index).unwrap();
    let h = plain(&w);
    assert_eq!(h.missing, ["b.md"]);
    assert_eq!(h.unlisted, ["orphan.md"]);
    assert!(h.links_checked);
}

#[test]
fn wiki_links_in_a_file_that_name_no_memory_are_left_alone() {
    let w = World::new();
    write_store(&w.mem, &[("A", &[("a.md", "user")])]);
    let mut body = std::fs::read_to_string(w.mem.join("a.md")).unwrap();
    body += "see [[a-note-that-is-not-there]] and [[a]]\n";
    std::fs::write(w.mem.join("a.md"), body).unwrap();
    let h = plain(&w);
    assert!(h.missing.is_empty() && h.unlisted.is_empty());
}

// ---- use and stale

#[test]
fn files_nobody_opened_are_listed_and_the_index_is_not_one_of_them() {
    let w = World::new();
    many(&w, 4, &[]);
    let o = opened(&w, 40, &[("n001.md", 3), ("n002.md", 20)]);
    let Use::Opens(u) = health(&store(&w.mem), Some(&o)).uses else {
        panic!("use was not read");
    };
    assert_eq!((u.opened, u.covered_days), (2, 30));
    assert_eq!(u.never, ["n003.md", "n004.md"]);
    assert_eq!(u.last, Some(NOW - 3 * DAY_MS));
    assert_eq!(
        u.used,
        [
            ("n001.md".into(), 1, NOW - 3 * DAY_MS),
            ("n002.md".into(), 1, NOW - 20 * DAY_MS)
        ]
    );
}

#[test]
fn a_file_is_stale_only_when_it_is_neither_changed_nor_opened_for_30_days() {
    let w = World::new();
    write_store(
        &w.mem,
        &[(
            "A",
            &[
                ("old-unused.md", "project"),
                ("old-used.md", "project"),
                ("new-unused.md", "project"),
                ("copied.md", "project"),
            ],
        )],
    );
    let old = NOW - 100 * DAY_MS;
    for f in ["old-unused.md", "old-used.md", "new-unused.md", "copied.md"] {
        touch(&w.mem.join(f), old);
    }
    // changed two days ago
    touch(&w.mem.join("new-unused.md"), NOW - 2 * DAY_MS);
    // its front matter says it changed a week ago, though the file's time is old
    std::fs::write(
        w.mem.join("copied.md"),
        topic("project", Some("2026-11-27T10:00:00Z"), "c", 40),
    )
    .unwrap();
    touch(&w.mem.join("copied.md"), old);
    let o = opened(&w, 40, &[("old-used.md", 5)]);
    let h = health(&store(&w.mem), Some(&o));
    assert_eq!(h.stale, Some(vec!["old-unused.md".to_string()]));
}

#[test]
fn stale_is_not_reported_when_the_transcripts_reach_back_less_than_30_days() {
    let w = World::new();
    many(&w, 3, &[]);
    let o = opened(&w, 12, &[("n001.md", 3)]);
    let h = health(&store(&w.mem), Some(&o));
    assert_eq!(h.stale, None);
    let Use::Opens(u) = h.uses else { panic!() };
    assert_eq!((u.covered_days, u.never.len()), (12, 2));
}

#[test]
fn use_that_was_not_read_or_cannot_be_seen_says_so() {
    let w = World::new();
    many(&w, 3, &[]);
    let h = health(&store(&w.mem), None);
    assert_eq!((h.uses, h.stale), (Use::NotRead, None));
    let mut blind = store(&w.mem);
    blind.opens = false;
    let h = health(&blind, None);
    assert_eq!((h.uses, h.stale), (Use::NotReported, None));
}

// ---- size and repeats

#[test]
fn a_topic_file_over_10_kb_is_oversized_and_one_of_exactly_10_kb_is_not() {
    let w = World::new();
    write_store(
        &w.mem,
        &[(
            "A",
            &[
                ("big.md", "project"),
                ("edge.md", "project"),
                ("huge.md", "project"),
                ("small.md", "project"),
            ],
        )],
    );
    let pad = |n: usize| format!("{}\n", "x".repeat(n));
    std::fs::write(w.mem.join("big.md"), pad(12_000)).unwrap();
    std::fs::write(w.mem.join("edge.md"), pad(10_239)).unwrap();
    std::fs::write(w.mem.join("huge.md"), pad(60_000)).unwrap();
    let h = plain(&w);
    assert_eq!(
        h.oversized,
        [
            ("huge.md".to_string(), 60_001),
            ("big.md".to_string(), 12_001)
        ]
    );
}

#[test]
fn two_files_that_say_the_same_are_a_pair_and_the_rest_are_not() {
    let w = World::new();
    write_store(
        &w.mem,
        &[(
            "A",
            &[
                ("a.md", "project"),
                ("b.md", "project"),
                ("c.md", "project"),
            ],
        )],
    );
    let same = topic("project", None, "same", 60);
    std::fs::write(w.mem.join("a.md"), &same).unwrap();
    std::fs::write(w.mem.join("b.md"), same.replace("same3 ", "other ")).unwrap();
    let h = plain(&w);
    assert_eq!(
        h.similar,
        Some(vec![("a.md".to_string(), "b.md".to_string())])
    );
}

#[test]
fn a_store_that_is_no_index_has_no_oversized_similar_or_link_findings() {
    let w = World::new();
    std::fs::write(w.mem.join("memory_summary.md"), "v1\nzebracanary\n").unwrap();
    for f in ["a.md", "b.md"] {
        std::fs::write(w.mem.join(f), "x".repeat(20_000)).unwrap();
    }
    let s = MemoryStore {
        loaded: Some("memory_summary.md".into()),
        indexed: false,
        limit: None,
        opens: false,
        ..store(&w.mem)
    };
    let h = health(&s, None);
    assert!(h.oversized.is_empty() && h.missing.is_empty() && h.unlisted.is_empty());
    assert_eq!(h.similar, Some(vec![]));
    assert!(!h.links_checked && h.loaded.unwrap().percent().is_none());
    assert_eq!(h.files, 2);
}

#[test]
fn nothing_of_a_memory_is_in_the_health() {
    let w = World::new();
    many(&w, 30, &[]);
    let o = opened(&w, 40, &[("n001.md", 3)]);
    let h = health(&store(&w.mem), Some(&o));
    assert!(!format!("{h:?}").contains(CANARY));
}
