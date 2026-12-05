use super::*;
use crate::agents::Asked;
use crate::asked::store::record;
use crate::decisions::items::{Kind, Status};
use crate::util::DAY_MS;
use std::path::Path;

pub(super) const NOW: i64 = 1795003200000; // noon UTC on 18 Nov 2026, so the same day in nearly every zone

pub(super) fn cfg() -> Config {
    Config::parse("").unwrap()
}

/// A session of the agent in `cwd`, titled `title`.
pub(super) fn session(db: &Db, id: &str, cwd: &str, title: &str, origin: &str) {
    db.conn
        .execute(
            "INSERT INTO session(id, agent, cwd, repo_root, title, origin, last_activity_at, archived)
             VALUES(?1,'claude',?2,NULL,?3,?4,?5,0)",
            rusqlite::params![id, cwd, title, origin, NOW],
        )
        .unwrap();
}

pub(super) fn question(
    key: &str,
    text: &str,
    status: AskedStatus,
    answer: &[&str],
    days_ago: i64,
) -> Asked {
    let at = NOW - days_ago * DAY_MS;
    Asked {
        key: key.into(),
        ts: at - 1_000,
        answered_at: (status != AskedStatus::Open).then_some(at),
        question: text.into(),
        header: String::new(),
        answers: answer.iter().map(|a| a.to_string()).collect(),
        note: None,
        status,
    }
}

pub(super) fn log(db: &Db, opts: Options, cwd: &str) -> Log {
    build(db, &cfg(), &opts, Some(Path::new(cwd)), NOW).unwrap()
}

pub(super) fn opts(words: &[&str]) -> Options {
    Options {
        words: words.iter().map(|w| w.to_string()).collect(),
        limit: 30,
        ..Options::default()
    }
}

/// Two projects: alpha has a login rework with two picks, a question nobody answered and one turned
/// down; beta has one pick.
pub(super) fn world() -> Db {
    let db = Db::open_memory().unwrap();
    session(
        &db,
        "aaaaaaaa-1111",
        "/work/alpha",
        "login rework",
        "terminal",
    );
    session(
        &db,
        "bbbbbbbb-2222",
        "/work/beta",
        "billing spike",
        "terminal",
    );
    let alpha = [
        question(
            "t1:0",
            "Where do tokens live?",
            AskedStatus::Answered,
            &["OS keychain"],
            1,
        ),
        question(
            "t2:0",
            "Drop the password fallback?",
            AskedStatus::Answered,
            &["Yes"],
            2,
        ),
        question(
            "t3:0",
            "Who rotates the signing key?",
            AskedStatus::Open,
            &[],
            1,
        ),
        question("t4:0", "Rename the module?", AskedStatus::Declined, &[], 3),
    ];
    record(&db.conn, "aaaaaaaa-1111", &alpha, true).unwrap();
    let beta = [question(
        "t5:0",
        "Which tokens does billing meter?",
        AskedStatus::Answered,
        &["Input and output"],
        5,
    )];
    record(&db.conn, "bbbbbbbb-2222", &beta, true).unwrap();
    db
}

#[test]
fn with_no_words_the_log_is_the_project_of_the_folder_newest_first_with_the_open_ones_last() {
    let db = world();
    let l = log(&db, opts(&[]), "/work/alpha");
    assert_eq!(l.header, "alpha · 2 decisions, 1 open question");
    let lines = l.lines();
    assert_eq!(lines.len(), 4, "{lines:#?}");
    // the same column starts the text of a decision and of an open question
    assert!(
        lines[1].starts_with(" 17 Nov  picked     Where do tokens live? → OS keychain"),
        "{}",
        lines[1]
    );
    assert!(
        lines[2].starts_with(" 16 Nov  picked     Drop the password fallback? → Yes"),
        "{}",
        lines[2]
    );
    assert!(
        lines[3].starts_with(" open as of 17 Nov: Who rotates the signing key?"),
        "{}",
        lines[3]
    );
    assert_eq!(
        lines[1].find("Where"),
        lines[3].find("Who"),
        "the texts line up: {lines:#?}"
    );
    // each line ends with the session's title and the start of its id
    assert!(
        lines[1].ends_with("\"login rework\" · aaaaaaaa"),
        "{}",
        lines[1]
    );
    // a question you turned down is no decision
    assert!(!lines.join("\n").contains("Rename"));
}

