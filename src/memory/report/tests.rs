use super::*;
use crate::agents::codex::Codex;
use crate::agents::Agents;
use crate::memory::health::Use;
use crate::memory::testing::{
    read_record, strings, touch, write_store, World, CANARY, DAY_MS, NOW,
};
use crate::memory::trend::{record, Trend};
use std::sync::Arc;

fn agents(w: &World) -> Agents {
    Agents::from_vec(vec![Arc::new(w.agent())])
}

fn today() -> String {
    day_of(NOW, &crate::worked::summary::local_offset_ms)
}

fn rows(w: &World) -> Vec<(String, String, i64, i64, i64)> {
    let mut st =
        w.db.conn
            .prepare("SELECT day, store, lines, bytes, files FROM memory_day ORDER BY day, store")
            .unwrap();
    st.query_map([], |r| {
        Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
    })
    .unwrap()
    .map(Result::unwrap)
    .collect()
}

fn made_up(w: &World) {
    write_store(
        &w.mem,
        &[(
            "A",
            &[
                ("a.md", "user"),
                ("b.md", "feedback"),
                ("c.md", "reference"),
            ],
        )],
    );
    w.transcript(
        "-p",
        "s1",
        &[read_record(NOW - DAY_MS, &w.mem.join("a.md"))],
        NOW - 40 * DAY_MS,
    );
    touch(&w.dir.join("projects/-p/s1.jsonl"), NOW - DAY_MS);
}

#[test]
fn a_refresh_stores_todays_reading_once_however_often_it_looks() {
    let w = World::new();
    made_up(&w);
    for _ in 0..3 {
        build(&w.db, &agents(&w), NOW, Options { refresh: true }).unwrap();
    }
    let r = rows(&w);
    assert_eq!(r.len(), 1);
    // the index: a heading, three entries and a blank line; three files
    assert_eq!(
        (r[0].0.as_str(), r[0].1.as_str(), r[0].2, r[0].4),
        (today().as_str(), "memory index", 5, 3)
    );
    assert!(r[0].3 > 100);
}

#[test]
fn a_report_that_does_not_refresh_writes_nothing_and_says_use_is_not_read() {
    let w = World::new();
    made_up(&w);
    let r = build(&w.db, &agents(&w), NOW, Options { refresh: false }).unwrap();
    assert!(rows(&w).is_empty());
    assert!(crate::memory::opens::Opens::load(&w.db, "claude").is_none());
    assert_eq!(r.stores[0].uses, Use::NotRead);
}

#[test]
fn what_a_refresh_read_is_there_for_the_report_that_does_not() {
    let w = World::new();
    made_up(&w);
    build(&w.db, &agents(&w), NOW, Options { refresh: true }).unwrap();
    let r = build(&w.db, &agents(&w), NOW, Options { refresh: false }).unwrap();
    let Use::Opens(u) = &r.stores[0].uses else {
        panic!("not read")
    };
    assert_eq!(
        (u.opened, u.never.as_slice()),
        (1, ["b.md".to_string(), "c.md".to_string()].as_slice())
    );
}

#[test]
fn a_week_of_readings_gives_the_weeks_left() {
    let w = World::new();
    made_up(&w);
    // eight earlier days, the index growing 5 bytes a day toward today's reading
    for i in 1..=8 {
        let day = day_of(NOW - i * DAY_MS, &crate::worked::summary::local_offset_ms);
        record(&w.db, &day, ("claude", "memory index"), (5, 140 - 5 * i, 3)).unwrap();
    }
    let r = build(&w.db, &agents(&w), NOW, Options { refresh: true }).unwrap();
    assert!(
        matches!(
            r.stores[0].trend,
            Trend::Growing {
                days: 9,
                weeks_left: Some(_),
                ..
            }
        ),
        "{:?}",
        r.stores[0].trend
    );
}

#[test]
fn one_day_of_readings_says_growth_needs_more() {
    let w = World::new();
    made_up(&w);
    let r = build(&w.db, &agents(&w), NOW, Options { refresh: true }).unwrap();
    assert_eq!(r.stores[0].trend, Trend::TooShort { days: 1 });
}

#[test]
fn agents_with_no_memory_are_named() {
    let w = World::new();
    made_up(&w);
    let codex = tempfile::tempdir().unwrap();
    let both = Agents::from_vec(vec![
        Arc::new(w.agent()),
        Arc::new(Codex::new(codex.path().to_path_buf())),
    ]);
    let r = build(&w.db, &both, NOW, Options { refresh: false }).unwrap();
    assert_eq!(r.stores.len(), 1);
    assert_eq!(r.none, ["Codex"]);
    assert_eq!(r.none_line().as_deref(), Some("No memory found for Codex."));
}

#[test]
fn the_agents_with_no_memory_are_listed_in_words_a_person_would_write() {
    let mut r = Report {
        now: NOW,
        stores: vec![],
        none: vec![],
    };
    assert_eq!(r.none_line(), None);
    r.none = vec!["Codex".into(), "agy".into()];
    assert_eq!(
        r.none_line().as_deref(),
        Some("No memory found for Codex and agy.")
    );
    r.none = vec!["Codex".into(), "agy".into(), "OpenCode".into()];
    assert_eq!(
        r.none_line().as_deref(),
        Some("No memory found for Codex, agy and OpenCode.")
    );
}

