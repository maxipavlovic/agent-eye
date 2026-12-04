//! The migrations from 15 on: each adds its tables to an older file and keeps every row.

use super::*;

/// An index from before `usage_day`: the tables are gone and the version is `from`.
fn index_without_usage(dir: &std::path::Path, from: i64) -> Connection {
    let path = dir.join("old.db");
    {
        let db = Db::open(&path).unwrap();
        db.conn
            .execute_batch("DROP TABLE usage_day; DROP TABLE usage_state;")
            .unwrap();
        db.meta_set("schema_version", &from.to_string()).unwrap();
        db.conn
            .execute("INSERT INTO session(id, tok_in) VALUES('s1', 5)", [])
            .unwrap();
    }
    Connection::open(&path).unwrap()
}

#[test]
fn migration_15_adds_the_usage_tables_from_13_and_from_14_and_keeps_every_row() {
    for from in [13, 14] {
        let tmp = tempfile::tempdir().unwrap();
        let db = Db::init(index_without_usage(tmp.path(), from)).unwrap();
        assert_eq!(
            db.meta_get("schema_version").unwrap(),
            Some(SCHEMA_VERSION.to_string())
        );
        assert_eq!(count_rows(&db, "usage_day"), 0);
        assert_eq!(count_rows(&db, "usage_state"), 0);
        assert_eq!(count_rows(&db, "session"), 1);
        // nothing is re-read for them: the cursors are left alone
        assert!(db.cursor_get("/none").unwrap().is_none());
    }
}

fn count_rows(db: &Db, table: &str) -> i64 {
    db.conn
        .query_row(&format!("SELECT count(*) FROM {table}"), [], |r| r.get(0))
        .unwrap()
}

#[test]
fn migration_16_adds_night_run_from_15_and_keeps_every_row() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("old.db");
    {
        let db = Db::open(&path).unwrap();
        db.conn.execute_batch("DROP TABLE night_run;").unwrap();
        db.meta_set("schema_version", "15").unwrap();
        db.conn
            .execute("INSERT INTO session(id, tok_in) VALUES('s1', 5)", [])
            .unwrap();
    }
    let db = Db::init(Connection::open(&path).unwrap()).unwrap();
    assert_eq!(
        db.meta_get("schema_version").unwrap(),
        Some(SCHEMA_VERSION.to_string())
    );
    // the migration to 16 ran: this test only asks that a later schema keeps its table
    // the table is there and empty, and nothing else moved
    assert_eq!(count_rows(&db, "night_run"), 0);
    assert_eq!(count_rows(&db, "session"), 1);
    assert!(crate::night::list(&db, false).unwrap().is_empty());
    assert_eq!(crate::night::planned_count(&db).unwrap(), 0);
}

#[test]
fn migration_17_adds_origin_from_16_and_keeps_every_row() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("old.db");
    {
        let db = Db::open(&path).unwrap();
        db.conn
            .execute_batch("ALTER TABLE session DROP COLUMN origin; ALTER TABLE session DROP COLUMN origin_raw;")
            .unwrap();
        db.meta_set("schema_version", "16").unwrap();
        db.conn
            .execute("INSERT INTO session(id, tok_in) VALUES('s1', 5)", [])
            .unwrap();
    }
    let db = Db::open(&path).unwrap();
    assert_eq!(
        db.meta_get("schema_version").unwrap(),
        Some(SCHEMA_VERSION.to_string())
    );
    // the columns are there and empty (the scan fills them), and nothing else moved
    let s = db.session_by_id("s1").unwrap().unwrap();
    assert_eq!((s.origin, s.origin_raw), (None, None));
    assert_eq!(s.tokens.unwrap().input, 5);
    assert_eq!(count_rows(&db, "session"), 1);
}

#[test]
fn migration_18_adds_the_turn_tables_from_17_and_keeps_every_row() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("old.db");
    {
        let db = Db::open(&path).unwrap();
        db.conn
            .execute_batch(
                "DROP TABLE turn; DROP TABLE turn_state; DROP TABLE correction; DROP TABLE idle_span;",
            )
            .unwrap();
        db.meta_set("schema_version", "17").unwrap();
        db.conn
            .execute("INSERT INTO session(id, tok_in) VALUES('s1', 5)", [])
            .unwrap();
    }
    let db = Db::init(Connection::open(&path).unwrap()).unwrap();
    assert_eq!(
        db.meta_get("schema_version").unwrap(),
        Some(SCHEMA_VERSION.to_string())
    );
    for t in ["turn", "turn_state", "correction", "idle_span"] {
        assert_eq!(count_rows(&db, t), 0, "{t}");
    }
    assert_eq!(count_rows(&db, "session"), 1);
    // the sessions already there wait for the backfill; the cursors are left alone
    assert!(db.cursor_get("/none").unwrap().is_none());
}