#[test]
fn words_search_every_project_and_a_project_narrows_them() {
    let db = world();
    let l = log(&db, opts(&["tokens"]), "/work/alpha");
    assert_eq!(
        l.header,
        "matching \"tokens\" · 2 decisions, 0 open questions"
    );
    let from: Vec<&str> = l.items.iter().map(|i| i.from.project.as_str()).collect();
    assert_eq!(from, ["alpha", "beta"]);
    // an answer's words count, and so does a word of the question
    assert_eq!(log(&db, opts(&["keychain"]), "/work/beta").items.len(), 1);
    let narrowed = log(
        &db,
        Options {
            project: Some("BETA".into()),
            ..opts(&["tokens"])
        },
        "/work/alpha",
    );
    assert_eq!(
        narrowed.header,
        "BETA matching \"tokens\" · 1 decision, 0 open questions"
    );
    assert_eq!(narrowed.items.len(), 1);
    // a project by name alone, from any folder
    let named = log(
        &db,
        Options {
            project: Some("beta".into()),
            ..opts(&[])
        },
        "/work/alpha",
    );
    assert_eq!(named.header, "beta · 1 decision, 0 open questions");
    // at least half of the words must match, as in `eye find`
    assert_eq!(log(&db, opts(&["tokens", "keychain"]), "/").items.len(), 2);
    assert_eq!(log(&db, opts(&["zzzz", "yyyy"]), "/").items.len(), 0);
}

#[test]
fn open_lists_only_the_questions_that_got_no_answer_and_says_as_of() {
    let db = world();
    let l = log(
        &db,
        Options {
            open: true,
            ..opts(&[])
        },
        "/work/alpha",
    );
    assert_eq!(l.header, "alpha · 1 open question");
    assert_eq!(l.items.len(), 1);
    assert!(
        l.items[0].line.contains("open as of 17 Nov"),
        "{}",
        l.items[0].line
    );
}

#[test]
fn the_json_carries_the_lines_the_command_prints() {
    let db = world();
    let l = log(&db, opts(&[]), "/work/alpha");
    let v = l.to_json();
    assert_eq!(v["header"], l.header.as_str());
    let printed = l.lines();
    for (i, item) in v["items"].as_array().unwrap().iter().enumerate() {
        assert_eq!(item["line"], printed[i + 1].as_str());
    }
    let first = &v["items"][0];
    assert_eq!(first["status"], "picked");
    assert_eq!(first["question"], "Where do tokens live?");
    assert_eq!(first["answer"], "OS keychain");
    assert_eq!(first["session"]["short_id"], "aaaaaaaa");
    assert_eq!(first["session"]["project"], "alpha");
    assert_eq!(
        (v["decisions"].as_i64(), v["open"].as_i64()),
        (Some(2), Some(1))
    );
    // an open question has no answer
    assert!(v["items"][2]["answer"].is_null());
}

#[test]
fn a_limit_cuts_the_list_and_says_how_many_are_left() {
    let db = world();
    let l = log(
        &db,
        Options {
            limit: 1,
            ..opts(&[])
        },
        "/work/alpha",
    );
    assert_eq!(l.items.len(), 1);
    assert_eq!((l.decisions, l.open, l.more), (2, 1, 2));
    assert_eq!(l.lines().last().unwrap(), "… and 2 more (--limit)");
}

