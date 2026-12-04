mod growth;

use super::*;
use crate::agents::claude::Claude;
use crate::agents::{
    Agent, AgentRef, Asked, Delta, Detection, Effort, HeadlessReply, Invocation, Listing,
    ParseOpts, StartPlan, StartRequest, TailItem, Transcript,
};
use crate::conversation::Message;
use items::Status;
use serde_json::{json, Value};
use std::path::Path;
use std::sync::{Arc, Mutex};

/// 10:00 on 2 Nov 2026, when every transcript here starts, one message a minute.
const START: i64 = 1_793_613_600_000;
const MINUTE: i64 = 60_000;
const DAY: i64 = 86_400_000;
const NOW: i64 = START + 2 * DAY;

/// What the stub was asked: the model, the effort and the whole input.
type Calls = Arc<Mutex<Vec<(String, Effort, String)>>>;

/// Claude Code's transcript reading with a stub in place of its headless run: it answers with what
/// it was given. Every decision it finds is "said N" for the user's message N, quoting it, and
/// every agent message that ends in "?" is the question "ask N". A user message "answer N" settles
/// "ask N". It lists the items it was given again, as the prompt tells a model to.
#[derive(Debug)]
struct Echo {
    inner: AgentRef,
    calls: Calls,
    /// Does the agent say its run is locked down?
    locked: bool,
    /// What `ask` does instead of answering: fail, or answer with nothing a pass can read.
    breaks: Mutex<Option<Break>>,
}

#[derive(Debug, Clone, Copy)]
enum Break {
    Fail,
    Garble,
}

impl Echo {
    fn new(dir: &Path) -> Arc<Echo> {
        Arc::new(Echo {
            inner: Arc::new(Claude::new(dir.to_path_buf())),
            calls: Calls::default(),
            locked: true,
            breaks: Mutex::new(None),
        })
    }

    fn breaks(&self, b: Option<Break>) {
        *self.breaks.lock().unwrap() = b;
    }

    fn calls(&self) -> Vec<(String, Effort, String)> {
        self.calls.lock().unwrap().clone()
    }
}

/// What the stub answers to an input laid out by `prompt::input`.
fn echo(input: &str) -> Value {
    let (head, body) = input.split_once("CONVERSATION").unwrap();
    let previous: Value = head
        .split_once("PREVIOUS ITEMS (from the earlier part)\n")
        .map(|(_, t)| serde_json::from_str(t.lines().next().unwrap()).unwrap())
        .unwrap_or_else(|| json!({"decisions": [], "open_questions": []}));
    let mut decisions = previous["decisions"].as_array().unwrap().clone();
    let mut questions = previous["open_questions"].as_array().unwrap().clone();
    for piece in body.split("### ").skip(1) {
        let (header, text) = piece.split_once('\n').unwrap();
        let text = text.trim_end();
        let n: usize = header
            .split("(message ")
            .nth(1)
            .and_then(|t| t.trim_end_matches(')').parse().ok())
            .unwrap();
        if header.starts_with("USER") {
            if let Some(k) = text.strip_prefix("answer ") {
                questions.retain(|q| q["text"] != format!("ask {k}"));
            }
            decisions
                .push(json!({"text": format!("said {n}"), "status": "accepted", "quote": text}));
        } else if text.ends_with('?') {
            questions.push(json!({"text": format!("ask {n}"), "quote": text}));
        }
    }
    json!({"decisions": decisions, "open_questions": questions})
}

