//! Sessions eye leaves out (an excluded folder, a temp folder, a folder excluded after it was
//! indexed) and runs that are not the user's (headless): every pass that reads sessions, the
//! scan, the back-fill, the corrections pass and the summaries, leaves them alone. The tables are
//! found from the schema, so a table added later is swept too.

#[allow(dead_code)]
#[path = "support/world.rs"]
mod world;

use agent_eye::archive::archive_all;
use agent_eye::backup::{self, Reason};
use agent_eye::config::Config;
use agent_eye::daemon::quiet_sessions;
use agent_eye::db::Db;
use agent_eye::pack;
use agent_eye::paths::Paths;
use agent_eye::scan::scan;
use agent_eye::summarize::{summarize, Options};
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

const WORK: &str = "/work/p";
const SECRET: &str = "/work/secret";
const LATER: &str = "/work/later";
const SCRATCH: &str = "/tmp/scratch-filters";

/// A stand-in agent: it writes what it was asked to a log and answers nothing useful.
const STUB: &str = r#"for last; do :; done
printf '%s\n' "$last" >> "$(dirname "$0")/calls.log"
echo '{"structured_output":{"decisions":[],"open_questions":[]}}'"#;

fn id(n: u32) -> String {
    format!("aaaaaaaa-0000-4000-8000-{n:012}")
}