#[test]
fn what_is_hidden_archived_or_a_programs_is_left_out_and_all_brings_back_the_first_two() {
    let db = world();
    db.conn
        .execute("UPDATE session SET hidden=1 WHERE id='bbbbbbbb-2222'", [])
        .unwrap();
    assert_eq!(log(&db, opts(&["tokens"]), "/").items.len(), 1);
    assert_eq!(
        log(
            &db,
            Options {
                all: true,
                ..opts(&["tokens"])
            },
            "/"
        )
        .items
        .len(),
        2
    );
    db.conn
        .execute("UPDATE session SET archived=1 WHERE id='aaaaaaaa-1111'", [])
        .unwrap();
    assert_eq!(log(&db, opts(&["tokens"]), "/").items.len(), 0);
    assert_eq!(
        log(
            &db,
            Options {
                all: true,
                ..opts(&["tokens"])
            },
            "/"
        )
        .items
        .len(),
        2
    );
    // a script's, an app's (when `[board] quiet` says so) and the night shift's questions are not yours
    for origin in ["headless", "night"] {
        db.conn
            .execute("UPDATE session SET origin=?1", [origin])
            .unwrap();
        let l = log(
            &db,
            Options {
                all: true,
                ..opts(&["tokens"])
            },
            "/",
        );
        assert!(l.items.is_empty(), "{origin}");
    }
    db.conn
        .execute("UPDATE session SET origin='app'", [])
        .unwrap();
    assert_eq!(
        log(
            &db,
            Options {
                all: true,
                ..opts(&["tokens"])
            },
            "/"
        )
        .items
        .len(),
        2
    );
    let quiet = Config::parse("[board]\nquiet = [\"app\"]\n").unwrap();
    let hidden = build(
        &db,
        &quiet,
        &Options {
            all: true,
            ..opts(&["tokens"])
        },
        None,
        NOW,
    )
    .unwrap();
    assert!(hidden.items.is_empty());
}

#[test]
fn nothing_to_list_says_so_and_a_folder_with_no_project_looks_everywhere() {
    let db = world();
    let l = log(&db, opts(&[]), "/work/gamma");
    assert_eq!(l.header, "gamma · 0 decisions, 0 open questions");
    assert!(l
        .lines()
        .last()
        .unwrap()
        .starts_with("Nothing logged here yet."));
    let l = log(&db, opts(&["zzzz"]), "/work/alpha");
    assert_eq!(l.lines().last().unwrap(), "Nothing matches.");
    // no folder to go by
    let l = build(&db, &cfg(), &opts(&[]), None, NOW).unwrap();
    assert_eq!(l.header, "all projects · 3 decisions, 1 open question");
    // words with nothing to search for
    assert!(build(&db, &cfg(), &opts(&["..", "?"]), None, NOW).is_err());
}

#[test]
fn a_note_is_part_of_what_the_line_says_and_the_text_is_cut_to_a_column() {
    let db = world();
    let mut a = question(
        "n1:0",
        &"Long question? ".repeat(10),
        AskedStatus::Answered,
        &["Yes"],
        0,
    );
    a.note = Some("because of the audit".into());
    record(&db.conn, "bbbbbbbb-2222", &[a], false).unwrap();
    let l = log(&db, opts(&["audit"]), "/");
    assert_eq!(l.items.len(), 1);
    assert!(l.items[0]
        .text
        .ends_with("→ Yes (note: because of the audit)"));
    assert!(l.items[0].line.contains('…'), "{}", l.items[0].line);
    assert_eq!(l.items[0].note.as_deref(), Some("because of the audit"));
}

#[test]
fn a_session_with_no_folder_belongs_to_other_and_is_in_every_search() {
    let db = world();
    db.conn
        .execute(
            "INSERT INTO session(id, agent, title, origin, last_activity_at, archived)
             VALUES('cccccccc-3333','claude','loose chat','terminal',?1,0)",
            [NOW],
        )
        .unwrap();
    let asked = [question(
        "t9:0",
        "Pick a colour?",
        AskedStatus::Answered,
        &["Blue"],
        0,
    )];
    record(&db.conn, "cccccccc-3333", &asked, true).unwrap();
    let l = log(&db, opts(&["colour"]), "/work/alpha");
    assert_eq!(l.items.len(), 1);
    assert_eq!(l.items[0].from.project, "other");
}

