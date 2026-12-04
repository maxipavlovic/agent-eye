use super::*;
use rusqlite::Connection;

/// `stage1_outputs` as Codex 0.167 creates it (read from a real `memories_1.sqlite`), with
/// made-up rows: `(thread, usage_count, last_usage)`.
fn database(dir: &Path, n: u32, rows: &[(&str, Option<i64>, Option<i64>)]) {
    let conn = Connection::open(dir.join(format!("memories_{n}.sqlite"))).unwrap();
    conn.execute_batch(
        "CREATE TABLE stage1_outputs (
            thread_id TEXT PRIMARY KEY, source_updated_at INTEGER NOT NULL,
            raw_memory TEXT NOT NULL, rollout_summary TEXT NOT NULL, rollout_slug TEXT,
            generated_at INTEGER NOT NULL, usage_count INTEGER, last_usage INTEGER,
            selected_for_phase2 INTEGER NOT NULL DEFAULT 0,
            selected_for_phase2_source_updated_at INTEGER);",
    )
    .unwrap();
    for (thread, count, last) in rows {
        conn.execute(
            "INSERT INTO stage1_outputs(thread_id, source_updated_at, raw_memory, rollout_summary,
               generated_at, usage_count, last_usage) VALUES (?1, 1, 'zebracanary', 'zebracanary', 1, ?2, ?3)",
            rusqlite::params![thread, count, last],
        )
        .unwrap();
    }
}

fn folder_with(dir: &Path, name: &str, files: &[&str]) {
    let f = dir.join(name);
    std::fs::create_dir_all(f.join("rollout_summaries")).unwrap();
    for file in files {
        std::fs::write(f.join(file), "zebracanary\n").unwrap();
    }
}

#[test]
fn a_codex_home_with_no_memories_has_no_store() {
    let t = tempfile::tempdir().unwrap();
    assert!(stores(t.path()).is_empty());
}

#[test]
fn a_memories_folder_is_a_store_that_loads_the_summary_and_names_no_limit() {
    let t = tempfile::tempdir().unwrap();
    folder_with(t.path(), "memories", &["memory_summary.md", "MEMORY.md"]);
    let s = stores(t.path());
    assert_eq!(s.len(), 1);
    assert_eq!(
        (s[0].store.as_str(), s[0].from.as_str()),
        ("memories", "global")
    );
    assert_eq!(s[0].dir, t.path().join("memories"));
    assert_eq!(s[0].loaded.as_deref(), Some("memory_summary.md"));
    assert!(!s[0].indexed && !s[0].opens);
    assert_eq!(s[0].limit, None);
    assert_eq!(s[0].recorded, None);
}

#[test]
fn a_folder_without_the_summary_loads_nothing() {
    let t = tempfile::tempdir().unwrap();
    folder_with(t.path(), "memories_v2", &["raw_memories.md"]);
    assert_eq!(stores(t.path())[0].loaded, None);
}

#[test]
fn the_old_folder_wins_when_both_are_there() {
    let t = tempfile::tempdir().unwrap();
    folder_with(t.path(), "memories_v2", &["memory_summary.md"]);
    assert_eq!(stores(t.path())[0].dir, t.path().join("memories_v2"));
    folder_with(t.path(), "memories", &["memory_summary.md"]);
    assert_eq!(stores(t.path())[0].dir, t.path().join("memories"));
}

#[test]
fn the_use_codex_records_is_read() {
    let t = tempfile::tempdir().unwrap();
    database(
        t.path(),
        1,
        &[
            ("a", Some(4), Some(1_764_000_000)),
            ("b", None, None),
            ("c", Some(0), None),
            ("d", Some(1), Some(1_764_500_000)),
        ],
    );
    let s = stores(t.path());
    assert_eq!(
        s[0].recorded,
        Some(RecordedUse {
            memories: 4,
            never_used: 2,
            last_used: Some(1_764_500_000_000),
        })
    );
    // the folder is not there yet, and the store still says so
    assert_eq!(s[0].loaded, None);
}

#[test]
fn a_last_use_in_milliseconds_stays_in_milliseconds() {
    let t = tempfile::tempdir().unwrap();
    database(t.path(), 1, &[("a", Some(1), Some(1_764_000_000_000))]);
    assert_eq!(
        stores(t.path())[0].recorded.unwrap().last_used,
        Some(1_764_000_000_000)
    );
}

#[test]
fn a_database_with_no_rows_and_no_folder_is_no_store() {
    let t = tempfile::tempdir().unwrap();
    database(t.path(), 1, &[]);
    assert!(stores(t.path()).is_empty());
}

#[test]
fn the_newest_database_is_the_one_read() {
    let t = tempfile::tempdir().unwrap();
    database(t.path(), 1, &[("a", Some(1), Some(5))]);
    database(t.path(), 2, &[]);
    assert!(stores(t.path()).is_empty());
}

#[test]
fn a_database_that_is_not_one_is_no_use_recorded() {
    let t = tempfile::tempdir().unwrap();
    std::fs::write(t.path().join("memories_1.sqlite"), "not a database").unwrap();
    folder_with(t.path(), "memories", &["memory_summary.md"]);
    assert_eq!(stores(t.path())[0].recorded, None);
}

#[test]
fn reading_leaves_the_database_as_it_was() {
    let t = tempfile::tempdir().unwrap();
    database(t.path(), 1, &[("a", Some(1), Some(5))]);
    let p = t.path().join("memories_1.sqlite");
    let before = std::fs::read(&p).unwrap();
    stores(t.path());
    assert_eq!(std::fs::read(&p).unwrap(), before);
    let names: Vec<_> = std::fs::read_dir(t.path()).unwrap().flatten().collect();
    assert_eq!(names.len(), 1, "nothing is written beside it");
}
