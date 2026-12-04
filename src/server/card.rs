//! The JSON of a card: one session or idea as the board and the detail view show it.

use crate::activity;
use crate::agents::{self, Agents};
use crate::asked::Stored;
use crate::columns;
use crate::config::{Config, UserCfg};
use crate::db::Db;
use crate::decisions::items::{Item, Kind, Status};
use crate::decisions::shown;
use crate::folder::{self, FolderState};
use crate::model::{Column, Idea, Output, Session, Stream};
use crate::quiet::Quiet;
use crate::remind;
use crate::util::{head_chars, home_rel};
use anyhow::Result;
use serde_json::{json, Value};
use std::collections::HashMap;

pub(super) const MAX_JIRA_ON_CARD: usize = 3;

pub(super) const MAX_TOPICS_ON_CARD: usize = 5;

// ---------- cards ----------

pub(super) fn status_of(s: &Stream) -> &str {
    s.status.as_deref().unwrap_or("")
}

pub(super) fn clean_branch(b: &Option<String>) -> Option<&str> {
    b.as_deref().filter(|b| !b.is_empty() && *b != "HEAD")
}

pub(super) fn output_json(o: &Output) -> Value {
    json!({"kind": o.kind, "value": o.value, "url": o.url, "title": o.title})
}

pub(super) fn stream_json(s: &Stream) -> Value {
    let mut v = json!({
        "kind": s.kind, "key": s.key, "title": s.title, "status": s.status,
        "detail": s.detail, "link": s.link
    });
    // a question the agent asked: what it came to in words, your note and when
    if let Some(q) = crate::asked::Stored::of(s) {
        v["pick"] = json!(q.pick());
        v["note"] = json!(q.note);
        v["at"] = json!(q.at);
    }
    // what the nightly pass found: the words it rests on are `detail`, and when it was decided, or
    // for a question when it was last seen open
    if s.kind == Kind::Decision.as_str() || s.kind == Kind::Question.as_str() {
        v["at"] = json!(s.updated_at);
    }
    v
}

/// Does the board's panel list this stream? An earlier state of a decision that was reversed is
/// kept in the database and shown nowhere.
fn is_listed(s: &Stream) -> bool {
    s.status.as_deref() != Some(Status::Superseded.as_str())
}

/// Outputs for a card face: PRs, artifacts, at most 3 Jira keys, one folder, in that order.
/// Jira keys that also appear in the title, branch or a PR are preferred.
pub(super) fn card_outputs(s: &Session, outputs: &[Output]) -> Vec<Value> {
    let mut hay = format!(
        "{} {}",
        s.title.as_deref().unwrap_or(""),
        clean_branch(&s.git_branch).unwrap_or("")
    );
    for o in outputs.iter().filter(|o| o.kind == "pr") {
        hay.push(' ');
        hay.push_str(&o.value);
        hay.push(' ');
        hay.push_str(o.url.as_deref().unwrap_or(""));
    }
    let hay = hay.to_uppercase();
    let (mut preferred, mut rest): (Vec<&Output>, Vec<&Output>) = outputs
        .iter()
        .filter(|o| o.kind == "jira")
        .partition(|o| hay.contains(&o.value.to_uppercase()));
    preferred.append(&mut rest);
    let jira = preferred.into_iter().take(MAX_JIRA_ON_CARD);
    let of = |k: &'static str| outputs.iter().filter(move |o| o.kind == k);
    of("pr")
        .take(3)
        .chain(of("artifact").take(3))
        .chain(jira)
        .chain(of("folder").take(1))
        .map(output_json)
        .collect()
}

pub(super) fn count_by_kind(outputs: &[Output]) -> Value {
    let mut m: HashMap<&str, usize> = HashMap::new();
    for o in outputs {
        *m.entry(o.kind.as_str()).or_default() += 1;
    }
    json!(m)
}

pub(super) fn effective_manual(s: &Session) -> Option<Column> {
    if s.archived {
        return None;
    }
    let c = s.column_manual.as_deref().and_then(Column::parse)?;
    (s.column_manual_at.unwrap_or(0) >= s.last_activity_at.unwrap_or(0)).then_some(c)
}