/// What the nightly pass found in the two sessions: alpha has a decision made, one left for later,
/// one turned down, a reversed one (only its final state counts) and two questions, one still
/// open; beta has one decision.
pub(super) fn found() -> Db {
    use items::{put, Item};
    let db = world();
    let at = |days: i64| NOW - days * DAY_MS;
    let item = |kind, key: &str, text: &str, status, quote: &str, days: i64| Item {
        kind,
        key: key.into(),
        text: text.into(),
        quote: quote.into(),
        status,
        at: at(days),
    };
    let alpha = [
        item(
            Kind::Decision,
            "d1",
            "No password fallback",
            Status::Accepted,
            "drop the fallback",
            1,
        ),
        item(
            Kind::Decision,
            "d2",
            "Single sign-on for teams",
            Status::Deferred,
            "later, after launch",
            4,
        ),
        item(
            Kind::Decision,
            "d3",
            "Make params required",
            Status::Rejected,
            "no, keep them optional",
            6,
        ),
        item(
            Kind::Decision,
            "d3~1",
            "Make params required",
            Status::Superseded,
            "make them required",
            8,
        ),
        item(
            Kind::Question,
            "q1",
            "Who owns the rotation schedule?",
            Status::Open,
            "who rotates it",
            1,
        ),
        item(
            Kind::Question,
            "q2",
            "Rename the module?",
            Status::Resolved,
            "rename it?",
            5,
        ),
    ];
    put(&db.conn, "aaaaaaaa-1111", &alpha).unwrap();
    let beta = [item(
        Kind::Decision,
        "d1",
        "Count cached tokens as input",
        Status::Accepted,
        "cached",
        9,
    )];
    put(&db.conn, "bbbbbbbb-2222", &beta).unwrap();
    db
}

#[test]
fn what_the_pass_found_is_in_the_log_with_its_status_beside_the_picks() {
    let db = found();
    let l = log(&db, opts(&[]), "/work/alpha");
    // 2 picks and 3 decisions that stand; the reversed one shows only its final state
    assert_eq!(l.header, "alpha · 5 decisions, 2 open questions");
    let lines = l.lines();
    let texts: Vec<&str> = lines[1..].iter().map(|s| s.as_str()).collect();
    assert_eq!(texts.len(), 7, "{lines:#?}");
    let line_of = |words: &str| {
        texts
            .iter()
            .find(|t| t.contains(words))
            .unwrap()
            .to_string()
    };
    // the date, then the status, then the words; the questions come last, "open as of" (the text
    // column is as far right as "open as of 17 Nov: " needs)
    for (words, start) in [
        ("No password fallback", " 17 Nov  accepted "),
        ("Where do tokens live?", " 17 Nov  picked "),
        ("Make params required", " 12 Nov  rejected "),
        ("Single sign-on", " 14 Nov  deferred "),
        ("Who owns the rotation", " open as of 17 Nov: "),
    ] {
        assert!(line_of(words).starts_with(start), "{words}: {lines:#?}");
    }
    assert!(
        texts[5..].iter().all(|t| t.contains("open as of")),
        "{lines:#?}"
    );
    // settled and earlier states are not there
    assert!(!lines.join("\n").contains("Rename the module?"));
    assert_eq!(
        l.items
            .iter()
            .filter(|i| i.text == "Make params required")
            .count(),
        1
    );
    // the same column starts every text
    let starts: Vec<usize> = l
        .items
        .iter()
        .map(|i| i.line.find(&i.text[..8.min(i.text.len())]).unwrap())
        .collect();
    assert!(
        starts.windows(2).all(|w| w[0] == w[1]),
        "{starts:?} {lines:#?}"
    );
}

