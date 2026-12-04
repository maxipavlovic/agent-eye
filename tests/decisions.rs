//! The decisions pass in the daemon's nightly round, with a stand-in agent on the path: which
//! switches start it, what it is asked and what it stores. And the conversation it reads, from the
//! shapes of a real Claude Code transcript.

#[allow(dead_code)]
#[path = "support/fixtures.rs"]
mod fixtures;
#[allow(dead_code)]
#[path = "support/four_agents.rs"]
mod four_agents;
#[allow(dead_code)]
#[path = "support/world.rs"]
mod world;

use agent_eye::agents::claude::Claude;
use agent_eye::agents::Agent;
use agent_eye::clock::nightly::round;
use agent_eye::config::Config;
use agent_eye::db::Db;
use agent_eye::decisions::convo::{self, Who};
use agent_eye::decisions::items;
use agent_eye::decisions::prompt;
use agent_eye::paths::Paths;
use agent_eye::scan::scan;
use std::os::unix::fs::PermissionsExt;
use std::sync::Mutex;

/// The stand-in is the `claude` of the whole process (`EYE_CLAUDE_BIN`), so one test runs at a time.
static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

/// A stand-in `claude`: it writes the last argument to a log, and answers with one decision.
const STUB: &str = r#"for last; do :; done
printf '%s\n--end--\n' "$last" >> "$(dirname "$0")/calls.log"
echo '{"structured_output":{"decisions":[{"text":"Keep tokens in the OS keychain","status":"accepted","quote":"keychain"}],"open_questions":[{"text":"Who rotates the key?","quote":"who rotates"}]}}'"#;

const SID: &str = "aaaaaaaa-0000-4000-8000-000000000001";

struct Night {
    tmp: tempfile::TempDir,
    paths: Paths,
}

impl Night {
    /// A home with one old Claude session, and a config with `summary`.
    fn new(summary: &str) -> (Night, Config) {
        let tmp = tempfile::tempdir().unwrap();
        let claude = tmp.path().join("claude");
        let dir = claude.join("projects/-work-demo");
        std::fs::create_dir_all(&dir).unwrap();
        let line = |role: &str, minute: u32, content: &str| {
            format!(
                r#"{{"type":"{role}","sessionId":"{SID}","cwd":"/work/demo","timestamp":"2026-11-01T10:{minute:02}:00.000Z","message":{{"role":"{role}","content":{content}}}}}"#
            )
        };
        let text = [
            line("user", 0, r#""use the keychain for tokens""#),
            line(
                "assistant",
                1,
                r#"[{"type":"text","text":"Done. Who rotates the key?"}]"#,
            ),
        ]
        .join("\n");
        std::fs::write(dir.join(format!("{SID}.jsonl")), text + "\n").unwrap();
        let bin = tmp.path().join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::write(bin.join("claude"), format!("#!/bin/sh\n{STUB}\n")).unwrap();
        std::fs::set_permissions(bin.join("claude"), std::fs::Permissions::from_mode(0o755))
            .unwrap();
        std::env::set_var("EYE_CLAUDE_BIN", bin.join("claude"));
        let paths = Paths {
            home: tmp.path().join("eye"),
        };
        paths.ensure_home().unwrap();
        let mut cfg =
            Config::parse(&format!("[agents]\nenabled = [\"claude\"]\n{summary}")).unwrap();
        cfg.override_agent_dir("claude", claude);
        let mut db = Db::open(&paths.db_path()).unwrap();
        scan(&mut db, &cfg, false).unwrap();
        (Night { tmp, paths }, cfg)
    }

    /// Every prompt the stand-in was given.
    fn prompts(&self) -> Vec<String> {
        std::fs::read_to_string(self.tmp.path().join("bin/calls.log"))
            .unwrap_or_default()
            .split("\n--end--\n")
            .filter(|p| !p.is_empty())
            .map(String::from)
            .collect()
    }

    fn found(&self) -> Vec<(String, String)> {
        let db = Db::open(&self.paths.db_path()).unwrap();
        items::of_session(&db.conn, SID)
            .unwrap()
            .into_iter()
            .map(|i| (i.text, i.status.as_str().to_string()))
            .collect()
    }
}

impl Drop for Night {
    fn drop(&mut self) {
        std::env::remove_var("EYE_CLAUDE_BIN");
    }
}

fn reads_whole_sessions(prompts: &[String]) -> usize {
    prompts
        .iter()
        .filter(|p| p.starts_with("SESSION: "))
        .count()
}

#[test]
fn the_nightly_round_reads_whole_sessions_when_the_pair_that_writes_summaries_passed() {
    let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    let (n, cfg) = Night::new("[summary]\nmodel = \"sonnet\"\n");
    round(&n.paths, &cfg);
    let prompts = n.prompts();
    assert_eq!(reads_whole_sessions(&prompts), 1, "{prompts:?}");
    assert!(prompts
        .iter()
        .any(|p| p.contains("### USER (message 1)\nuse the keychain for tokens")));
    assert_eq!(
        n.found(),
        [
            (
                "Keep tokens in the OS keychain".to_string(),
                "accepted".to_string()
            ),
            ("Who rotates the key?".to_string(), "open".to_string()),
        ]
    );
    // the night after, nothing grew: nobody is asked again
    let before = n.prompts().len();
    round(&n.paths, &cfg);
    assert_eq!(n.prompts().len(), before);
}

#[test]
fn with_the_default_model_the_decisions_pass_asks_nobody_and_stores_nothing() {
    let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    let (n, cfg) = Night::new("");
    round(&n.paths, &cfg);
    assert_eq!(reads_whole_sessions(&n.prompts()), 0);
    assert!(n.found().is_empty());
    let db = Db::open(&n.paths.db_path()).unwrap();
    assert_eq!(items::marker(&db.conn, SID).unwrap(), None);
}

#[test]
fn summaries_off_stops_the_corrections_check_and_the_decisions_pass_alike() {
    let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    let (n, cfg) = Night::new("[summary]\nenabled = false\nmodel = \"sonnet\"\n");
    round(&n.paths, &cfg);
    assert!(
        n.prompts().is_empty(),
        "something was sent: {:?}",
        n.prompts()
    );
    assert!(n.found().is_empty());
}

#[test]
fn corrections_off_leaves_the_decisions_pass_running() {
    let _one = ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner());
    let (n, cfg) = Night::new("[summary]\nmodel = \"sonnet\"\n[clock]\nllm = false\n");
    round(&n.paths, &cfg);
    assert_eq!(reads_whole_sessions(&n.prompts()), 1);
    assert_eq!(n.found().len(), 2);
}