impl Agent for Echo {
    fn id(&self) -> &'static str {
        self.inner.id()
    }
    fn name(&self) -> &'static str {
        self.inner.name()
    }
    fn short_name(&self) -> &'static str {
        self.inner.short_name()
    }
    fn detect(&self) -> Detection {
        self.inner.detect()
    }
    fn transcripts(&self) -> Listing {
        self.inner.transcripts()
    }
    fn parse_transcript(&self, t: &Transcript, opts: &ParseOpts) -> anyhow::Result<Delta> {
        self.inner.parse_transcript(t, opts)
    }
    fn judging_locked_down(&self) -> bool {
        self.locked
    }
    fn owns_transcript(&self, path: &Path) -> bool {
        self.inner.owns_transcript(path)
    }
    fn read_conversation(&self, path: &Path) -> anyhow::Result<Vec<Message>> {
        self.inner.read_conversation(path)
    }
    fn read_dialogue(&self, path: &Path) -> anyhow::Result<Vec<Message>> {
        self.inner.read_dialogue(path)
    }
    fn conversation_tail(&self, path: &Path) -> anyhow::Result<Vec<TailItem>> {
        self.inner.conversation_tail(path)
    }
    fn asked(&self, path: &Path) -> anyhow::Result<Vec<Asked>> {
        self.inner.asked(path)
    }
    fn default_summary_model(&self) -> &'static str {
        "haiku"
    }
    fn ask(&self, req: &HeadlessRequest) -> anyhow::Result<HeadlessReply> {
        self.calls
            .lock()
            .unwrap()
            .push((req.model.into(), req.effort, req.input.into()));
        let output = match *self.breaks.lock().unwrap() {
            Some(Break::Fail) => anyhow::bail!("usage limit reached"),
            Some(Break::Garble) => json!({"unrelated": true}),
            None => echo(req.input),
        };
        Ok(HeadlessReply {
            output,
            duration_ms: 0,
            usage: Value::Null,
            cost_usd: None,
        })
    }
    fn executable(&self) -> String {
        self.inner.executable()
    }
    fn resume(&self, session_id: &str) -> Invocation {
        self.inner.resume(session_id)
    }
    fn start(&self, req: &StartRequest) -> anyhow::Result<StartPlan> {
        self.inner.start(req)
    }
}

/// The decisions that stand as (text, status, quote) and the questions open as (text, quote).
type Standing = (Vec<(String, String, String)>, Vec<(String, String)>);

struct Env {
    tmp: tempfile::TempDir,
    paths: Paths,
    cfg: Config,
    db: Db,
    agent: Arc<Echo>,
}

impl Env {
    fn new() -> Env {
        Env::with("[summary]\nagent = \"claude\"\nmodel = \"sonnet\"\n")
    }

    fn with(config: &str) -> Env {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("claude");
        std::fs::create_dir_all(dir.join("projects/-work-demo")).unwrap();
        let paths = Paths {
            home: tmp.path().join("home"),
        };
        paths.ensure_home().unwrap();
        let mut cfg = Config::parse(&format!("[exclude]\ntemp = false\n{config}")).unwrap();
        cfg.override_agent_dir("claude", dir.clone());
        let db = Db::open(&paths.db_path()).unwrap();
        Env {
            agent: Echo::new(&dir),
            tmp,
            paths,
            cfg,
            db,
        }
    }

    fn agents(&self) -> Agents {
        Agents::from_vec(vec![self.agent.clone()])
    }

    /// A Claude transcript in `cwd` with these lines, `u` for what you typed and `a` for the
    /// agent's reply, one a minute; indexed.
    fn write(&mut self, sid: &str, cwd: &str, lines: &[(char, &str)]) {
        let line = |who: char, i: usize, text: &str| {
            let ts = iso(START + i as i64 * MINUTE);
            if who == 'u' {
                json!({"type": "user", "timestamp": ts, "cwd": cwd, "sessionId": sid,
                       "message": {"content": text}})
            } else {
                json!({"type": "assistant", "timestamp": ts, "cwd": cwd, "sessionId": sid,
                       "message": {"id": format!("m{i}"), "content": [{"type": "text", "text": text}]}})
            }
            .to_string()
        };
        let text: String = lines
            .iter()
            .enumerate()
            .map(|(i, (who, t))| line(*who, i, t) + "\n")
            .collect();
        let path = self
            .tmp
            .path()
            .join(format!("claude/projects/-work-demo/{sid}.jsonl"));
        std::fs::write(path, text).unwrap();
        crate::scan::scan(&mut self.db, &self.cfg, false).unwrap();
    }

    fn run(&self) -> Outcome {
        run(
            &self.db,
            &self.paths,
            &self.cfg,
            &self.agents(),
            NOW,
            &mut |_| {},
        )
        .unwrap()
    }

