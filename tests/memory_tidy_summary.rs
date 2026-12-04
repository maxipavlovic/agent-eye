//! The session that tidied memory read every memory, so nothing writes a summary for it by itself (the
//! summary, and the card it fills, would carry what the session read): not the daemon's round, not
//! `eye summarize --all`. `eye summarize <id>` still writes one when asked for by id. The transcripts
//! copy the shape `tests/quiet.rs` uses.

use agent_eye::config::Config;
use agent_eye::db::Db;
use agent_eye::paths::Paths;
use agent_eye::scan::scan;
use agent_eye::summarize::{summarize, Options};
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

const WORK: &str = "/work/p";

/// A stand-in agent: it writes what it was asked to a log and answers with a summary.
const STUB: &str = r#"for last; do :; done
printf '%s\n' "$last" >> "$(dirname "$0")/calls.log"
echo '{"structured_output":{"status":"needs_you","state":"asked","next":"answer it","topics":[]}}'"#;

fn id(n: u32) -> String {
    format!("cccccccc-0000-4000-8000-{n:012}")
}

fn session(claude: &Path, n: u32, marker: &str) {
    let dir = claude.join(format!("projects/{}", WORK.replace('/', "-")));
    std::fs::create_dir_all(&dir).unwrap();
    let line = |role: &str, minute: u32, content: &str| {
        format!(
            r#"{{"type":"{role}","sessionId":"{}","cwd":"{WORK}","entrypoint":"cli","timestamp":"2026-11-01T{:02}:{minute:02}:00.000Z","message":{{"role":"{role}","content":{content}}}}}"#,
            id(n),
            10 + n
        )
    };
    let text = [
        line("user", 0, &format!(r#""tidy it, {marker}""#)),
        line("assistant", 1, r#"[{"type":"text","text":"done"}]"#),
        line("user", 2, &format!(r#""no, that is wrong, {marker}""#)),
        line(
            "assistant",
            3,
            r#"[{"type":"text","text":"Shall I go on?"}]"#,
        ),
    ]
    .join("\n");
    std::fs::write(dir.join(format!("{}.jsonl", id(n))), text + "\n").unwrap();
}

fn options(ids: Vec<String>, all: bool) -> Options {
    Options {
        ids,
        all,
        dry_run: false,
        max: None,
        force: true,
        print_excerpt: false,
    }
}

#[test]
fn a_session_that_tidied_memory_gets_no_summary_unless_asked_for_by_id() {
    let tmp = tempfile::tempdir().unwrap();
    let claude = tmp.path().join("claude");
    let bin = tmp.path().join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    std::fs::write(bin.join("claude"), format!("#!/bin/sh\n{STUB}\n")).unwrap();
    std::fs::set_permissions(&bin.join("claude"), std::fs::Permissions::from_mode(0o755)).unwrap();
    std::env::set_var("EYE_CLAUDE_BIN", bin.join("claude"));
    let paths = Paths {
        home: tmp.path().join("eye"),
    };
    paths.ensure_home().unwrap();
    let mut cfg =
        Config::parse("[agents]\nenabled = [\"claude\"]\n\n[summary]\nauto_days = 36500\n")
            .unwrap();
    cfg.override_agent_dir("claude", claude.clone());
    let mut db = Db::open(&paths.db_path()).unwrap();
    session(&claude, 1, "mark-own");
    session(&claude, 2, "mark-tidy");
    scan(&mut db, &cfg, false).unwrap();
    db.conn
        .execute(
            "INSERT INTO night_run(kind, agent, folder, prompt, night, status, run_session_id, created_at, isolation)
             VALUES('memory','claude','/memory','Tidy memory: x','2026-11-01','done',?1,1,'copy')",
            [id(2)],
        )
        .unwrap();
    let log = |n: &str| std::fs::read_to_string(bin.join("calls.log")).is_ok_and(|t| t.contains(n));

    // the daemon's round summarizes the user's own session and not the tidy
    let (summarized, _) = agent_eye::daemon::quiet_round(&mut db, &paths, &cfg).unwrap();
    assert_eq!(summarized, 1, "the user's own session only");
    assert!(log("mark-own") && !log("mark-tidy"));
    let summary_of = |db: &Db, n: u32| db.session_by_id(&id(n)).unwrap().unwrap().summary_at;
    assert!(summary_of(&db, 1).is_some() && summary_of(&db, 2).is_none());

    // nor does a bulk run, which says why
    std::fs::remove_file(bin.join("calls.log")).unwrap();
    let out = summarize(&db, &paths, &cfg, &options(vec![], true)).unwrap();
    assert!(!log("mark-tidy"), "the bulk run summarized the tidy");
    assert_eq!(
        out.iter().find(|o| o.id == id(2)).unwrap().result,
        "skipped: a tidy of memory"
    );

    // asked for by id, it is summarized all the same
    summarize(&db, &paths, &cfg, &options(vec![id(2)], false)).unwrap();
    assert!(log("mark-tidy"));
    assert!(summary_of(&db, 2).is_some());
}
