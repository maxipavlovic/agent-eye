mod budget;
mod growth;
mod left_out;
mod parallel;
mod rewrite;

use super::*;
use crate::agents::claude::Claude;
use crate::agents::{
    Agent, AgentRef, Asked, Delta, Detection, Effort, HeadlessReply, Invocation, Listing,
    ParseOpts, StartPlan, StartRequest, TailItem, Transcript,
};
use crate::conversation::Message;
use crate::util::DAY_MS;
use items::Status;
use serde_json::{json, Value};
use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering::SeqCst};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// 10:00 on 2 Nov 2026, when every transcript here starts, one message a minute.
const START: i64 = 1_793_613_600_000;
const MINUTE: i64 = 60_000;
const NOW: i64 = START + 2 * DAY_MS;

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
    /// What `ask` does instead of answering: fail, answer with nothing a pass can read, or panic.
    breaks: Mutex<Option<Break>>,
    /// What `ask` answers instead of the echo.
    says: Mutex<Option<Says>>,
    /// How the calls overlap in time (`Pace`).
    pace: Pace,
    /// How many calls the agent says run at once (0: as many as are started), as Antigravity's 1.
    at_once: AtomicUsize,
}

/// What a stand-in call does with time: it is slow, so that calls that may overlap do, and it
/// counts how many are in `ask` at once.
#[derive(Debug, Default)]
struct Pace {
    /// How long each call takes, in milliseconds.
    take_ms: AtomicUsize,
    /// A call waits until this many are in `ask` together (at most five seconds), so that a pass
    /// that runs fewer at once is seen to.
    meet: AtomicUsize,
    /// The call (counting from 0 in the order they arrive) that fails with the plan's limit.
    fail_call: Mutex<Option<usize>>,
    /// A call waits, until this is cleared, before it answers.
    hold: AtomicBool,
    active: AtomicUsize,
    peak: AtomicUsize,
}

/// A call in `ask`, counted until it is dropped.
struct InAsk<'a>(&'a AtomicUsize);

impl Drop for InAsk<'_> {
    fn drop(&mut self) {
        self.0.fetch_sub(1, SeqCst);
    }
}

impl Pace {
    /// Count a call in, wait for the others it is to meet, and fail or go on as it is set to.
    fn arrive(&self, call: usize) -> anyhow::Result<InAsk<'_>> {
        let now = self.active.fetch_add(1, SeqCst) + 1;
        let in_ask = InAsk(&self.active);
        self.peak.fetch_max(now, SeqCst);
        let (meet, since) = (self.meet.load(SeqCst), Instant::now());
        // only the first calls meet: the last ones of a pass have nobody to wait for
        while call < meet
            && self.active.load(SeqCst) < meet
            && since.elapsed() < Duration::from_secs(5)
        {
            std::thread::sleep(Duration::from_millis(2));
        }
        if *self.fail_call.lock().unwrap() == Some(call) {
            anyhow::bail!("usage limit reached");
        }
        while self.hold.load(SeqCst) && since.elapsed() < Duration::from_secs(20) {
            std::thread::sleep(Duration::from_millis(2));
        }
        std::thread::sleep(Duration::from_millis(self.take_ms.load(SeqCst) as u64));
        Ok(in_ask)
    }
}

/// An answer made from the input and from how many times the agent was asked before.
type Says = fn(&str, usize) -> Value;

#[derive(Debug, Clone, Copy)]
enum Break {
    Fail,
    Garble,
    Panic,
}

impl Echo {
    fn new(dir: &Path) -> Arc<Echo> {
        Arc::new(Echo {
            inner: Arc::new(Claude::new(dir.to_path_buf())),
            calls: Calls::default(),
            locked: true,
            breaks: Mutex::new(None),
            says: Mutex::new(None),
            pace: Pace::default(),
            at_once: AtomicUsize::new(0),
        })
    }

    fn breaks(&self, b: Option<Break>) {
        *self.breaks.lock().unwrap() = b;
    }

    fn says(&self, f: Says) {
        *self.says.lock().unwrap() = Some(f);
    }

    fn calls(&self) -> Vec<(String, Effort, String)> {
        self.calls.lock().unwrap().clone()
    }

