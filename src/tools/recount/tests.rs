use super::*;
use crate::db::Db;
use crate::tools::{store, ToolCall, ToolOutcome};

const D0: i64 = 20_000 * crate::util::DAY_MS;

fn session(db: &Db, id: &str, state: &str) {
    db.conn
        .execute(
            "INSERT INTO session(id, agent, project_dir, transcript_path, transcript_state) VALUES(?1,'claude','p','/x',?2)",
            [id, state],
        )
        .unwrap();
}

fn counted(db: &Db, id: &str) {
    let call = ToolCall {
        ts: D0,
        tool: "Bash".into(),
        outcome: ToolOutcome::Ok,
        programs: vec!["ls".into()],
        starts: vec!["ls".into()],
        out_bytes: 1,
        provisional: false,
    };
    store::replace(&db.conn, "claude", id, &[call], &[]).unwrap();
    db.conn
        .execute(
            "INSERT INTO context_seen(session_id, kind, name, items, chars) VALUES(?1,'server','S',1,1)",
            [id],
        )
        .unwrap();
    crate::db::meta_set(&db.conn, &store::waiting_key(id), "[]").unwrap();
}

fn rows(db: &Db, id: &str) -> i64 {
    ["tool_day", "program_day", "context_seen", "tool_state"]
        .iter()
        .map(|t| {
            db.conn
                .query_row(
                    &format!("SELECT count(*) FROM {t} WHERE session_id=?1"),
                    [id],
                    |r| r.get::<_, i64>(0),
                )
                .unwrap()
        })
        .sum::<i64>()
        + db.conn
            .query_row(
                "SELECT count(*) FROM meta WHERE key=?1",
                [store::waiting_key(id)],
                |r| r.get::<_, i64>(0),
            )
            .unwrap()
}

#[test]
fn a_database_counted_before_the_version_was_kept_is_forgotten_once() {
    let mut db = Db::open_memory().unwrap();
    session(&db, "a", "present");
    session(&db, "archived", "archived");
    counted(&db, "a");
    counted(&db, "archived");
    db.meta_set(super::super::backfill::DONE_KEY, "1").unwrap();
    assert!(once(&mut db).unwrap());
    assert_eq!((rows(&db, "a"), rows(&db, "archived")), (0, 0));
    assert!(db
        .meta_get(super::super::backfill::DONE_KEY)
        .unwrap()
        .is_none());
    assert_eq!(db.meta_get(KEY).unwrap(), Some(VERSION.to_string()));
    // what is counted after that is the new rules': a later start keeps it
    counted(&db, "a");
    assert!(!once(&mut db).unwrap());
    assert!(rows(&db, "a") > 0);
}

#[test]
fn a_session_no_back_fill_can_read_again_keeps_what_it_had() {
    let mut db = Db::open_memory().unwrap();
    session(&db, "gone", "deleted");
    session(&db, "history", "missing");
    counted(&db, "gone");
    counted(&db, "history");
    let before = (rows(&db, "gone"), rows(&db, "history"));
    assert!(before.0 > 0 && before.1 > 0);
    once(&mut db).unwrap();
    assert_eq!((rows(&db, "gone"), rows(&db, "history")), before);
}

#[test]
fn a_database_counted_by_these_rules_or_newer_ones_is_left_alone() {
    for have in [VERSION, VERSION + 1] {
        let mut db = Db::open_memory().unwrap();
        session(&db, "a", "present");
        counted(&db, "a");
        db.meta_set(KEY, &have.to_string()).unwrap();
        let before = rows(&db, "a");
        assert!(!once(&mut db).unwrap());
        assert_eq!(rows(&db, "a"), before);
        assert_eq!(db.meta_get(KEY).unwrap(), Some(have.to_string()));
    }
}

#[test]
fn an_empty_database_gets_the_version_and_a_value_that_is_no_number_counts_as_old() {
    let mut db = Db::open_memory().unwrap();
    assert!(once(&mut db).unwrap());
    assert_eq!(db.meta_get(KEY).unwrap(), Some(VERSION.to_string()));
    db.meta_set(KEY, "garbage").unwrap();
    assert!(once(&mut db).unwrap());
}

#[test]
fn the_daemon_and_a_command_that_start_together_forget_once() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("eye.db");
    {
        let db = Db::open(&path).unwrap();
        session(&db, "a", "present");
        counted(&db, "a");
    }
    let barrier = std::sync::Arc::new(std::sync::Barrier::new(4));
    let handles: Vec<_> = (0..4)
        .map(|_| {
            let (path, barrier) = (path.clone(), barrier.clone());
            std::thread::spawn(move || {
                let mut db = Db::open(&path).unwrap();
                barrier.wait();
                let did = once(&mut db).unwrap();
                // the first one's work is done, and counted again, before the others look
                if did {
                    counted(&db, "a");
                }
                did
            })
        })
        .collect();
    let did: usize = handles
        .into_iter()
        .map(|h| usize::from(h.join().unwrap()))
        .sum();
    assert_eq!(did, 1);
    let db = Db::open(&path).unwrap();
    assert!(
        rows(&db, "a") > 0,
        "what was counted again was not forgotten by a second start"
    );
}