const TOOL_TABLES: [&str; 6] = [
    "tool_day",
    "program_day",
    "context_seen",
    "tool_state",
    "memory_day",
    "decision_state",
];

#[test]
fn migration_19_adds_the_tool_tables_from_18_and_keeps_every_row() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("old.db");
    {
        let db = Db::open(&path).unwrap();
        for t in TOOL_TABLES {
            db.conn.execute_batch(&format!("DROP TABLE {t};")).unwrap();
        }
        db.meta_set("schema_version", "18").unwrap();
        db.conn
            .execute("INSERT INTO session(id, tok_in) VALUES('s1', 5)", [])
            .unwrap();
        db.conn
            .execute("INSERT INTO turn_state(session_id) VALUES('s1')", [])
            .unwrap();
    }
    let db = Db::init(Connection::open(&path).unwrap()).unwrap();
    assert_eq!(
        db.meta_get("schema_version").unwrap(),
        Some(SCHEMA_VERSION.to_string())
    );
    for t in TOOL_TABLES {
        assert_eq!(count_rows(&db, t), 0, "{t}");
    }
    assert_eq!(count_rows(&db, "session"), 1);
    assert_eq!(count_rows(&db, "turn_state"), 1);
    // the sessions already there wait for the backfill; the cursors are left alone
    assert!(db.cursor_get("/none").unwrap().is_none());
}

#[test]
fn opening_a_schema_19_database_again_changes_nothing() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("eye.db");
    {
        let db = Db::open(&path).unwrap();
        db.conn
            .execute(
                "INSERT INTO tool_day(session_id, day, agent, tool, sub, calls) VALUES('s1','2026-11-01','claude','Bash',0,3)",
                [],
            )
            .unwrap();
        db.conn
            .execute("INSERT INTO tool_state(session_id) VALUES('s1')", [])
            .unwrap();
    }
    let db = Db::open(&path).unwrap();
    assert_eq!(count_rows(&db, "tool_day"), 1);
    assert_eq!(count_rows(&db, "tool_state"), 1);
    assert_eq!(
        db.meta_get("schema_version").unwrap(),
        Some("19".to_string())
    );
}

/// A build from before schema 19 opens the migrated file, runs its own `CREATE TABLE IF NOT
/// EXISTS` list (this is the one of 0.5, copied) and forgets a session by the tables it knows. It
/// leaves the new tables and their rows alone, and never lowers the version.
const SCHEMA_18_TABLES: &str = "
CREATE TABLE IF NOT EXISTS session(id TEXT PRIMARY KEY);
CREATE TABLE IF NOT EXISTS usage_day(session_id TEXT NOT NULL, day TEXT NOT NULL, model TEXT NOT NULL,
  tok_in INTEGER NOT NULL DEFAULT 0, tok_out INTEGER NOT NULL DEFAULT 0, tok_cw INTEGER NOT NULL DEFAULT 0, tok_cr INTEGER NOT NULL DEFAULT 0,
  PRIMARY KEY(session_id, day, model)) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS turn_state(session_id TEXT PRIMARY KEY, unreadable INTEGER NOT NULL DEFAULT 0);
CREATE TABLE IF NOT EXISTS meta(key TEXT PRIMARY KEY, value TEXT);";

#[test]
fn a_build_from_before_schema_19_works_on_a_schema_19_database_and_orphans_are_not_counted() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("eye.db");
    let db = Db::open(&path).unwrap();
    db.conn
        .execute_batch(
            "INSERT INTO session(id) VALUES('gone'); INSERT INTO session(id) VALUES('kept');
             INSERT INTO tool_day(session_id, day, agent, tool, sub, calls) VALUES('gone','2026-11-01','claude','Bash',0,3);
             INSERT INTO tool_day(session_id, day, agent, tool, sub, calls) VALUES('kept','2026-11-01','claude','Bash',0,4);",
        )
        .unwrap();
    // the older build: its tables, then its own forget
    db.conn.execute_batch(SCHEMA_18_TABLES).unwrap();
    db.conn
        .execute_batch(
            "DELETE FROM usage_day WHERE session_id='gone'; DELETE FROM turn_state WHERE session_id='gone';
             DELETE FROM session WHERE id='gone';",
        )
        .unwrap();
    assert_eq!(
        db.meta_get("schema_version").unwrap(),
        Some(SCHEMA_VERSION.to_string())
    );
    // the new tables are still there, with the forgotten session's rows left behind
    assert_eq!(count_rows(&db, "tool_day"), 2);
    // the report joins the session table, so those rows are in no number
    let reported: i64 = db
        .conn
        .query_row(
            "SELECT COALESCE(sum(t.calls),0) FROM tool_day t JOIN session s ON s.id=t.session_id",
            [],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(reported, 4);
}