    /// What the log would show: the decisions that stand and the questions still open.
    fn standing(&self, sid: &str) -> Standing {
        let rows = items::of_session(&self.db.conn, sid).unwrap();
        let mut decisions: Vec<_> = rows
            .iter()
            .filter(|i| {
                matches!(
                    i.status,
                    Status::Accepted | Status::Rejected | Status::Deferred
                )
            })
            .map(|i| {
                (
                    i.text.clone(),
                    i.status.as_str().to_string(),
                    i.quote.clone(),
                )
            })
            .collect();
        let mut open: Vec<_> = rows
            .iter()
            .filter(|i| i.status == Status::Open)
            .map(|i| (i.text.clone(), i.quote.clone()))
            .collect();
        decisions.sort();
        open.sort();
        (decisions, open)
    }

    fn marker(&self, sid: &str) -> Option<Marker> {
        items::marker(&self.db.conn, sid).unwrap()
    }
}

fn iso(ms: i64) -> String {
    jiff::Timestamp::from_millisecond(ms).unwrap().to_string()
}

const SID: &str = "aaaaaaaa-0000-4000-8000-000000000001";
const CWD: &str = "/work/demo";

/// A session of every shape the stub reads: a pick, a question that is answered later, one that is
/// not, a decision at the end.
const TALK: [(char, &str); 8] = [
    ('u', "go with A"),
    ('a', "Done. Which next?"),
    ('u', "answer 2"),
    ('a', "Anything else?"),
    ('u', "no thanks, keep it"),
    ('a', "Shipped."),
    ('u', "use B for the tests"),
    ('a', "Should I tag it?"),
];

#[test]
fn reading_in_any_number_of_nightly_steps_gives_the_items_one_read_gives() {
    let mut whole = Env::new();
    whole.write(SID, CWD, &TALK);
    let one = whole.run();
    assert_eq!((one.read, one.written), (1, 6));
    assert_eq!(whole.agent.calls().len(), 1);
    let (decisions, open) = whole.standing(SID);
    assert_eq!(decisions.len(), 4);
    assert_eq!(
        open,
        [
            ("ask 4".into(), "Anything else?".into()),
            ("ask 8".into(), "Should I tag it?".into())
        ]
    );

    // two steps, cut at every message
    for cut in 1..TALK.len() {
        let mut e = Env::new();
        e.write(SID, CWD, &TALK[..cut]);
        assert_eq!(e.run().read, 1, "cut at {cut}");
        e.write(SID, CWD, &TALK);
        e.run();
        assert_eq!(e.standing(SID), whole.standing(SID), "cut at {cut}");
        assert_eq!(e.marker(SID).unwrap().messages, TALK.len());
    }
    // one message a night
    let mut e = Env::new();
    for upto in 1..=TALK.len() {
        e.write(SID, CWD, &TALK[..upto]);
        e.run();
    }
    assert_eq!(e.standing(SID), whole.standing(SID));
    assert_eq!(e.agent.calls().len(), TALK.len());
    // and in three parts
    for (a, b) in [(2, 5), (1, 7), (3, 4)] {
        let mut e = Env::new();
        for upto in [a, b, TALK.len()] {
            e.write(SID, CWD, &TALK[..upto]);
            e.run();
        }
        assert_eq!(e.standing(SID), whole.standing(SID), "{a} {b}");
    }
}

#[test]
fn a_session_is_read_whole_once_and_then_only_what_is_new_with_the_items_so_far() {
    let mut e = Env::new();
    e.write(SID, CWD, &TALK[..4]);
    e.run();
    e.write(SID, CWD, &TALK);
    e.run();
    let calls = e.agent.calls();
    assert_eq!(calls.len(), 2);
    let first = &calls[0].2;
    assert!(first.starts_with(&format!("SESSION: {}", "go with A")));
    assert!(first.contains("CONVERSATION\n\n### USER (message 1)\ngo with A"));
    assert!(!first.contains("PREVIOUS ITEMS"));
    let second = &calls[1].2;
    // the part goes on at message 5, carries what was found, and does not read message 4 again
    assert!(second.contains("PREVIOUS ITEMS (from the earlier part)\n{"));
    assert!(second.contains("CONVERSATION (next part)\n\n### USER (message 5)\nno thanks, keep it"));
    assert!(!second.contains("### USER (message 1)") && !second.contains("(message 4)"));
    // nothing grew: nobody is asked
    let before = e.agent.calls().len();
    let out = e.run();
    assert_eq!((out.read, out.written), (0, 0));
    assert_eq!(e.agent.calls().len(), before);
}