/// `detail` keeps every stream; board cards carry only topics (sub-agents are counted).
/// What a card needs from the config and the agents.
#[derive(Clone, Copy)]
pub struct CardCtx<'a> {
    pub user: &'a UserCfg,
    pub agents: &'a Agents,
    /// The origins `[board] quiet` keeps quiet, as the file says now.
    pub quiet: Quiet,
}

/// The background tasks of a session as the API shows them, each with its line of text.
fn background_json(s: &Session, now: i64) -> Vec<Value> {
    activity::tasks(s, now)
        .into_iter()
        .map(|t| {
            json!({"id": t.id, "kind": t.kind, "label": t.label, "started_at": t.started_at,
                   "line": activity::task_line(t, now)})
        })
        .collect()
}

/// The loops of a session as the API shows them, each with its line of text.
fn loops_json(s: &Session, now: i64) -> Vec<Value> {
    activity::loops(s, now)
        .into_iter()
        .map(|l| {
            json!({"kind": l.kind, "schedule": l.schedule, "next_at": l.next_run(now),
                   "prompt": l.prompt, "line": activity::loop_line(l, now)})
        })
        .collect()
}

/// The card of a session; `detail` adds all streams and outputs.
pub fn card_json(
    s: &Session,
    streams: &[Stream],
    outputs: &[Output],
    now: i64,
    detail: bool,
    cx: CardCtx,
) -> Value {
    let has_outputs = !outputs.is_empty();
    let input = columns::Input::from_session(s, has_outputs, now, cx.quiet);
    let column = columns::compute(&input);
    let mut auto_in = input.clone();
    auto_in.column_manual = None;
    let auto_column = columns::compute(&auto_in);
    let children: Vec<&Stream> = streams.iter().filter(|x| x.kind == "child").collect();
    let child_done = children.iter().filter(|c| status_of(c) == "done").count();
    let topics: Vec<&Stream> = streams.iter().filter(|x| x.kind == "topic").collect();
    let topics_json: Vec<Value> = topics
        .iter()
        .take(MAX_TOPICS_ON_CARD)
        .map(|t| {
            json!({"key": t.key, "title": t.title.as_deref().unwrap_or(&t.key),
                   "status": t.status, "next": t.detail})
        })
        .collect();
    let (state, state_source) = match (&s.state_line, &s.recap) {
        (Some(v), _) if !v.trim().is_empty() => (Some(v.clone()), "summary"),
        (_, Some(r)) if !r.trim().is_empty() => (Some(head_chars(r.trim(), 220)), "recap"),
        _ => (None, "none"),
    };
    let title = s
        .title
        .clone()
        .or_else(|| s.first_prompt.as_deref().map(|p| head_chars(p, 80)))
        .unwrap_or_else(|| "(untitled)".into());
    let remind = remind::of_session(s, now);
    let resume_cmd = cx.agents.resume_line(s);
    // a question the agent asked and nobody answered is listed with the agent's questions: the
    // open question the pass found that repeats it is neither listed again nor counted
    let asked: Vec<Stored> = streams.iter().filter_map(Stored::of).collect();
    let repeats = |x: &Stream| Item::of(x).is_some_and(|i| shown::repeats_asked(&i, &asked));
    // the questions the nightly pass found open: part of why a card is in Needs you, never a
    // reason to put it there
    let open_questions = streams
        .iter()
        .filter(|x| {
            x.kind == Kind::Question.as_str() && x.status.as_deref() == Some(Status::Open.as_str())
        })
        .filter(|x| !repeats(x))
        .count();
    let resumable = s.kind.as_deref() != Some("history_only") && resume_cmd.is_some();
    let agent_id = if s.agent.is_empty() {
        agents::LEGACY_ID
    } else {
        &s.agent
    };
    let mut card = json!({
        "id": s.id,
        "agent": agent_id,
        "agent_name": cx.agents.short_name(agent_id),
        "title": title,
        "folder": s.cwd.as_deref().map(home_rel),
        "repo": s.repo_root.as_deref().map(home_rel),
        "branch": clean_branch(&s.git_branch),
        "origin": s.origin,
        "origin_raw": s.origin_raw,
        "column": column.as_str(),
        "auto_column": auto_column.as_str(),
        "manual": effective_manual(s).is_some(),
        "last_activity_at": s.last_activity_at,
        "started_at": s.started_at,
        "state": state,
        "state_source": state_source,
        "next": s.next_line().map(|n| cx.user.as_you(&n)),
        "blocked": s.blocked(),
        "ai_status": s.ai_status,
        "recap": s.recap,
        "live_status": s.live_status,
        "activity": activity::summary(s, now),
        "background": background_json(s, now),
        "loops": loops_json(s, now),
        "remote_url": activity::remote_url(s),
        "kind": s.kind,
        "streams": streams.iter().filter(|x| (detail || x.kind == "topic") && is_listed(x) && !repeats(x)).map(stream_json).collect::<Vec<_>>(),
        "outputs": card_outputs(s, outputs),
        "output_counts": count_by_kind(outputs),
        "topics": topics_json,
        "topics_more": topics.len().saturating_sub(MAX_TOPICS_ON_CARD),
        "resume_cmd": if resumable { json!(resume_cmd) } else { Value::Null },
        "resumable": resumable,
        "parent_id": s.parent_session_id,
        "child_count": children.len(),
        "child_done": child_done,
        "prompt_count": s.prompt_count,
        "tokens": s.tokens.as_ref().map(|t| t.to_json()),
        "remind_at": remind.as_ref().map(|r| r.at),
        "remind_note": remind.as_ref().and_then(|r| r.note.as_deref()),
        "remind_due": remind.as_ref().is_some_and(|r| r.due),
    });
    if column == Column::NeedsYou && open_questions > 0 {
        card["open_questions"] =
            json!({"count": open_questions, "text": shown::open_text(open_questions)});
    }
    card
}