#[test]
fn what_the_pass_found_comes_with_its_source_and_the_words_it_rests_on_in_the_json() {
    let db = found();
    let l = log(&db, opts(&[]), "/work/alpha");
    let v = l.to_json();
    let find = |text: &str| {
        v["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|i| i["text"] == text)
            .unwrap()
            .clone()
    };
    let d = find("No password fallback");
    assert_eq!(
        (
            d["status"].as_str(),
            d["source"].as_str(),
            d["quote"].as_str()
        ),
        (Some("accepted"), Some("read"), Some("drop the fallback"))
    );
    assert_eq!(d["session"]["title"], "login rework");
    assert!(d["answer"].is_null());
    let q = find("Who owns the rotation schedule?");
    assert_eq!(
        (q["status"].as_str(), q["source"].as_str()),
        (Some("open"), Some("read"))
    );
    // a pick is from the agent's own question and has no quote
    let p = find("Where do tokens live? → OS keychain");
    assert_eq!(
        (p["source"].as_str(), p["quote"].is_null()),
        (Some("asked"), true)
    );
    let printed = l.lines();
    for (i, item) in v["items"].as_array().unwrap().iter().enumerate() {
        assert_eq!(item["line"], printed[i + 1].as_str());
    }
}

#[test]
fn open_lists_the_questions_of_both_sources_and_words_look_in_the_quotes() {
    let db = found();
    let open = log(
        &db,
        Options {
            open: true,
            ..opts(&[])
        },
        "/work/alpha",
    );
    assert_eq!(open.header, "alpha · 2 open questions");
    let sources: Vec<&str> = open.items.iter().map(|i| i.source).collect();
    assert_eq!(sources.iter().filter(|s| **s == "read").count(), 1);
    assert_eq!(sources.iter().filter(|s| **s == "asked").count(), 1);
    // a word that is only in the words a decision rests on finds it
    let by_quote = log(&db, opts(&["launch"]), "/");
    assert_eq!(by_quote.items.len(), 1);
    assert!(by_quote.items[0].text.contains("Single sign-on"));
    // a decision in another project is found by its words, and `--project` keeps to one
    let cached = log(&db, opts(&["cached"]), "/");
    assert_eq!(cached.items[0].from.project, "beta");
    assert_eq!(
        log(
            &db,
            Options {
                project: Some("alpha".into()),
                ..opts(&["cached"])
            },
            "/"
        )
        .items
        .len(),
        0
    );
}

#[test]
fn a_question_the_agent_asked_and_the_pass_found_open_is_listed_once() {
    let db = found();
    let open = |db: &Db| {
        log(
            db,
            Options {
                open: true,
                ..opts(&[])
            },
            "/work/alpha",
        )
    };
    let before = open(&db);
    let asked: Vec<&str> = before
        .items
        .iter()
        .filter(|i| i.source == "asked")
        .map(|i| i.question.as_str())
        .collect();
    assert_eq!(asked.len(), 1);
    // the pass lists the same question as open, in its own words and quoting the agent's
    let same = items::Item {
        kind: Kind::Question,
        key: "q9".into(),
        text: "Which one first?".into(),
        quote: format!("{} (A, B)", asked[0]),
        status: Status::Open,
        at: NOW,
    };
    items::put(&db.conn, "aaaaaaaa-1111", &[same]).unwrap();
    let after = open(&db);
    assert_eq!(after.items.len(), before.items.len(), "{:?}", after.lines());
    assert_eq!(after.open, before.open);
    // a question of the pass that is not the agent's stays
    let own = items::Item {
        kind: Kind::Question,
        key: "q10".into(),
        text: "Who owns the rollout?".into(),
        quote: "who owns the rollout".into(),
        status: Status::Open,
        at: NOW,
    };
    items::put(&db.conn, "aaaaaaaa-1111", &[own]).unwrap();
    assert_eq!(open(&db).items.len(), before.items.len() + 1);
}

#[test]
fn what_the_pass_found_in_a_hidden_archived_or_programs_session_is_left_out_like_the_picks() {
    let db = found();
    db.conn
        .execute("UPDATE session SET hidden=1 WHERE id='bbbbbbbb-2222'", [])
        .unwrap();
    assert!(log(&db, opts(&["cached"]), "/").items.is_empty());
    assert_eq!(
        log(
            &db,
            Options {
                all: true,
                ..opts(&["cached"])
            },
            "/"
        )
        .items
        .len(),
        1
    );
    db.conn
        .execute("UPDATE session SET origin='night'", [])
        .unwrap();
    assert!(log(
        &db,
        Options {
            all: true,
            ..opts(&["fallback"])
        },
        "/"
    )
    .items
    .is_empty());
    // and the items of a session that is not there (forgotten) are not listed
    db.conn.execute("DELETE FROM session", []).unwrap();
    assert!(log(
        &db,
        Options {
            all: true,
            ..opts(&["fallback"])
        },
        "/"
    )
    .items
    .is_empty());
}