/// A session of every shape of question (see `tests/asked.rs`): the picks, one declined, one open.
const FIXTURE: &str = include_str!("fixtures/claude-asked.jsonl");

#[test]
fn what_the_pass_reads_of_a_real_transcript_is_words_and_questions_and_nothing_else() {
    let t = tempfile::tempdir().unwrap();
    let path = t.path().join("session.jsonl");
    std::fs::write(&path, FIXTURE).unwrap();
    let claude = Claude::new(t.path().join("claude"));
    let turns = convo::conversation(&claude.read_dialogue(&path).unwrap());
    let text = turns
        .iter()
        .map(|t| {
            format!(
                "{}: {}",
                if t.who == Who::User { "user" } else { "agent" },
                t.text
            )
        })
        .collect::<Vec<_>>()
        .join("\n");
    // what you typed and what the agent said
    assert!(text.starts_with("user: set the demo up\n"), "{text}");
    assert!(text.contains("agent: A few choices first."), "{text}");
    // the agent's questions, and your picks as the agent's tool gave them
    assert!(
        text.contains("[asks the user] Where should the demo keep its tokens?"),
        "{text}"
    );
    assert!(
        text.contains("\"Where should the demo keep its tokens?\"=\"OS keychain\""),
        "{text}"
    );
    assert!(
        text.contains("[answer to the agent's question] The user doesn't want to proceed"),
        "{text}"
    );
    assert!(text.contains("not now, ask me later"), "{text}");
    // each question is asked before it is answered
    let ask = text.find("[asks the user] Where should").unwrap();
    let answer = text
        .find("[answer to the agent's question] Your questions have been answered")
        .unwrap();
    assert!(ask < answer);
    // no tool call, no tool result, no id: the transcript is longer than what is read of it
    for never in [
        "toolu_",
        "tool_use",
        "tool_result",
        "AskUserQuestion",
        "toolUseResult",
    ] {
        assert!(!text.contains(never), "{never}");
    }
    assert!(turns.len() >= 6, "{}", turns.len());
}

/// A session in the shapes the pass reads, and what the decisions check's own reader (`convo.py`,
/// run once on it) made of it. The text is checked in; to make it again run that script on the
/// file and strip the last newline.
const DIALOGUE: &str = include_str!("fixtures/claude-dialogue.jsonl");
const DIALOGUE_AS_CHECKED: &str = include_str!("fixtures/claude-dialogue.expected.txt");