/// The card of an idea. One whose reminder is due is in Needs you, still an idea card.
pub(super) fn idea_card(i: &Idea, agents: &Agents, cfg: &Config, now: i64) -> Value {
    let remind = remind::of_idea(i, now);
    let due = remind.as_ref().is_some_and(|r| r.due);
    let column = if due { Column::NeedsYou } else { Column::Ideas };
    let folder = i
        .folder
        .as_deref()
        .map(|f| folder::classify(cfg.folder_root().as_deref(), f));
    let mut card = json!({
        "id": format!("idea:{}", i.id),
        "idea_id": i.id,
        "agent": i.agent,
        "agent_name": agents.resolve(i.agent.as_deref()).map(|a| a.short_name()),
        "title": i.title,
        "folder": i.folder.as_deref().map(home_rel),
        "column": column.as_str(), "auto_column": column.as_str(), "manual": false,
        "last_activity_at": i.created_at, "started_at": i.created_at,
        "state": i.notes, "state_source": "idea", "next": null, "ai_status": null, "recap": null,
        "has_prompt": i.prompt.is_some(),
        "kind": "idea", "streams": [], "outputs": [], "output_counts": {}, "topics": [],
        "topics_more": 0, "child_count": 0, "child_done": 0, "prompt_count": 0,
        "resumable": false, "resume_cmd": null, "branch": null, "repo": null,
        "live_status": null, "activity": null, "background": [], "loops": [], "remote_url": null,
        "parent_id": null, "from_session_id": i.from_session_id, "tokens": null,
        "remind_at": remind.as_ref().map(|r| r.at),
        "remind_note": remind.as_ref().and_then(|r| r.note.as_deref()),
        "remind_due": due,
    });
    if let Some(f) = folder {
        card["folder_state"] = json!(f.code());
        card["folder_creatable"] = json!(f == FolderState::Missing { creatable: true });
        card["folder_note"] = json!(f.note());
    }
    card
}

