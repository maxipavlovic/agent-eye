use super::*;

#[test]
fn an_idea_row_knows_its_folder_from_the_load_and_a_session_row_asks_nothing() {
    let tmp = tempfile::tempdir().unwrap();
    let mut cfg = Config::with_claude_dir(&tmp.path().join("c"));
    cfg.folder_root = Some(tmp.path().to_path_buf());
    let db = Db::open_memory().unwrap();
    let folder = tmp.path().join("new").to_string_lossy().into_owned();
    for f in [Some(folder.as_str()), None] {
        ideas::add(
            &db,
            &ideas::NewIdea {
                title: "Try it",
                folder: f,
                ..ideas::NewIdea::default()
            },
        )
        .unwrap();
    }
    let idx = Index::load(&db, &cfg, 1_000).unwrap();
    let states: Vec<_> = idx.rows.iter().map(|r| r.folder_state.clone()).collect();
    assert!(states.contains(&Some(FolderState::Missing { creatable: true })));
    assert!(states.contains(&None), "an idea without a folder");
    std::fs::create_dir(tmp.path().join("new")).unwrap();
    let again = Index::load(&db, &cfg, 1_000).unwrap();
    assert!(again
        .rows
        .iter()
        .any(|r| r.folder_state == Some(FolderState::Exists)));
}

#[test]
fn the_picker_puts_a_quiet_session_where_the_board_does() {
    let db = Db::open_memory().unwrap();
    db.conn
        .execute(
            "INSERT INTO session(id, kind, prompt_count, last_activity_at, ai_status, origin)
                 VALUES('app1', 'interactive', 3, 900, 'needs_you', 'app')",
            [],
        )
        .unwrap();
    let column = |cfg: &Config| Index::load(&db, cfg, 1_000).unwrap().rows[0].column;
    let mut cfg = Config::default();
    assert_eq!(column(&cfg), Column::NeedsYou);
    cfg.board.quiet = vec!["app".into()];
    assert_eq!(column(&cfg), Column::Archive);
}

fn row(id: &str, title: &str, col: Column, last: i64) -> Row {
    Row {
        kind: Kind::Session,
        id: id.into(),
        title: title.into(),
        title_lc: title.to_lowercase(),
        notes_lc: String::new(),
        project: "p".into(),
        folder: Some("/tmp/p".into()),
        folder_state: None,
        column: col,
        last,
        hidden: false,
        sort: 0,
        session: None,
        idea: None,
        remind: None,
    }
}

#[test]
fn a_session_folder_with_control_characters_is_not_launched() {
    let db = Db::open_memory().unwrap();
    let tmp = tempfile::tempdir().unwrap();
    let paths = Paths {
        home: tmp.path().to_path_buf(),
    };
    let agents = Agents::from_vec(vec![std::sync::Arc::new(
        crate::agents::claude::Claude::new("/nonexistent".into()),
    )]);
    let mut r = row("abcd-1234", "t", Column::Paused, 1);
    r.session = Some(Session {
        id: "abcd-1234".into(),
        cwd: Some(tmp.path().join("a\nb").to_string_lossy().into_owned()),
        ..Default::default()
    });
    let err = prepare(
        &db,
        &paths,
        &agents,
        &Config::default(),
        &r,
        LaunchOpts::default(),
    )
    .unwrap_err();
    assert!(format!("{err}").contains("control characters"), "{err}");
}

const NOW: i64 = 100 * DAY;
const DAY: i64 = 24 * 3600 * 1000;

fn idx() -> Index {
    Index {
        rows: vec![
            row("a", "Catalog migration", Column::Paused, 10),
            row("b", "Billing fixes", Column::NeedsYou, 5),
            row("c", "Weekly report", Column::Running, 20),
            row("d", "Old thing", Column::Done, 30),
            row("e", "Archived chat", Column::Archive, 40),
            row("f", "Catalog sync", Column::Paused, 50),
        ],
    }
}

fn ids(i: &Index, v: Vec<usize>) -> Vec<String> {
    v.into_iter().map(|n| i.rows[n].id.clone()).collect()
}

/// A database whose sessions are the rows of `i`, `body` being each one's prompt text.
fn db_for(i: &Index, body: &[(&str, &str)]) -> Db {
    let db = Db::open_memory().unwrap();
    for r in i.rows.iter().filter(|r| r.kind == Kind::Session) {
        db.conn
            .execute(
                "INSERT INTO session(id,title,archived) VALUES(?1,?2,?3)",
                rusqlite::params![r.id, r.title, r.column == Column::Archive],
            )
            .unwrap();
        let text = body.iter().find(|(id, _)| *id == r.id).map_or("", |b| b.1);
        crate::db::fts_write(&db.conn, &r.id, text, "", true, 10_000, 10_000).unwrap();
    }
    db
}

fn ranked(i: &Index, db: &Db, q: &str, all: bool) -> Vec<String> {
    ids(i, search(db, i, q, all))
}

#[test]
fn empty_query_is_board_order() {
    let i = idx();
    let none = Scored::default();
    assert_eq!(ids(&i, i.rank("", false, &none)), ["b", "c", "f", "a", "d"]);
    assert_eq!(
        ids(&i, i.rank("  ", true, &none)),
        ["b", "c", "f", "a", "d", "e"]
    );
}