#[test]
fn a_session_whose_transcript_changed_without_new_words_is_not_asked_again() {
    let mut e = Env::new();
    e.write(SID, CWD, &TALK[..4]);
    e.run();
    // the same words with later times: the transcript moved, the conversation did not grow
    let later: Vec<(char, &str)> = TALK[..4].to_vec();
    e.write(SID, CWD, &later);
    e.db.conn
        .execute(
            "UPDATE session SET last_activity_at=last_activity_at+1000",
            [],
        )
        .unwrap();
    assert_eq!(e.run().read, 0);
    assert_eq!(e.agent.calls().len(), 1);
    // it was looked at, so it is not looked at again tomorrow
    let m = e.marker(SID).unwrap();
    assert_eq!(m.messages, 4);
    assert_eq!(
        m.at,
        e.db.session_by_id(SID)
            .unwrap()
            .unwrap()
            .last_activity_at
            .unwrap()
    );
}

#[test]
fn a_session_read_again_from_the_start_never_gets_an_item_twice() {
    let mut e = Env::new();
    e.write(SID, CWD, &TALK);
    e.run();
    let rows = || items::of_session(&e.db.conn, SID).unwrap();
    let first = rows();
    assert_eq!(first.len(), 6);
    // the marker is lost (a pack from another machine, a database restored from a backup): the
    // session is read whole again, and what it finds is what is stored already
    e.db.conn.execute("DELETE FROM decision_state", []).unwrap();
    let out = e.run();
    assert_eq!(out.read, 1);
    assert_eq!(rows(), first);
    assert_eq!(out.written, 0, "nothing new to write");
}

#[test]
fn a_conversation_that_got_shorter_than_what_was_read_is_read_again_whole() {
    let mut e = Env::new();
    e.write(SID, CWD, &TALK);
    e.run();
    // the session was rewritten (compacted): fewer messages than the marker says were read
    let fewer = [('u', "start over"), ('a', "Fresh. Ready?")];
    e.write(SID, CWD, &fewer);
    e.db.conn
        .execute(
            "UPDATE session SET last_activity_at=last_activity_at+9999999",
            [],
        )
        .unwrap();
    e.run();
    let calls = e.agent.calls();
    assert!(!calls[1].2.contains("PREVIOUS ITEMS"));
    assert!(calls[1].2.contains("### USER (message 1)\nstart over"));
    assert_eq!(e.marker(SID).unwrap().messages, 2);
    // what was found before is still there (nothing is lost silently), the stub names a decision
    // by its message, so message 1 is the same decision with its new words, and the questions the
    // new read no longer lists are settled
    let (decisions, open) = e.standing(SID);
    let said: Vec<_> = decisions
        .iter()
        .map(|d| (d.0.as_str(), d.2.as_str()))
        .collect();
    assert_eq!(
        said,
        [
            ("said 1", "start over"),
            ("said 3", "answer 2"),
            ("said 5", "no thanks, keep it"),
            ("said 7", "use B for the tests"),
        ]
    );
    assert_eq!(
        open.iter().map(|o| o.1.as_str()).collect::<Vec<_>>(),
        ["Fresh. Ready?"]
    );
}

#[test]
fn a_decision_is_dated_by_the_message_that_holds_its_words_and_a_question_by_the_end_of_the_read() {
    let mut e = Env::new();
    e.write(SID, CWD, &TALK);
    e.run();
    let at = |text: &str| {
        items::of_session(&e.db.conn, SID)
            .unwrap()
            .into_iter()
            .find(|i| i.text == text)
            .unwrap()
            .at
    };
    // message 5 is the fifth minute; an open question is open as of the last message
    assert_eq!(at("said 5"), START + 4 * MINUTE);
    assert_eq!(at("said 1"), START);
    assert_eq!(at("ask 4"), START + 7 * MINUTE);
    assert_eq!(at("ask 8"), START + 7 * MINUTE);
}

