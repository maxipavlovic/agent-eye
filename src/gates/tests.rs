use super::*;
use rusqlite::params;

fn cfg(extra: &str) -> Config {
    Config::parse(&format!(
        "[agents]\nenabled = [\"claude\"]\n[exclude]\ntemp = false\npaths = [\"/work/private\"]\n{extra}"
    ))
    .unwrap()
}

fn session(db: &Db, id: &str, agent: &str, cwd: &str, origin: Option<&str>, hidden: Option<i64>) {
    db.conn
        .execute(
            "INSERT INTO session(id, agent, cwd, origin, hidden, first_prompt, prompt_count)
             VALUES(?1,?2,?3,?4,?5,'build the thing',5)",
            params![id, agent, cwd, origin, hidden],
        )
        .unwrap();
}

/// One session of each kind a rule can leave out, and one that is kept.
fn world() -> Db {
    let db = Db::open_memory().unwrap();
    session(&db, "kept", "claude", "/work/a", None, None);
    session(&db, "hand", "claude", "/work/a", None, Some(1));
    session(&db, "off", "codex", "/work/a", None, None);
    session(&db, "private", "claude", "/work/private/x", None, None);
    session(&db, "app", "claude", "/work/a", Some("app"), None);
    session(&db, "script", "claude", "/work/a", Some("headless"), None);
    session(&db, "night", "claude", "/work/a", Some("night"), None);
    session(&db, "tidy", "claude", "/work/memory", None, None);
    db.conn
        .execute(
            "INSERT INTO night_run(kind, agent, folder, prompt, night, status, run_session_id, created_at)
             VALUES('memory','claude','/memory','Tidy memory','2026-11-01','done','tidy',1)",
            [],
        )
        .unwrap();
    db
}

fn ids(set: HashSet<String>) -> Vec<String> {
    let mut v: Vec<String> = set.into_iter().collect();
    v.sort();
    v
}

#[test]
fn counts_leave_out_what_the_users_own_lists_leave_out_and_nothing_else() {
    let db = world();
    // hidden by hand, an agent that is off and a folder `[exclude]` keeps out; a program's session
    // counts unless `[board] quiet` lists its origin
    assert_eq!(
        ids(left_out(&db, &cfg(""), Purpose::Counts).unwrap()),
        ["hand", "off", "private"]
    );
    assert_eq!(
        ids(left_out(&db, &cfg("[board]\nquiet = [\"app\"]\n"), Purpose::Counts).unwrap()),
        ["app", "hand", "off", "private"]
    );
}

#[test]
fn your_words_also_leave_out_what_a_program_said_and_the_memory_tidies() {
    let db = world();
    assert_eq!(
        ids(left_out(&db, &cfg(""), Purpose::Words).unwrap()),
        ["hand", "night", "off", "private", "script", "tidy"]
    );
    assert_eq!(
        ids(left_out(&db, &cfg("[board]\nquiet = [\"app\"]\n"), Purpose::Words).unwrap()),
        ["app", "hand", "night", "off", "private", "script", "tidy"]
    );
}

#[test]
fn every_set_keeps_the_session_nothing_leaves_out() {
    let db = world();
    for purpose in [Purpose::Counts, Purpose::Words] {
        assert!(!left_out(&db, &cfg(""), purpose).unwrap().contains("kept"));
    }
}