#[test]
fn title_hits_then_body_hits_then_fuzzy() {
    let i = idx();
    let db = db_for(&i, &[("d", "the catalog is large")]);
    // "d" matches by prompt text only, "a" and "f" by title; the title with all the words first
    assert_eq!(ranked(&i, &db, "catalog", false), ["f", "a", "d"]);
    // out-of-order words: the title with both comes first, half the words are enough for the rest
    assert_eq!(ranked(&i, &db, "migration cat", false), ["a", "f", "d"]);
    // fuzzy catches a subsequence the index cannot
    assert_eq!(ranked(&i, &db, "blng", false), ["b"]);
    assert_eq!(ranked(&i, &db, "bilfix", false), ["b"]);
    assert!(ranked(&i, &db, "zzzz", false).is_empty());
    assert!(ranked(&i, &db, "!!", false).is_empty());
}

#[test]
fn closest_title_then_newest_and_status_does_not_matter() {
    let i = Index {
        rows: vec![
            row("long", "catalog migration session search", Column::Done, 99),
            row("real", "Catalog Migration", Column::NeedsYou, 1),
            row("same1", "Catalog Migration", Column::Paused, 50),
            row("same2", "Catalog Migration", Column::Paused, 60),
        ],
    };
    let db = db_for(&i, &[]);
    assert_eq!(
        ranked(&i, &db, "catalog migration", false),
        ["same2", "same1", "real", "long"]
    );
}

#[test]
fn an_old_title_match_beats_a_fresh_body_match() {
    let i = Index {
        rows: vec![
            row("old", "Catalog", Column::Done, NOW - 300 * DAY),
            row("fresh", "Alpha", Column::NeedsYou, NOW),
        ],
    };
    let db = db_for(&i, &[("fresh", "catalog catalog catalog")]);
    assert_eq!(ranked(&i, &db, "catalog", false), ["old", "fresh"]);
}

#[test]
fn archived_last_and_hidden_filtered() {
    let mut i = idx();
    i.rows[2].hidden = true;
    let db = db_for(&i, &[]);
    assert!(!ranked(&i, &db, "weekly", false).contains(&"c".to_string()));
    assert_eq!(ranked(&i, &db, "weekly", true), ["c"]);
    // an archived session with a better title still ranks after the others
    i.rows[4].title = "Catalog".into();
    i.rows[4].title_lc = "catalog".into();
    i.rows[4].session = Some(Session {
        archived: true,
        ..Default::default()
    });
    let db = db_for(&i, &[]);
    let r = ranked(&i, &db, "catalog", false);
    assert_eq!(r, ["f", "a", "e"]);
}

#[test]
fn ideas_are_scored_like_sessions() {
    let mut i = idx();
    let mut idea = row("idea:1", "Catalog", Column::Ideas, 1);
    idea.kind = Kind::Idea;
    idea.notes_lc = "park the quokka".into();
    i.rows.push(idea);
    let db = db_for(&i, &[]);
    // the idea's title matches like a session's; notes count for less than a title
    assert_eq!(ranked(&i, &db, "catalog", false), ["idea:1", "f", "a"]);
    assert_eq!(ranked(&i, &db, "quokka", false), ["idea:1"]);
    assert_eq!(ranked(&i, &db, "catalog quokka", false)[0], "idea:1");
}

#[test]
fn keys_and_widgets() {
    assert_eq!(parse_key("ctrl-g").unwrap(), 'g');
    assert_eq!(parse_key("^R").unwrap(), 'r');
    assert_eq!(parse_key("\\C-t").unwrap(), 't');
    assert!(parse_key("f5").is_err());
    let z = init_script("zsh", "ctrl-g", "eye").unwrap();
    assert!(z.contains("bindkey '^G' _eye_pick"));
    assert!(z.contains("eye pick --print -- \"$BUFFER\""));
    assert!(z.contains("LBUFFER=\"$sel\""));
    let b = init_script("bash", "ctrl-o", "eye").unwrap();
    assert!(b.contains("bind -x '\"\\C-o\": _eye_pick'"));
    assert!(b.contains("READLINE_LINE=\"$sel\""));
    assert!(init_script("fish", "ctrl-g", "eye").is_err());
    let a = init_script("zsh", "ctrl-g", "agent-eye").unwrap();
    assert!(a.contains("command agent-eye pick --print") && !a.contains("command eye"));
    assert_eq!(rc_line("zsh", "eye"), "eval \"$(eye init zsh)\"");
}

#[test]
fn home_folder_is_tilde() {
    let h = std::env::var("HOME").unwrap();
    assert_eq!(project_of(&h), "~");
    assert_eq!(project_of(&format!("{h}/code/webapp")), "webapp");
}

#[test]
fn ages() {
    assert_eq!(short_age(1_000_000, 1_000_000), "now");
    assert_eq!(short_age(10_000_000, 10_000_000 - 3 * 3_600_000), "3h");
    assert_eq!(short_age(10_000_000_000, 0), "3mo");
}

#[test]
fn short_age_names_each_unit_at_its_boundary() {
    let now = 1_000_000_000_000;
    for (age_ms, said) in [
        (0, "now"),
        (59_999, "now"),
        (60_000, "1m"),
        (3_599_999, "59m"),
        (3_600_000, "1h"),
        (86_399_999, "23h"),
        (86_400_000, "1d"),
        (5_183_999_000, "59d"),
        (5_184_000_000, "2mo"),
        (34_560_000_000, "13mo"),
        (-5_000, "now"),
        (-86_400_000, "now"),
    ] {
        assert_eq!(short_age(now, now - age_ms), said, "{age_ms} ms");
    }
}