pub(super) fn load_card(db: &Db, s: &Session, now: i64, cx: CardCtx) -> Result<Value> {
    let mut card = card_json(
        s,
        &db.streams_for(&s.id)?,
        &db.outputs_for(&s.id)?,
        now,
        false,
        cx,
    );
    card["loose"] = json!(crate::loose::list(db, Some(&s.id), false)?.len());
    if let Some(n) = super::board::night_chips(db)?.get(&s.id) {
        card["night"] = n.clone();
    }
    Ok(card)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Config;
    use crate::ideas;
    use crate::server::test_support::*;
    use crate::util::now_ms;
    use crate::worked::WorkEvent;

    #[tokio::test]
    async fn state_source_names_where_the_state_comes_from() {
        let e = env();
        add_session(&e.db, "cccccccc-1", "Written", None, 3, now_ms());
        add_session(&e.db, "cccccccc-2", "Recap only", None, 3, now_ms());
        e.db.conn
            .execute(
                "UPDATE session SET state_line=NULL, recap='Goal: x. Next: y.' WHERE id='cccccccc-2'",
                [],
            )
            .unwrap();
        add_session(&e.db, "cccccccc-3", "Nothing", None, 3, now_ms());
        e.db.conn
            .execute(
                "UPDATE session SET state_line=NULL WHERE id='cccccccc-3'",
                [],
            )
            .unwrap();
        for (id, source) in [
            ("cccccccc-1", "summary"),
            ("cccccccc-2", "recap"),
            ("cccccccc-3", "none"),
        ] {
            let (_, c) = call(&e, req("GET", &format!("/api/cards/{id}"), None)).await;
            assert_eq!(c["state_source"], source, "{id}");
        }
    }

    #[tokio::test]
    async fn the_panel_lists_the_questions_the_agent_asked_and_the_board_card_does_not() {
        use crate::agents::{Asked, AskedStatus};
        let e = env();
        add_session(&e.db, "dddddddd-1", "Asked", Some("needs_you"), 3, now_ms());
        let ask = |key: &str, status, answers: &[&str], note: Option<&str>| Asked {
            key: key.into(),
            ts: 1_000,
            answered_at: (status != AskedStatus::Open).then_some(2_000),
            question: format!("Question {key}?"),
            header: String::new(),
            answers: answers.iter().map(|a| a.to_string()).collect(),
            note: note.map(String::from),
            status,
        };
        let items = [
            ask("t1:0", AskedStatus::Answered, &["One", "Two"], Some("why")),
            ask("t2:0", AskedStatus::Declined, &[], None),
            ask("t3:0", AskedStatus::Open, &[], None),
        ];
        crate::asked::store::record(&e.db.conn, "dddddddd-1", &items, true).unwrap();

        let (_, c) = call(&e, req("GET", "/api/cards/dddddddd-1", None)).await;
        let asked: Vec<&Value> = c["streams"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|s| s["kind"] == "asked")
            .collect();
        let said: Vec<(&str, &str, Option<&str>, i64)> = asked
            .iter()
            .map(|s| {
                (
                    s["status"].as_str().unwrap(),
                    s["pick"].as_str().unwrap(),
                    s["note"].as_str(),
                    s["at"].as_i64().unwrap(),
                )
            })
            .collect();
        assert_eq!(
            said,
            [
                ("answered", "One; Two", Some("why"), 2_000),
                ("declined", "turned down", None, 2_000),
                ("open", "no answer yet", None, 1_000),
            ]
        );
        assert_eq!(asked[0]["title"], "Question t1:0?");
        // the board's card carries topics only
        let (_, b) = call(&e, req("GET", "/api/board", None)).await;
        let card = &b["columns"][2]["cards"][0];
        assert_eq!(card["id"], "dddddddd-1");
        assert!(card["streams"].as_array().unwrap().is_empty());
    }

    /// What the pass would have stored for a session: two decisions (one reversed), a question
    /// still open and one that is settled.
    fn found(e: &Env, sid: &str, open: usize) {
        use crate::decisions::items::{put, Item, Kind, Status};
        let item = |kind, key: &str, status, at| Item {
            kind,
            key: key.into(),
            text: format!("text of {key}"),
            quote: format!("words of {key}"),
            status,
            at,
        };
        let mut rows = vec![
            item(Kind::Decision, "d1", Status::Accepted, 3_000),
            item(Kind::Decision, "d1~1", Status::Superseded, 1_000),
            item(Kind::Decision, "d2", Status::Deferred, 4_000),
            item(Kind::Question, "q0", Status::Resolved, 2_000),
        ];
        rows.extend(
            (1..=open).map(|i| item(Kind::Question, &format!("q{i}"), Status::Open, 5_000)),
        );
        put(&e.db.conn, sid, &rows).unwrap();
    }

    #[tokio::test]
    async fn the_panel_lists_what_the_nightly_pass_found_and_the_board_card_does_not() {
        let e = env();
        add_session(&e.db, "eeeeeeee-1", "Read", Some("done"), 3, now_ms());
        found(&e, "eeeeeeee-1", 2);
        let (_, c) = call(&e, req("GET", "/api/cards/eeeeeeee-1", None)).await;
        let found: Vec<(String, String, String, String, i64)> = c["streams"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|s| s["kind"] == "decision" || s["kind"] == "question")
            .map(|s| {
                (
                    s["kind"].as_str().unwrap().into(),
                    s["title"].as_str().unwrap().into(),
                    s["status"].as_str().unwrap().into(),
                    s["detail"].as_str().unwrap().into(),
                    s["at"].as_i64().unwrap(),
                )
            })
            .collect();
        // an earlier state of a reversed decision is kept in the database and not sent
        let want = |kind: &str, key: &str, status: &str, at: i64| {
            (
                kind.into(),
                format!("text of {key}"),
                status.into(),
                format!("words of {key}"),
                at,
            )
        };
        assert_eq!(
            found,
            [
                want("question", "q0", "resolved", 2_000),
                want("decision", "d1", "accepted", 3_000),
                want("question", "q1", "open", 5_000),
                want("decision", "d2", "deferred", 4_000),
                want("question", "q2", "open", 5_000),
            ]
        );
        let (_, b) = call(&e, req("GET", "/api/board", None)).await;
        let board = serde_json::to_string(&b).unwrap();
        assert!(
            !board.contains("words of d1") && !board.contains("text of q1"),
            "the board's card carries topics only"
        );
    }

    #[tokio::test]
    async fn an_unanswered_question_of_the_agent_is_in_the_panel_once_and_counted_once() {
        use crate::agents::{Asked, AskedStatus};
        use crate::decisions::items::{put, Item, Kind, Status};
        let e = env();
        add_session(&e.db, "abababab-1", "Twice", Some("needs_you"), 3, now_ms());
        let asked = Asked {
            key: "t1:0".into(),
            ts: 1_000,
            answered_at: None,
            question: "How many retries before giving up?".into(),
            header: String::new(),
            answers: vec![],
            note: None,
            status: AskedStatus::Open,
        };
        crate::asked::store::record(&e.db.conn, "abababab-1", &[asked], true).unwrap();
        // the pass lists it as an open question too, beside one of its own
        let item = |key: &str, text: &str, quote: &str| Item {
            kind: Kind::Question,
            key: key.into(),
            text: text.into(),
            quote: quote.into(),
            status: Status::Open,
            at: 5_000,
        };
        let rows = [
            item(
                "q1",
                "How many retries before giving up?",
                "How many retries",
            ),
            item("q2", "Who rotates the signing key?", "who rotates the key"),
        ];
        put(&e.db.conn, "abababab-1", &rows).unwrap();

        let (_, c) = call(&e, req("GET", "/api/cards/abababab-1", None)).await;
        let titles = |kind: &str| -> Vec<String> {
            c["streams"]
                .as_array()
                .unwrap()
                .iter()
                .filter(|s| s["kind"] == kind)
                .map(|s| s["title"].as_str().unwrap().to_string())
                .collect()
        };
        assert_eq!(titles("asked"), ["How many retries before giving up?"]);
        assert_eq!(titles("question"), ["Who rotates the signing key?"]);
        assert_eq!(c["open_questions"]["count"], 1);
        // once it is answered it is no open question, and the pass's copy of it is listed again
        // until the next read settles it
        let answered = Asked {
            key: "t1:0".into(),
            ts: 1_000,
            answered_at: Some(2_000),
            question: "How many retries before giving up?".into(),
            header: String::new(),
            answers: vec!["5".into()],
            note: None,
            status: AskedStatus::Answered,
        };
        crate::asked::store::record(&e.db.conn, "abababab-1", &[answered], false).unwrap();
        let (_, c) = call(&e, req("GET", "/api/cards/abababab-1", None)).await;
        assert_eq!(c["open_questions"]["count"], 2);
    }

    #[tokio::test]
    async fn open_questions_are_the_reason_text_of_a_needs_you_card_and_move_nothing() {
        let e = env();
        // the same two open questions on a session that needs you and on one that does not
        add_session(&e.db, "ffffffff-1", "Needs", Some("needs_you"), 3, now_ms());
        add_session(&e.db, "ffffffff-2", "Done", Some("done"), 3, now_ms());
        add_session(
            &e.db,
            "ffffffff-3",
            "Needs, no questions",
            Some("needs_you"),
            3,
            now_ms(),
        );
        let column = |c: &Value| c["column"].as_str().unwrap().to_string();
        let (_, before) = call(&e, req("GET", "/api/cards/ffffffff-2", None)).await;
        found(&e, "ffffffff-1", 2);
        found(&e, "ffffffff-2", 2);
        let (_, one) = call(&e, req("GET", "/api/cards/ffffffff-1", None)).await;
        assert_eq!(column(&one), "needs_you");
        assert_eq!(
            one["open_questions"],
            json!({"count": 2, "text": "2 questions still open"})
        );
        let (_, two) = call(&e, req("GET", "/api/cards/ffffffff-2", None)).await;
        assert_eq!(
            column(&two),
            column(&before),
            "open questions put no card in Needs you"
        );
        assert_eq!(column(&two), "done");
        assert!(two.get("open_questions").is_none());
        let (_, three) = call(&e, req("GET", "/api/cards/ffffffff-3", None)).await;
        assert!(three.get("open_questions").is_none());
        // one question reads in the singular, and the board's card says it too
        e.db.conn
            .execute(
                "DELETE FROM stream WHERE session_id='ffffffff-1' AND key='q2'",
                [],
            )
            .unwrap();
        let (_, b) = call(&e, req("GET", "/api/board", None)).await;
        let card = b["columns"]
            .as_array()
            .unwrap()
            .iter()
            .flat_map(|c| c["cards"].as_array().unwrap())
            .find(|c| c["id"] == "ffffffff-1")
            .unwrap();
        assert_eq!(card["open_questions"]["text"], "1 question still open");
        assert_eq!(b["columns"][2]["id"], "needs_you");
    }

    #[tokio::test]
    async fn a_stopped_session_says_what_it_asks() {
        let e = env();
        add_session(&e.db, "bbbbbbbb-1", "Blocked", None, 3, now_ms());
        e.db.conn
            .execute(
                "UPDATE session SET live_status='waiting', waiting_since=1, waiting_note='answer: Which repo?',
                 waiting_prompt=1, next_step='Sam: later' WHERE id='bbbbbbbb-1'",
                [],
            )
            .unwrap();
        let (_, c) = call(&e, req("GET", "/api/cards/bbbbbbbb-1", None)).await;
        assert_eq!(
            (c["next"].as_str(), c["blocked"].as_bool()),
            (Some("You: answer: Which repo?"), Some(true))
        );
        // a finished reply that asks something waits on you without blocking
        e.db.conn
            .execute(
                "UPDATE session SET waiting_prompt=0 WHERE id='bbbbbbbb-1'",
                [],
            )
            .unwrap();
        let (_, c) = call(&e, req("GET", "/api/cards/bbbbbbbb-1", None)).await;
        assert_eq!(
            (c["next"].as_str(), c["blocked"].as_bool()),
            (Some("You: answer: Which repo?"), Some(false))
        );
        e.db.conn
            .execute(
                "UPDATE session SET live_status='busy' WHERE id='bbbbbbbb-1'",
                [],
            )
            .unwrap();
        let (_, c) = call(&e, req("GET", "/api/cards/bbbbbbbb-1", None)).await;
        assert_eq!(
            (c["next"].as_str(), c["blocked"].as_bool()),
            (Some("Sam: later"), Some(false))
        );
    }

    #[tokio::test]
    async fn the_configured_user_name_shows_as_you() {
        let cfg = Config::parse("[user]\nname = \"Sam\"").unwrap();
        let e = env_cfg(cfg);
        add_session(&e.db, "cccccccc-1", "Named", Some("paused"), 3, now_ms());
        e.db.conn
            .execute(
                "UPDATE session SET next_step='Sam: review the PR' WHERE id='cccccccc-1'",
                [],
            )
            .unwrap();
        let (_, c) = call(&e, req("GET", "/api/cards/cccccccc-1", None)).await;
        assert_eq!(c["next"], "You: review the PR");
        e.db.conn
            .execute(
                "UPDATE session SET next_step='Claude: fix it' WHERE id='cccccccc-1'",
                [],
            )
            .unwrap();
        let (_, c) = call(&e, req("GET", "/api/cards/cccccccc-1", None)).await;
        assert_eq!(c["next"], "Claude: fix it");
    }

    #[tokio::test]
    async fn cards_carry_tokens_or_null() {
        let e = env();
        add_session(&e.db, "aaaaaaaa-1", "t", Some("paused"), 1, now_ms());
        add_session(&e.db, "bbbbbbbb-2", "u", Some("paused"), 1, now_ms());
        ideas::add(
            &e.db,
            &ideas::NewIdea {
                title: "i",
                notes: Some("n"),
                folder: Some("/tmp"),
                ..Default::default()
            },
        )
        .unwrap();
        e.db.conn
            .execute(
                "UPDATE session SET tok_in=1000, tok_out=200, tok_cw=30, tok_cr=4, tok_sub=500 WHERE id='aaaaaaaa-1'",
                [],
            )
            .unwrap();
        let want = json!({"input":1000,"output":200,"cache_write":30,"cache_read":4,"total":1734,"subagents_total":500});
        let (_, c) = call(&e, req("GET", "/api/cards/aaaaaaaa-1", None)).await;
        assert_eq!(c["tokens"], want);
        let (_, c) = call(&e, req("GET", "/api/cards/bbbbbbbb-2", None)).await;
        assert!(c["tokens"].is_null());
        let (_, b) = call(&e, req("GET", "/api/board", None)).await;
        let cards: Vec<&Value> = b["columns"]
            .as_array()
            .unwrap()
            .iter()
            .flat_map(|c| c["cards"].as_array().unwrap())
            .collect();
        assert_eq!(cards.len(), 3);
        for c in cards {
            assert!(c.get("tokens").is_some(), "{c}");
            assert_eq!(c["tokens"] == want, c["id"] == "aaaaaaaa-1");
        }
    }

    #[tokio::test]
    async fn the_detail_card_has_the_days_worked_when_they_are_counted() {
        let e = env();
        add_session(&e.db, "aaaaaaaa-1", "Counted", None, 3, now_ms());
        add_session(&e.db, "bbbbbbbb-2", "Not yet", None, 3, now_ms());
        let noon = 1_790_000_000_000 / 86_400_000 * 86_400_000 + 12 * 3_600_000;
        let events = [
            WorkEvent {
                ts: noon,
                prompt: true,
            },
            WorkEvent {
                ts: noon + 600_000,
                prompt: false,
            },
        ];
        crate::worked::store::record(&e.db.conn, "aaaaaaaa-1", &events, true).unwrap();
        let (_, c) = call(&e, req("GET", "/api/cards/aaaaaaaa-1", None)).await;
        let w = &c["worked"];
        assert_eq!(w["active_ms"], 600_000);
        assert_eq!(
            (w["days_count"].clone(), w["span_days"].clone()),
            (json!(1), json!(1))
        );
        assert_eq!(w["days"][0]["prompts"], 1);
        assert_eq!(w["last_at"], noon + 600_000);
        assert_eq!(w["more_days"], 0);
        let (_, c) = call(&e, req("GET", "/api/cards/bbbbbbbb-2", None)).await;
        assert!(c["worked"].is_null());
        let (_, b) = call(&e, req("GET", "/api/board", None)).await;
        assert!(b["columns"][0]["cards"]
            .as_array()
            .unwrap()
            .iter()
            .all(|c| c.get("worked").is_none()));
    }
}