fn session(claude: &Path, n: u32, cwd: &str, entrypoint: &str, marker: &str) {
    let dir = claude.join(format!("projects/{}", cwd.replace('/', "-")));
    std::fs::create_dir_all(&dir).unwrap();
    let line = |role: &str, minute: u32, content: &str| {
        format!(
            r#"{{"type":"{role}","sessionId":"{}","cwd":"{cwd}","entrypoint":"{entrypoint}","timestamp":"2026-11-01T10:{minute:02}:00.000Z","message":{{"role":"{role}","content":{content}}}}}"#,
            id(n)
        )
    };
    // a multiple-choice question and the pick, in the shapes of a real transcript
    let question = format!(
        r#"{{"question":"Which {marker}?","header":"Pick","multiSelect":false,"options":[{{"label":"This","description":"one"}}]}}"#
    );
    let call = format!(
        r#"[{{"type":"tool_use","id":"toolu_{n}","name":"AskUserQuestion","input":{{"questions":[{question}]}}}}]"#
    );
    let picked = format!(
        r#"{{"type":"user","sessionId":"{}","cwd":"{cwd}","entrypoint":"{entrypoint}","timestamp":"2026-11-01T10:07:00.000Z","message":{{"role":"user","content":[{{"type":"tool_result","tool_use_id":"toolu_{n}","content":"answered"}}]}},"toolUseResult":{{"questions":[{question}],"answers":{{"Which {marker}?":"This"}}}}}}"#,
        id(n)
    );
    let text = [
        line("user", 0, &format!(r#""fix the {marker}""#)),
        line("assistant", 1, r#"[{"type":"text","text":"done"}]"#),
        line("user", 2, &format!(r#""no, that is wrong, {marker}""#)),
        line("assistant", 3, r#"[{"type":"text","text":"sorry"}]"#),
        line(
            "assistant",
            4,
            r#"[{"type":"tool_use","id":"t1","name":"Bash","input":{"command":"ls && git status"}}]"#,
        ),
        line(
            "user",
            5,
            r#"[{"type":"tool_result","tool_use_id":"t1","content":"ok"}]"#,
        ),
        line("assistant", 6, &call),
        picked,
    ]
    .join("\n");
    std::fs::write(dir.join(format!("{}.jsonl", id(n))), text + "\n").unwrap();
}

/// Rows per table (found from the schema) for the sessions in `ids`, the session table included.
fn rows(db: &Db, ids: &[u32]) -> Vec<(String, i64)> {
    let tables: Vec<String> = db
        .conn
        .prepare("SELECT name FROM sqlite_master WHERE type='table' AND name NOT LIKE 'sqlite_%'")
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap();
    let mut out = vec![];
    for t in tables {
        let col = match t.as_str() {
            "session" => "id",
            _ if db
                .conn
                .prepare("SELECT 1 FROM pragma_table_info(?1) WHERE name='session_id'")
                .unwrap()
                .exists([&t])
                .unwrap() =>
            {
                "session_id"
            }
            _ => continue,
        };
        // the back-fills' note that they have been to a session: it is how an excluded one is not asked for again
        if matches!(t.as_str(), "turn_state" | "worked_state" | "tool_state") {
            continue;
        }
        for n in ids {
            let count: i64 = db
                .conn
                .query_row(
                    &format!("SELECT count(*) FROM \"{t}\" WHERE {col}=?1"),
                    [id(*n)],
                    |r| r.get(0),
                )
                .unwrap();
            out.push((format!("{t} {n}"), count));
        }
    }
    out
}

#[test]
fn left_out_sessions_gain_no_rows_in_any_table_from_any_pass() {
    let tmp = tempfile::tempdir().unwrap();
    let claude = tmp.path().join("claude");
    let bin = tmp.path().join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    std::fs::write(bin.join("claude"), format!("#!/bin/sh\n{STUB}\n")).unwrap();
    std::fs::set_permissions(bin.join("claude"), std::fs::Permissions::from_mode(0o755)).unwrap();
    std::env::set_var("EYE_CLAUDE_BIN", bin.join("claude"));
    let paths = Paths {
        home: tmp.path().join("eye"),
    };
    paths.ensure_home().unwrap();
    let mut cfg = Config::parse("[agents]\nenabled = [\"claude\"]\n").unwrap();
    cfg.override_agent_dir("claude", claude.clone());
    cfg.exclude.paths = vec![SECRET.into()];
    let mut db = Db::open(&paths.db_path()).unwrap();

    // 1 is the user's own; 2 and 3 are never indexed; 4 is indexed and excluded later; 5 is headless
    session(&claude, 1, WORK, "cli", "mark-own");
    session(&claude, 2, SECRET, "cli", "mark-excluded");
    session(&claude, 3, SCRATCH, "cli", "mark-temp");
    session(&claude, 4, LATER, "cli", "mark-later");
    session(&claude, 5, WORK, "sdk-cli", "mark-headless");
    scan(&mut db, &cfg, false).unwrap();
    assert!(rows(&db, &[1]).iter().any(|(_, n)| *n > 0));
    assert_eq!(rows(&db, &[2, 3]).iter().map(|r| r.1).sum::<i64>(), 0);
    cfg.exclude.paths.push(LATER.into());

    // the clock's other writers: the pass first, then the summaries; each is asked only about
    // sessions it may read
    let log = |n: &str| std::fs::read_to_string(bin.join("calls.log")).is_ok_and(|t| t.contains(n));
    for table in [
        "turn",
        "turn_state",
        "worked_hour",
        "worked_state",
        "tool_day",
        "program_day",
        "tool_state",
    ] {
        db.conn
            .execute(&format!("DELETE FROM {table}"), [])
            .unwrap();
    }
    // the questions the user was asked: the back-fill meets session 4 after its folder was excluded
    db.conn
        .execute("DELETE FROM stream WHERE kind='asked'", [])
        .unwrap();
    db.conn
        .execute("DELETE FROM meta WHERE key LIKE 'asked_seen:%'", [])
        .unwrap();
    let before = rows(&db, &[2, 3, 4]);
    agent_eye::turns::backfill::run_all(&mut db, &paths, &cfg).unwrap();
    agent_eye::worked::backfill::run_all(&mut db, &paths, &cfg).unwrap();
    agent_eye::tools::backfill::run_all(&mut db, &paths, &cfg).unwrap();
    agent_eye::asked::backfill::run_all(&mut db, &paths, &cfg).unwrap();
    scan(&mut db, &cfg, true).unwrap();
    agent_eye::tools::backfill::run_all(&mut db, &paths, &cfg).unwrap();
    agent_eye::asked::backfill::run_all(&mut db, &paths, &cfg).unwrap();
    let agents = agent_eye::agents::enabled(&cfg);
    agent_eye::clock::pass::run(&db, &paths, &cfg, &agents, 1_793_600_000_000, &mut |_| {})
        .unwrap();
    for gone in ["mark-excluded", "mark-temp", "mark-later", "mark-headless"] {
        assert!(!log(gone), "the pass was asked about {gone}");
    }
    // the decisions pass reads whole conversations, with a pair that passed its check: it reads the
    // user's own session and none of the others
    cfg.summary.model = "sonnet".into();
    db.conn.execute("DELETE FROM decision_state", []).unwrap();
    let read =
        agent_eye::decisions::pass::run(&db, &paths, &cfg, &agents, 1_793_600_000_000, &mut |_| {})
            .unwrap();
    assert_eq!(read.read, 1, "{read:?}");
    for gone in ["mark-excluded", "mark-temp", "mark-later", "mark-headless"] {
        assert!(!log(gone), "the decisions pass was asked about {gone}");
    }
    let marked: Vec<String> = db
        .conn
        .prepare("SELECT session_id FROM decision_state")
        .unwrap()
        .query_map([], |r| r.get(0))
        .unwrap()
        .collect::<rusqlite::Result<_>>()
        .unwrap();
    // what is left out has no marker and no item: the table sweep below holds every table to that
    assert_eq!(marked, [id(1)]);
    summarize(
        &db,
        &paths,
        &cfg,
        &Options {
            ids: vec![],
            all: true,
            dry_run: false,
            max: None,
            force: true,
            print_excerpt: false,
        },
    )
    .unwrap();
    // the stand-in is on the path, and was asked about the user's own session
    assert!(log("mark-own"));
    for gone in ["mark-excluded", "mark-temp", "mark-later"] {
        assert!(!log(gone), "the summaries were asked about {gone}");
    }
    assert_eq!(rows(&db, &[2, 3, 4]), before);
    // the user's own session got its tool calls from the back-fill; the excluded ones got none
    let calls = |n: u32| -> i64 {
        db.conn
            .query_row(
                "SELECT COALESCE(sum(calls),0) FROM tool_day WHERE session_id=?1",
                [id(n)],
                |r| r.get(0),
            )
            .unwrap()
    };
    assert_eq!(
        (calls(1), calls(2), calls(3), calls(4)),
        (2, 0, 0, 0),
        "tool calls of the user's own session (the shell call and the question), and of those left out"
    );
    // the user's own session has its question, and the headless run keeps its own for the record
    let asked = |n: u32| -> i64 {
        db.conn
            .query_row(
                "SELECT count(*) FROM stream WHERE kind='asked' AND session_id=?1",
                [id(n)],
                |r| r.get(0),
            )
            .unwrap()
    };
    assert_eq!((asked(1), asked(2), asked(3), asked(4)), (1, 0, 0, 0));
    // the reports leave them out too, whatever rows they hold (`R2 #9` of the v0.6 review: the
    // tables are swept above, the reports were not): 4 was excluded after it was indexed and is
    // given 99 calls, and a quiet headless run is left out of the counts
    db.conn
        .execute(
            "INSERT INTO tool_day(session_id, day, agent, tool, sub, calls) VALUES(?1,'2026-11-01','claude','Bash',0,99)",
            [id(4)],
        )
        .unwrap();
    let now = 1_793_600_000_000;
    let counted = |cfg: &Config| {
        agent_eye::tools::report::build(&db, cfg, 3650, now, &|_| 0)
            .unwrap()
            .totals
            .counts
            .calls
    };
    assert_eq!(
        counted(&cfg),
        calls(1) + calls(5),
        "the excluded folder's rows"
    );
    cfg.board.quiet = vec!["headless".into()];
    assert_eq!(counted(&cfg), calls(1), "a quiet origin's rows");
    // headless: read for the record, never judged
    let judged: i64 = db
        .conn
        .query_row(
            "SELECT count(*) FROM correction WHERE session_id=?1",
            [id(5)],
            |r| r.get(0),
        )
        .unwrap();
    assert_eq!(judged, 0);
    std::env::remove_var("EYE_CLAUDE_BIN");
}

/// A folder excluded after its sessions were indexed: from then on its transcript is not copied
/// into the archive, left to the mirror, or put in a pack.
#[test]
fn a_folder_excluded_after_indexing_is_not_archived_mirrored_or_packed() {
    let tmp = tempfile::tempdir().unwrap();
    let claude = tmp.path().join("claude");
    let paths = Paths {
        home: tmp.path().join("eye"),
    };
    paths.ensure_home().unwrap();
    let mut cfg = Config::parse("[agents]\nenabled = [\"claude\"]\n").unwrap();
    cfg.override_agent_dir("claude", claude.clone());
    let mirror = tmp.path().join("disk");
    std::fs::create_dir_all(&mirror).unwrap();
    cfg.backup.mirror = mirror.to_string_lossy().into_owned();
    cfg.backup.mirror_archive = true;
    let mut db = Db::open(&paths.db_path()).unwrap();
    let agents = agent_eye::agents::enabled(&cfg);

    // 1 stays; 4 is archived, and then its folder is excluded
    session(&claude, 1, WORK, "cli", "mark-own");
    session(&claude, 4, LATER, "cli", "mark-later");
    scan(&mut db, &cfg, false).unwrap();
    archive_all(&db, &paths, &agents, &cfg).unwrap();
    let copy = |n: u32| {
        let s = db.session_by_id(&id(n)).unwrap().unwrap();
        std::path::PathBuf::from(s.archive_path.unwrap())
    };
    let (own, later) = (copy(1), copy(4));
    let held = std::fs::read(&later).unwrap();
    cfg.exclude.paths.push(LATER.into());

    // both transcripts grow
    for n in [1, 4] {
        let file = claude.join(format!(
            "projects/{}/{}.jsonl",
            if n == 1 { WORK } else { LATER }.replace('/', "-"),
            id(n)
        ));
        let mut text = std::fs::read_to_string(&file).unwrap();
        text += &format!(
            r#"{{"type":"user","sessionId":"{}","cwd":"{}","timestamp":"2026-11-01T10:09:00.000Z","message":{{"role":"user","content":"and more"}}}}"#,
            id(n),
            if n == 1 { WORK } else { LATER }
        );
        std::fs::write(file, text + "\n").unwrap();
    }

    // the pack: a copy of what changed, and the archive, for the session that is not left out
    let out = tmp.path().join("a.eyepack");
    let done = pack::export(&db, &paths, &agents, &cfg, &out).unwrap();
    assert_eq!(
        done.counts.archive_files, 1,
        "only session 1's archive copy"
    );
    assert_eq!(
        done.counts.live_files, 1,
        "only session 1's changed transcript"
    );

    // the mirror
    backup::take(&db.conn, &paths, &cfg, &Reason::Manual).unwrap();
    let mirrored = |p: &std::path::Path| {
        mirror
            .join("archive")
            .join(p.strip_prefix(paths.home.join("archive")).unwrap())
    };
    assert!(mirrored(&own).exists());
    assert!(!mirrored(&later).exists());

    // the worker round's list, and the archive pass
    let now = 1_800_000_000_000;
    let quiet: Vec<String> = quiet_sessions(&db, &cfg, now)
        .unwrap()
        .into_iter()
        .map(|r| r.0)
        .collect();
    assert!(
        quiet.contains(&id(1)) && !quiet.contains(&id(4)),
        "{quiet:?}"
    );
    let archived: Vec<String> = archive_all(&db, &paths, &agents, &cfg)
        .unwrap()
        .into_iter()
        .map(|r| r.0)
        .collect();
    assert_eq!(archived, [id(1)]);
    assert_eq!(
        std::fs::read(&later).unwrap(),
        held,
        "its copy is not touched"
    );
}

#[test]
fn archive_all_on_the_command_line_leaves_out_a_folder_excluded_since() {
    let tmp = tempfile::tempdir().unwrap();
    let claude = tmp.path().join("claude");
    session(&claude, 1, WORK, "cli", "mark-own");
    session(&claude, 4, LATER, "cli", "mark-later");
    let eye = |args: &[&str]| {
        let out = world::eye_command()
            .env("HOME", tmp.path())
            .env("EYE_HOME", tmp.path().join("eye"))
            .env("EYE_CLAUDE_DIR", &claude)
            .args(args)
            .output()
            .unwrap();
        assert!(out.status.success(), "{args:?}: {out:?}");
        String::from_utf8_lossy(&out.stdout).into_owned()
    };
    eye(&["scan"]);
    std::fs::write(
        tmp.path().join("eye/config.toml"),
        format!("[exclude]\npaths = [\"{LATER}\"]\n"),
    )
    .unwrap();
    let said = eye(&["archive", "--all"]);
    assert!(said.starts_with("archived 1 "), "{said}");
    let copies = std::fs::read_dir(tmp.path().join("eye/archive"))
        .unwrap()
        .flatten()
        .flat_map(|d| std::fs::read_dir(d.path()).unwrap().flatten())
        .map(|f| f.file_name().to_string_lossy().into_owned())
        .collect::<Vec<_>>();
    assert_eq!(copies, [format!("{}.jsonl.zst", id(1))]);
    // a session named on the command line is copied: it was asked for
    let said = eye(&["archive", &id(4)]);
    assert!(said.starts_with("archived 1 "), "{said}");
}