/// Where two texts first differ, for a failure a person can read.
fn first_difference(a: &str, b: &str) -> String {
    let at = a.chars().zip(b.chars()).take_while(|(x, y)| x == y).count();
    let around = |t: &str| {
        t.chars()
            .skip(at.saturating_sub(60))
            .take(120)
            .collect::<String>()
    };
    format!(
        "at character {at}:\n  eye:   {:?}\n  check: {:?}",
        around(a),
        around(b)
    )
}

#[test]
fn what_the_pass_reads_of_a_real_shaped_session_is_what_the_check_read_byte_for_byte() {
    let t = tempfile::tempdir().unwrap();
    let path = t.path().join("session.jsonl");
    std::fs::write(&path, DIALOGUE).unwrap();
    let claude = Claude::new(t.path().join("claude"));
    let turns = convo::conversation(&claude.read_dialogue(&path).unwrap());
    let input = prompt::input("title", None, &turns, 0);
    let body = input
        .strip_prefix("SESSION: title\n\nCONVERSATION\n\n")
        .expect("the layout of the prompt");
    assert!(
        body == DIALOGUE_AS_CHECKED,
        "{}",
        first_difference(body, DIALOGUE_AS_CHECKED)
    );
    // the shapes the file holds are all in what was compared: the cuts and the questions
    for shape in [
        "\n[…]\n",
        "[asks the user] Where should the demo keep its tokens? (OS keychain, Plain file) | ",
        "[proposes a plan] ## Plan",
        "[answer to the agent's question] The user doesn't want",
    ] {
        assert!(body.contains(shape), "{shape}");
    }
}

#[test]
fn a_prompt_typed_while_the_agent_worked_is_read_too_which_the_check_missed() {
    // the one difference from the check's reader that is on purpose: `queued_command` attachments
    // are prompts of yours, and the conversation the board shows holds them
    let t = tempfile::tempdir().unwrap();
    let path = t.path().join("session.jsonl");
    let lines = [
        r#"{"type":"user","timestamp":"2026-11-02T10:00:00.000Z","message":{"role":"user","content":"start the job"}}"#,
        r#"{"type":"assistant","timestamp":"2026-11-02T10:00:05.000Z","message":{"id":"m1","role":"assistant","content":[{"type":"text","text":"Running."}]}}"#,
        r#"{"type":"attachment","timestamp":"2026-11-02T10:00:09.000Z","attachment":{"type":"queued_command","prompt":"and keep the logs","commandMode":"prompt","origin":{"kind":"human"}}}"#,
    ];
    std::fs::write(&path, lines.join("\n") + "\n").unwrap();
    let claude = Claude::new(t.path().join("claude"));
    let said: Vec<String> = claude
        .read_dialogue(&path)
        .unwrap()
        .into_iter()
        .map(|m| m.text)
        .collect();
    assert_eq!(said, ["start the job", "Running.", "and keep the logs"]);
    let conversation: Vec<String> = claude
        .read_conversation(&path)
        .unwrap()
        .into_iter()
        .filter(|m| m.role == "user")
        .map(|m| m.text)
        .collect();
    assert_eq!(conversation, ["start the job", "and keep the logs"]);
}

#[test]
fn one_builder_turns_the_conversation_of_every_agent_into_what_the_pass_reads() {
    let mut w = four_agents::world();
    w.scan();
    let agents = w.agents();
    let mut seen: Vec<(String, usize, usize)> = vec![];
    for s in w.db.all_sessions().unwrap() {
        let agent = agents.of_session(&s).unwrap();
        let Some(path) = s.transcript_path.as_deref().map(std::path::PathBuf::from) else {
            continue;
        };
        if !agent.transcript_exists(&path) {
            continue;
        }
        let turns = convo::conversation(&agent.read_dialogue(&path).unwrap());
        let of = |who| turns.iter().filter(|t| t.who == who).count();
        seen.push((s.agent.clone(), of(Who::User), of(Who::Agent)));
        for t in &turns {
            assert!(!t.text.trim().is_empty(), "{}: an empty turn", s.agent);
            assert!(
                t.who == Who::Agent || !t.text.starts_with("[asks the user]"),
                "{}: the agent's question is not yours",
                s.agent
            );
        }
    }
    // Claude Code, Codex CLI and OpenCode have sessions with words in them (the OpenCode fixtures
    // hold only what was typed), and the first two have replies too
    for agent in ["claude", "codex", "opencode"] {
        let of: Vec<_> = seen.iter().filter(|s| s.0 == agent).collect();
        assert!(!of.is_empty(), "{agent}: no session was read");
        assert!(of.iter().any(|s| s.1 > 0), "{agent}: {of:?}");
    }
    for agent in ["claude", "codex"] {
        assert!(
            seen.iter().any(|s| s.0 == agent && s.2 > 0),
            "{agent}: no reply: {seen:?}"
        );
    }
}