#[test]
fn only_a_pair_that_passed_the_check_reads_sessions() {
    for (config, why) in [
        ("", "Claude Code · haiku"),
        ("[summary]\nmodel = \"opus\"\n", "Claude Code · opus"),
        (
            "[summary]\nmodel = \"sonnet\"\nenabled = false\n",
            "summaries are off",
        ),
        (
            "[summary]\nmodel = \"made-up-small\"\n",
            "Claude Code · made-up-small",
        ),
    ] {
        let mut e = Env::with(config);
        e.write(SID, CWD, &TALK);
        let out = e.run();
        assert!(
            out.stopped.as_deref().unwrap().contains(why),
            "{config}: {out:?}"
        );
        assert_eq!((out.read, out.written), (0, 0));
        assert!(e.agent.calls().is_empty(), "{config}: a model was asked");
        assert_eq!(e.marker(SID), None);
        assert!(items::all(&e.db.conn).unwrap().is_empty());
    }
    // an agent whose locked-down run has not been checked is not asked, whatever its model
    let mut e = Env::new();
    let unproven = Arc::new(Echo {
        inner: e.agent.inner.clone(),
        calls: e.agent.calls.clone(),
        locked: false,
        breaks: Mutex::new(None),
    });
    e.write(SID, CWD, &TALK);
    let out = run(
        &e.db,
        &e.paths,
        &e.cfg,
        &Agents::from_vec(vec![unproven]),
        NOW,
        &mut |_| {},
    )
    .unwrap();
    assert!(out.stopped.is_some() && e.agent.calls().is_empty());
    // with Sonnet it runs, at the effort it was checked at
    let out = e.run();
    assert_eq!(out.read, 1);
    let calls = e.agent.calls();
    assert_eq!(
        (calls[0].0.as_str(), calls[0].1),
        ("sonnet", Effort::Medium)
    );
}

#[test]
fn a_failing_agent_stops_the_night_and_changes_nothing_and_a_garbled_answer_fails_one_session() {
    let mut e = Env::new();
    e.write(SID, CWD, &TALK);
    e.agent.breaks(Some(Break::Fail));
    let out = e.run();
    assert_eq!((out.read, out.waiting), (0, 1));
    assert!(out.stopped.as_deref().unwrap().contains("usage limit"));
    assert_eq!(e.marker(SID), None);
    assert!(items::all(&e.db.conn).unwrap().is_empty());

    e.agent.breaks(Some(Break::Garble));
    let out = e.run();
    assert_eq!((out.read, out.failed, out.stopped), (0, 1, None));
    assert_eq!(e.marker(SID), None);

    // the next night it is read, as if nothing had happened
    e.agent.breaks(None);
    assert_eq!(e.run().read, 1);
    assert_eq!(e.marker(SID).unwrap().messages, 8);
}

fn sessions(e: &mut Env, n: usize, lines: &[(char, &str)]) {
    for i in 0..n {
        let sid = format!("bbbbbbbb-0000-4000-8000-{i:012}");
        e.write(&sid, CWD, lines);
        // newest first is by activity: later sessions are newer
        e.db.conn
            .execute(
                "UPDATE session SET last_activity_at=?2 WHERE id=?1",
                rusqlite::params![sid, START + i as i64 * 1000],
            )
            .unwrap();
    }
}

#[test]
fn when_the_agent_cannot_be_asked_the_session_and_every_one_after_it_wait() {
    let mut e = Env::new();
    sessions(&mut e, 3, &[('u', "pick one"), ('a', "ok")]);
    e.agent.breaks(Some(Break::Fail));
    let out = e.run();
    assert_eq!((out.read, out.waiting, out.failed), (0, 3, 0));
    assert_eq!(
        e.agent.calls().len(),
        1,
        "the night stops at the first refusal"
    );
}

