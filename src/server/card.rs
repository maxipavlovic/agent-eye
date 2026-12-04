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
mod tests;
