//! The stored results: replaced on every scan, an ignore that stays, and the summary line.

use super::*;

#[test]
fn results_are_replaced_and_an_ignore_survives_the_next_scan() {
    let (_t, db) = open_db();
    assert!(list(&db, None, false).unwrap().is_empty());
    assert!(counts(&db).unwrap().is_empty());
    let a = item("proc:1:2", "s1", Kind::Process, "node (pid 1, port 4321)");
    let b = item("unpushed:/r:abc", "s1", Kind::Unpushed, "3 commits in r");
    let c = item("proc:9:9", "s2", Kind::Process, "sleep (pid 9)");
    replace(&db, &[a.clone(), b.clone(), c], NOW).unwrap();
    assert_eq!(counts(&db).unwrap()["s1"], 2);
    assert_eq!(list(&db, Some("s2"), false).unwrap().len(), 1);
    assert!(ignore(&db, "nope", NOW).is_err());
    ignore(&db, &a.key, NOW).unwrap();
    assert_eq!(counts(&db).unwrap()["s1"], 1);
    assert_eq!(list(&db, Some("s1"), true).unwrap().len(), 2);
    // a new scan replaces the rows, and the ignore still holds
    replace(&db, &[a.clone(), b.clone()], NOW + 1).unwrap();
    assert_eq!(list(&db, None, false).unwrap(), vec![b.clone()]);
    // all ignored: the count is gone
    ignore(&db, &b.key, NOW).unwrap();
    assert!(!counts(&db).unwrap().contains_key("s1"));
    assert_eq!(summary_line(&[]), None);
}

#[test]
fn the_summary_line_reads_like_a_sentence() {
    let items = vec![
        item(
            "proc:1:1",
            "s",
            Kind::Process,
            "node vite (pid 1, port 4350)",
        ),
        item(
            "proc:2:1",
            "s",
            Kind::Process,
            "node api (pid 2, port 4321)",
        ),
        item("proc:3:1", "s", Kind::Process, "sleep (pid 3)"),
        item("unpushed:/r:a", "s", Kind::Unpushed, "3 commits in r"),
        item(
            "uncommitted:/r",
            "s",
            Kind::Uncommitted,
            "1 modified file in /r",
        ),
    ];
    assert_eq!(
        summary_line(&items).unwrap(),
        "Leftovers: 2 servers (ports 4321, 4350), 1 process still running, 3 commits not pushed, 1 file not committed"
    );
}

#[test]
fn a_schema_13_file_gets_empty_loose_tables() {
    let tmp = tempfile::tempdir().unwrap();
    let path = tmp.path().join("eye.db");
    {
        let db = Db::open(&path).unwrap();
        db.conn
            .execute_batch("DROP TABLE loose; DROP TABLE loose_ignore;")
            .unwrap();
        db.meta_set("schema_version", "13").unwrap();
    }
    let db = Db::open(&path).unwrap();
    assert_eq!(
        db.meta_get("schema_version").unwrap(),
        Some(crate::db::SCHEMA_VERSION.to_string())
    );
    assert!(list(&db, None, true).unwrap().is_empty());
}