#[test]
fn a_night_reads_at_most_thirty_sessions_newest_first_and_the_rest_wait() {
    let mut e = Env::new();
    sessions(
        &mut e,
        NIGHTLY_SESSIONS + 2,
        &[('u', "pick one"), ('a', "ok")],
    );
    let out = e.run();
    assert_eq!((out.read, out.waiting), (NIGHTLY_SESSIONS, 2));
    let unread: Vec<String> = (0..NIGHTLY_SESSIONS + 2)
        .map(|i| format!("bbbbbbbb-0000-4000-8000-{i:012}"))
        .filter(|sid| e.marker(sid).is_none())
        .collect();
    // the two oldest wait
    assert_eq!(
        unread,
        [
            "bbbbbbbb-0000-4000-8000-000000000000",
            "bbbbbbbb-0000-4000-8000-000000000001"
        ]
    );
    let out = e.run();
    assert_eq!((out.read, out.waiting), (2, 0));
    assert_eq!(e.agent.calls().len(), NIGHTLY_SESSIONS + 2);
}

/// A session of `n` long messages and short replies: about 4,000 characters for each of yours.
fn long_talk(n: usize) -> Vec<(char, String)> {
    (0..n)
        .flat_map(|i| {
            [
                ('u', format!("{i} {}", "w".repeat(3_990))),
                ('a', "ok".to_string()),
            ]
        })
        .collect()
}

fn long_lines(talk: &[(char, String)]) -> Vec<(char, &str)> {
    talk.iter().map(|(c, t)| (*c, t.as_str())).collect()
}

#[test]
fn a_session_that_does_not_fit_in_what_is_left_of_the_night_waits_for_the_next() {
    let mut e = Env::new();
    // 100 messages of 4,000 characters: 400,000 for each session, and 3,000,000 for a night
    let talk = long_talk(100);
    for i in 0..8 {
        let sid = format!("cccccccc-0000-4000-8000-{i:012}");
        e.write(&sid, CWD, &long_lines(&talk));
        e.db.conn
            .execute(
                "UPDATE session SET last_activity_at=?2 WHERE id=?1",
                rusqlite::params![sid, START + i * 1000],
            )
            .unwrap();
    }
    let out = e.run();
    assert_eq!((out.read, out.waiting), (7, 1));
    assert_eq!(e.run().read, 1);
}

#[test]
fn a_session_longer_than_one_call_is_read_a_part_a_night() {
    let mut e = Env::new();
    // 130 messages of 4,000 characters: more than one call takes
    let talk = long_talk(130);
    e.write(SID, CWD, &long_lines(&talk));
    let night = e.run();
    assert_eq!((night.read, night.waiting), (1, 0));
    let m = e.marker(SID).unwrap();
    assert!(
        m.messages > 100 && m.messages < talk.len(),
        "{}",
        m.messages
    );
    // the session is still due: its marker keeps it so
    assert_eq!(m.at, 0);
    assert_eq!(e.run().read, 1);
    let m = e.marker(SID).unwrap();
    assert_eq!(m.messages, talk.len());
    assert_ne!(m.at, 0);
    let calls = e.agent.calls();
    assert_eq!(calls.len(), 2);
    assert!(
        calls[1].2.contains("PREVIOUS ITEMS") && calls[1].2.contains("CONVERSATION (next part)")
    );
    // every one of your messages was read once, in order
    let (decisions, _) = e.standing(SID);
    assert_eq!(decisions.len(), 130);
    assert_eq!(e.run().read, 0);
}