#[test]
fn with_no_memory_anywhere_the_report_says_so_and_nothing_else() {
    let w = World::new();
    std::fs::remove_dir_all(&w.mem).unwrap();
    let r = build(&w.db, &agents(&w), NOW, Options { refresh: true }).unwrap();
    assert_eq!(r.lines(), ["No memory found for Claude."]);
    assert_eq!(r.json()["stores"], serde_json::json!([]));
    assert!(rows(&w).is_empty());
}

#[test]
fn the_lines_print_each_store_under_its_title() {
    let w = World::new();
    made_up(&w);
    let r = build(&w.db, &agents(&w), NOW, Options { refresh: true }).unwrap();
    let lines = r.lines();
    assert_eq!(lines[0], "Claude · memory index (global)");
    assert!(
        lines[1].starts_with("  MEMORY.md loads 5 of 200 lines"),
        "{}",
        lines[1]
    );
}

#[test]
fn no_memory_text_or_folder_path_is_in_the_report_the_lines_or_what_is_stored() {
    let w = World::new();
    made_up(&w);
    let r = build(&w.db, &agents(&w), NOW, Options { refresh: true }).unwrap();
    let everything = strings(&r.json()).join("\n") + &r.lines().join("\n");
    let folder = w.mem.to_string_lossy().into_owned();
    for text in [CANARY, folder.as_str()] {
        assert!(!everything.contains(text), "{text}");
    }
    let kept = w.db.meta_get("memory_opens:claude").unwrap().unwrap();
    assert!(!kept.contains(CANARY) && !kept.contains(&folder));
    let stored = format!("{:?}", rows(&w));
    assert!(!stored.contains(CANARY) && !stored.contains(&folder));
}

#[test]
fn the_memory_files_are_left_as_they_were() {
    let w = World::new();
    made_up(&w);
    let snapshot = |d: &std::path::Path| {
        let mut v: Vec<(String, Vec<u8>, std::time::SystemTime)> = std::fs::read_dir(d)
            .unwrap()
            .flatten()
            .map(|e| {
                (
                    e.file_name().to_string_lossy().into_owned(),
                    std::fs::read(e.path()).unwrap(),
                    e.metadata().unwrap().modified().unwrap(),
                )
            })
            .collect();
        v.sort();
        v
    };
    let before = snapshot(&w.mem);
    build(&w.db, &agents(&w), NOW, Options { refresh: true }).unwrap();
    assert_eq!(snapshot(&w.mem), before);
}

/// Is `word` in `text` as a word of its own?
fn has_word(text: &str, word: &str) -> bool {
    text.match_indices(word).any(|(i, _)| {
        let before = text[..i]
            .chars()
            .next_back()
            .is_none_or(|c| !c.is_alphanumeric() && c != '_');
        let after = text[i + word.len()..]
            .chars()
            .next()
            .is_none_or(|c| !c.is_alphanumeric() && c != '_');
        before && after
    })
}

#[test]
fn the_json_has_the_documented_fields() {
    let w = World::new();
    made_up(&w);
    let v = build(&w.db, &agents(&w), NOW, Options { refresh: true })
        .unwrap()
        .json();
    let api = include_str!("../../../docs/api.md");
    let row = api
        .lines()
        .find(|l| l.starts_with("| `GET /api/memory`"))
        .expect("a route row");
    for key in ["window_days", "stores", "none", "text"] {
        assert!(v.get(key).is_some() && has_word(row, key), "{key}");
    }
    let store = &v["stores"][0];
    let sections = [
        store,
        &store["index"],
        &store["use"],
        &store["trend"],
        &store["index"]["cut"],
        &store["index"]["tail"],
    ];
    for key in sections.iter().flat_map(|s| s.as_object().unwrap().keys()) {
        assert!(has_word(row, key), "docs/api.md does not describe `{key}`");
    }
}

#[test]
fn two_stores_of_one_agent_keep_their_own_readings() {
    let w = World::new();
    // the folder of a project under the home folder, as Claude Code names it
    let home = std::env::var("HOME")
        .unwrap_or_else(|_| "/nonexistent".into())
        .replace(['/', '.'], "-");
    let project = w.dir.join(format!("projects/{home}-code-app/memory"));
    std::fs::create_dir_all(&project).unwrap();
    std::fs::write(project.join("MEMORY.md"), "- [A](a.md)\n").unwrap();
    std::fs::write(project.join("a.md"), "x").unwrap();
    std::fs::write(w.dir.join("settings.json"), "{}").unwrap();
    let second = w.dir.join(format!("projects/{home}-code-lib/memory"));
    std::fs::create_dir_all(&second).unwrap();
    std::fs::write(second.join("MEMORY.md"), "- [A](a.md)\n- [B](b.md)\n").unwrap();
    build(&w.db, &agents(&w), NOW, Options { refresh: true }).unwrap();
    let names: Vec<(String, i64)> = rows(&w).into_iter().map(|r| (r.1, r.2)).collect();
    assert_eq!(
        names,
        [
            ("memory of code-app".to_string(), 1),
            ("memory of code-lib".to_string(), 2)
        ]
    );
}