    /// The most calls that were in `ask` at once.
    fn peak(&self) -> usize {
        self.pace.peak.load(SeqCst)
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
    fn asks_at_once(&self) -> Option<usize> {
        Some(self.at_once.load(SeqCst)).filter(|n| *n > 0)
    }
    fn ask(&self, req: &HeadlessRequest) -> anyhow::Result<HeadlessReply> {
        let before = {
            let mut calls = self.calls.lock().unwrap();
            calls.push((req.model.into(), req.effort, req.input.into()));
            calls.len() - 1
        };
        let _in_ask = self.pace.arrive(before)?;
        let output = match (*self.breaks.lock().unwrap(), *self.says.lock().unwrap()) {
            (Some(Break::Fail), _) => anyhow::bail!("usage limit reached"),
            (Some(Break::Garble), _) => json!({"unrelated": true}),
            (Some(Break::Panic), _) => panic!("a bug in the agent"),
            (None, Some(says)) => says(req.input, before),
            (None, None) => echo(req.input),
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

/// What a pass said: the sessions it was to take, or a session that was done.
#[derive(Debug, PartialEq)]
enum Said {
    /// Sessions waiting, sessions taken, calls at once.
    Start(usize, usize, usize),
    Session {
        n: usize,
        of: usize,
        id: String,
        items: Result<usize, String>,
    },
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

    /// A pass run as `plan` says, with what it said.
    fn run_plan(&self, plan: Plan) -> (Outcome, Vec<Said>) {
        let mut said = vec![];
        let out = run_plan(
            &self.db,
            &self.paths,
            &self.cfg,
            &self.agents(),
            NOW,
            plan,
            &mut |p| {
                said.push(match p {
                    Progress::Start {
                        waiting,
                        takes,
                        parallel,
                    } => Said::Start(waiting, takes, parallel),
                    Progress::Session {
                        n, of, id, items, ..
                    } => Said::Session {
                        // 0: a session that failed before a call, which is not numbered
                        n: n.unwrap_or(0),
                        of,
                        id: id.to_string(),
                        items: items.map_err(String::from),
                    },
                })
            },
        )
        .unwrap();
        (out, said)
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
fn a_session_whose_transcript_changed_without_new_words_is_not_asked_again_and_is_counted() {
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
    let out = e.run();
    assert_eq!((out.read, out.unchanged, out.waiting), (0, 1, 0));
    assert_eq!(e.agent.calls().len(), 1);
    // it was looked at, so it is not looked at again tomorrow
    assert_eq!(e.run().unchanged, 0);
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
fn a_conversation_that_got_shorter_than_what_was_read_is_read_again_whole_with_the_items_so_far() {
    let mut e = Env::new();
    e.write(SID, CWD, &TALK);
    e.run();
    let keys = |e: &Env| -> Vec<String> {
        let mut k: Vec<_> = items::of_session(&e.db.conn, SID)
            .unwrap()
            .into_iter()
            .map(|i| i.key)
            .collect();
        k.sort();
        k
    };
    let before = keys(&e);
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
    // it is read from its first message, and shown what was found, so the model lists that again
    // as it is (`rewrite.rs` has the case where it would word it differently)
    let calls = e.agent.calls();
    assert!(calls[1]
        .2
        .contains("PREVIOUS ITEMS (from the earlier part)\n{"));
    assert!(calls[1].2.contains("### USER (message 1)\nstart over"));
    assert_eq!(e.marker(SID).unwrap().messages, 2);
    // nothing found before is lost, and the new read adds the question it found
    let (decisions, open) = e.standing(SID);
    let said: Vec<_> = decisions.iter().map(|d| d.0.as_str()).collect();
    assert_eq!(said, ["said 1", "said 3", "said 5", "said 7"]);
    assert!(open.iter().any(|o| o.1 == "Fresh. Ready?"), "{open:?}");
    let after = keys(&e);
    assert!(
        before.iter().all(|k| after.contains(k)),
        "{before:?} {after:?}"
    );
    assert_eq!(after.len(), before.len() + 1, "only the new question");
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
        says: Mutex::new(None),
        pace: Pace::default(),
        at_once: AtomicUsize::new(0),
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