#[test]
fn the_sessions_a_pass_leaves_out() {
    let mut e = Env::new();
    for (i, cwd) in [
        "/work/demo",
        "/work/secret",
        "/tmp/scratch-x",
        "/work/hidden",
        "/work/app",
        "/work/own",
    ]
    .iter()
    .enumerate()
    {
        let sid = format!("dddddddd-0000-4000-8000-{i:012}");
        e.write(&sid, cwd, &TALK[..2]);
    }
    let id = |i: usize| format!("dddddddd-0000-4000-8000-{i:012}");
    e.cfg.exclude.paths = vec!["/work/secret".into()];
    e.cfg.exclude.temp = true;
    e.cfg.board.quiet = vec!["app".into()];
    let set = |sql: &str, i: usize| e.db.conn.execute(sql, [id(i)]).unwrap();
    set("UPDATE session SET hidden=1 WHERE id=?1", 3);
    set("UPDATE session SET origin='app' WHERE id=?1", 4);
    set("UPDATE session SET origin='headless' WHERE id=?1", 5);
    let due = |e: &Env| -> Vec<String> {
        candidates(&e.db, &e.cfg, &e.agents(), NOW)
            .unwrap()
            .into_iter()
            .map(|s| s.id)
            .collect()
    };
    assert_eq!(due(&e), [id(0)]);
    // busy, too recent, history only, an agent that is off, too old, already read
    set("UPDATE session SET live_status='busy' WHERE id=?1", 0);
    assert!(due(&e).is_empty());
    set("UPDATE session SET live_status=NULL WHERE id=?1", 0);
    assert_eq!(
        candidates(&e.db, &e.cfg, &e.agents(), START + 3 * MINUTE)
            .unwrap()
            .len(),
        0,
        "still quiet for ten minutes"
    );
    set("UPDATE session SET kind='history_only' WHERE id=?1", 0);
    assert!(due(&e).is_empty());
    set("UPDATE session SET kind=NULL WHERE id=?1", 0);
    let at = |weeks: i64, days: i64| START + weeks * 7 * DAY + days * DAY;
    let on = |e: &Env, now: i64| candidates(&e.db, &e.cfg, &e.agents(), now).unwrap().len();
    assert_eq!(
        on(&e, at(LOOKBACK_WEEKS, 0)),
        1,
        "the last day of the lookback"
    );
    assert_eq!(on(&e, at(LOOKBACK_WEEKS, 1)), 0, "older than the lookback");
    assert_eq!(LOOKBACK_WEEKS, 12, "docs/decisions.md says twelve weeks");
    assert_eq!(
        NIGHTLY_SESSIONS, 30,
        "docs/decisions.md says thirty sessions"
    );
    set("UPDATE session SET agent='codex' WHERE id=?1", 0);
    assert!(due(&e).is_empty());
    set("UPDATE session SET agent='claude' WHERE id=?1", 0);
    assert_eq!(due(&e), [id(0)]);
    e.run();
    assert!(due(&e).is_empty(), "read, and nothing grew");
    // only the session that was due was asked about
    assert_eq!(e.agent.calls().len(), 1);
}

#[test]
fn a_session_that_tidied_memory_is_never_read_for_decisions() {
    let mut e = Env::new();
    let (own, tidy) = (
        "dddddddd-0000-4000-8000-00000000000a",
        "dddddddd-0000-4000-8000-00000000000b",
    );
    e.write(own, "/work/demo", &TALK[..2]);
    e.write(tidy, "/work/memory", &TALK[..2]);
    let due = |e: &Env| -> Vec<String> {
        candidates(&e.db, &e.cfg, &e.agents(), NOW)
            .unwrap()
            .into_iter()
            .map(|s| s.id)
            .collect()
    };
    assert_eq!(due(&e).len(), 2);
    // a night run of kind memory made the second session: it is left out, the other is not
    e.db.conn
        .execute(
            "INSERT INTO night_run(kind, agent, folder, prompt, night, status, run_session_id, created_at, isolation)
             VALUES('memory','claude','/memory','Tidy memory: x','2026-11-01','done',?1,1,'copy')",
            [tidy],
        )
        .unwrap();
    assert_eq!(due(&e), [own]);
    // a run of another kind does not leave its session out
    e.db.conn
        .execute("UPDATE night_run SET kind='idea'", [])
        .unwrap();
    assert_eq!(due(&e).len(), 2);
    // and the whole pass reads only the one
    e.db.conn
        .execute("UPDATE night_run SET kind='memory'", [])
        .unwrap();
    assert_eq!(e.run().read, 1);
    assert_eq!(e.agent.calls().len(), 1);
}
