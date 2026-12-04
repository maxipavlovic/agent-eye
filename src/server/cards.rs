//! Routes on one card: detail, move, hide, resume, conversation, and search.

use super::api::{blocking, hidden_set, open_db, resolve, wants_all, ApiError, ApiResult};
use super::card::{card_json, idea_card, load_card, output_json};
use super::Shared;
use crate::conversation;
use crate::ideas;
use crate::model::Column;
use crate::remind;
use crate::resume;
use crate::search;
use crate::util::{head_chars, now_ms};
use axum::extract::{Path, Query, State};
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};

pub(super) async fn api_card(State(st): State<Shared>, Path(id): Path<String>) -> ApiResult {
    let db = open_db(&st)?;
    let now = now_ms();
    if let Some(n) = id.strip_prefix("idea:") {
        let i = n
            .parse::<i64>()
            .ok()
            .and_then(|n| ideas::get(&db, n).ok().flatten())
            .ok_or_else(|| ApiError::not_found("no such idea"))?;
        let mut v = idea_card(&i, &st.agents, &st.cfg, now);
        v["notes"] = json!(i.notes);
        v["prompt"] = json!(i.prompt);
        v["prompts"] = json!([]);
        v["first_prompt"] = Value::Null;
        v["last_assistant_text"] = Value::Null;
        resume_fields(&mut v, &resume::target(&st.cfg, &st.paths));
        return Ok(Json(v));
    }
    let id = resolve(&db, &id)?;
    let s = db
        .session_by_id(&id)?
        .ok_or_else(|| ApiError::not_found("no such session"))?;
    let streams = db.streams_for(&id)?;
    let outputs = db.outputs_for(&id)?;
    let mut v = card_json(&s, &streams, &outputs, now, true, st.card_ctx());
    v["outputs"] = json!(outputs.iter().map(output_json).collect::<Vec<_>>());
    v["topics"] = json!(streams
        .iter()
        .filter(|x| x.kind == "topic")
        .map(
            |t| json!({"key": t.key, "title": t.title.as_deref().unwrap_or(&t.key),
                        "status": t.status, "next": t.detail})
        )
        .collect::<Vec<_>>());
    v["topics_more"] = json!(0);
    let left = crate::loose::list(&db, Some(&id), false)?;
    v["loose"] = json!(left.len());
    v["night_run"] = super::night_routes::run_of_session(&st, &db, &id)?;
    v["loose_ends"] = json!(left
        .iter()
        .map(crate::loose::LooseEnd::to_json)
        .collect::<Vec<_>>());
    v["loose_summary"] = json!(crate::loose::summary_text(&left));
    v["worked"] = json!(crate::worked::summary::of_session(
        &db.conn,
        &id,
        &crate::worked::summary::local_offset_ms
    )?);
    v["usage"] = match crate::usage::report::of_session(&db.conn, &st.cfg.usage, &id)? {
        Some(sum) => crate::usage::report::session_json(&sum),
        None => Value::Null,
    };
    // Stored prompt lines include commands and paste tags; the agent says what is worth showing.
    let readable = |l: &str| st.agents.display_prompt(&s, l);
    let lines = db.prompt_lines(&id)?;
    let shown: Vec<String> = lines.iter().filter_map(|l| readable(l)).collect();
    v["prompts"] = json!(shown
        .iter()
        .skip(shown.len().saturating_sub(10))
        .map(|p| head_chars(p, 400))
        .collect::<Vec<_>>());
    // The stored first prompt can be a command ("/model"); then the first readable line wins.
    let first = s
        .first_prompt
        .as_deref()
        .and_then(readable)
        .or_else(|| lines.iter().find_map(|l| readable(l)));
    v["first_prompt"] = json!(first.as_deref().map(|p| head_chars(p, 600)));
    v["last_assistant_text"] = json!(s
        .last_assistant_text
        .as_deref()
        .map(|p| crate::util::tail_chars(p, 600)));
    resume_fields(&mut v, &resume::target(&st.cfg, &st.paths));
    // A session started from an idea keeps the idea's notes in view.
    v["idea"] = match s.idea_id.map(|n| ideas::get(&db, n)).transpose()?.flatten() {
        Some(i) => json!({"id": i.id, "title": i.title, "notes": i.notes, "prompt": i.prompt}),
        None => Value::Null,
    };
    Ok(Json(v))
}

#[derive(Deserialize)]
pub(super) struct MoveBody {
    column: String,
}

pub(super) async fn api_move(
    State(st): State<Shared>,
    Path(id): Path<String>,
    Json(b): Json<MoveBody>,
) -> ApiResult {
    let db = open_db(&st)?;
    let want = b.column.trim().to_lowercase();
    if let Some(n) = id.strip_prefix("idea:") {
        let n: i64 = n.parse().map_err(|_| ApiError::bad("bad idea id"))?;
        if Column::parse(&want) == Some(Column::Archive) {
            ideas::archive(&db, n)?;
            return Ok(Json(json!({"ok": true})));
        }
        return Err(ApiError::bad(
            "an idea stays in Ideas until you start it; drop it on Archive to remove it",
        ));
    }
    let id = resolve(&db, &id)?;
    let now = now_ms();
    if want == "auto" {
        db.conn.execute(
            "UPDATE session SET column_manual=NULL, column_manual_at=NULL, archived=0 WHERE id=?1",
            [&id],
        )?;
    } else {
        let col = Column::parse(&want)
            .ok_or_else(|| ApiError::bad(format!("unknown column '{}'", b.column)))?;
        match col {
            Column::Ideas => {
                return Err(ApiError::bad("sessions cannot be moved to Ideas"));
            }
            Column::Archive => {
                db.conn.execute(
                    "UPDATE session SET archived=1, column_manual=NULL, column_manual_at=NULL WHERE id=?1",
                    [&id],
                )?;
            }
            c => {
                db.conn.execute(
                    "UPDATE session SET archived=0, column_manual=?2, column_manual_at=?3 WHERE id=?1",
                    rusqlite::params![id, c.as_str(), now],
                )?;
            }
        }
    }
    // putting it somewhere by hand is acting on a reminder that came due
    let finished = matches!(Column::parse(&want), Some(Column::Done | Column::Archive));
    remind::answered(&db, &id, now, finished)?;
    let s = db
        .session_by_id(&id)?
        .ok_or_else(|| ApiError::not_found("no such session"))?;
    Ok(Json(load_card(&db, &s, now, st.card_ctx())?))
}

#[derive(Deserialize)]
pub(super) struct HiddenBody {
    hidden: bool,
}

/// Same as `eye hide` / `eye unhide`: a manual override that beats the rule.
pub(super) async fn api_hidden(
    State(st): State<Shared>,
    Path(id): Path<String>,
    Json(b): Json<HiddenBody>,
) -> ApiResult {
    let db = open_db(&st)?;
    if id.starts_with("idea:") {
        return Err(ApiError::bad(
            "ideas cannot be hidden; archive them instead",
        ));
    }
    let id = resolve(&db, &id)?;
    db.set_hidden(&id, Some(b.hidden))?;
    let s = db
        .session_by_id(&id)?
        .ok_or_else(|| ApiError::not_found("no such session"))?;
    Ok(Json(load_card(&db, &s, now_ms(), st.card_ctx())?))
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub(super) struct ForgetBody {
    /// The person said yes after the page told them what goes.
    confirm: bool,
    /// Also remove the agent's own copy of the transcript.
    transcript: bool,
}

/// Same as `eye forget <id> [--transcript] --yes`, behind the guard and only with `confirm: true`.
pub(super) async fn api_forget(
    State(st): State<Shared>,
    Path(id): Path<String>,
    Json(b): Json<ForgetBody>,
) -> ApiResult {
    use crate::forget::{self, OwnCopy};
    if id.starts_with("idea:") {
        return Err(ApiError::bad(
            "ideas are not forgotten; archive them instead",
        ));
    }
    if !b.confirm {
        return Err(ApiError::bad(
            "forgetting needs the person's confirmation (confirm: true)",
        ));
    }
    blocking(move || {
        let db = open_db(&st)?;
        let id = resolve(&db, &id)?;
        let s = db
            .session_by_id(&id)?
            .ok_or_else(|| ApiError::not_found("no such session"))?;
        if forget::is_open(&s) {
            return Err(ApiError::conflict(
                "open_now",
                "this session is open now: close it first",
            ));
        }
        let done = forget::forget(&db, &st.paths, &st.cfg, &st.agents, &[s], b.transcript)?;
        let o = &done.outcomes[0];
        let (own, detail) = match &o.own {
            OwnCopy::Kept => ("kept", vec![]),
            OwnCopy::Removed(g) => ("removed", g.clone()),
            OwnCopy::Unsupported(w) => ("unsupported", vec![w.clone()]),
            OwnCopy::Failed(e) => ("failed", vec![e.clone()]),
        };
        if !o.forgotten {
            return Err(ApiError::conflict(
                "not_done",
                detail.first().cloned().unwrap_or_default(),
            ));
        }
        Ok(Json(serde_json::json!({
            "ok": true, "id": o.id, "agent_copy": own, "detail": detail,
        })))
    })
    .await
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub(super) struct ResumeBody {
    dry_run: Option<bool>,
    /// Branch a new session from this one (`--fork-session`).
    fork: Option<bool>,
}

/// What Resume will do on this machine, for the card detail: `resume_mode` (`iterm`, `terminal` or
/// `copy`) and `resume_terminal` (the Linux terminal's name, or null).
fn resume_fields(v: &mut Value, target: &resume::Target) {
    v["resume_mode"] = json!(target.mode().as_str());
    v["resume_terminal"] = json!(target.terminal());
}

pub(super) fn plan_json(p: &resume::Plan) -> Value {
    json!({"dry_run": true, "mode": p.mode().as_str(), "terminal": p.target.terminal(),
           "command": p.command, "applescript": p.applescript})
}

pub(super) async fn api_resume(
    State(st): State<Shared>,
    Path(id): Path<String>,
    body: Option<Json<ResumeBody>>,
) -> ApiResult {
    let db = open_db(&st)?;
    let id = resolve(&db, &id)?;
    let s = db
        .session_by_id(&id)?
        .ok_or_else(|| ApiError::not_found("no such session"))?;
    let b = body.map(|Json(b)| b).unwrap_or_default();
    let dry = b.dry_run.unwrap_or(true);
    let fork = b.fork.unwrap_or(false);
    if s.kind.as_deref() == Some("history_only") {
        return Err(ApiError::bad("this session has no transcript to resume"));
    }
    let (agent, cwd) = st.agents.runnable(&s).map_err(ApiError::bad)?;
    let cwd = cwd.to_string();
    let line = if fork {
        st.agents
            .fork_line(&s)
            .ok_or_else(|| ApiError::bad(format!("{} cannot fork a session", agent.name())))?
    } else {
        st.agents
            .resume_line(&s)
            .ok_or_else(|| ApiError::bad("this session has no resume command"))?
    };
    let plan = resume::plan_command(line, &resume::target(&st.cfg, &st.paths));
    let mut v = plan_json(&plan);
    if !dry {
        // restoring a transcript reads files and opening a tab or copying runs a program: neither on the async threads
        let note = blocking(move || {
            crate::night::outside::check_cwd(&db, &cwd)
                .map_err(|e| ApiError::bad(format!("{e:#}")))?;
            crate::archive::restore_if_missing(&db, &st.paths, &st.agents, &s)
                .map_err(|e| ApiError::bad(format!("{e:#}")))?;
            resume::execute(&plan).map_err(|e| ApiError::bad(format!("{e:#}")))
        })
        .await?;
        v["dry_run"] = json!(false);
        v["note"] = json!(note);
    }
    Ok(Json(v))
}

#[derive(Deserialize)]
pub(super) struct ConversationQ {
    limit: Option<usize>,
    before: Option<usize>,
}

pub(super) async fn api_conversation(
    State(st): State<Shared>,
    Path(id): Path<String>,
    Query(q): Query<ConversationQ>,
) -> ApiResult {
    let db = open_db(&st)?;
    if id.starts_with("idea:") {
        return Err(ApiError::bad("ideas have no conversation"));
    }
    let id = resolve(&db, &id)?;
    let s = db
        .session_by_id(&id)?
        .ok_or_else(|| ApiError::not_found("no such session"))?;
    let limit = q
        .limit
        .unwrap_or(conversation::DEFAULT_LIMIT)
        .clamp(1, conversation::MAX_LIMIT);
    let agent = st.agents.of_session(&s).ok_or_else(|| {
        ApiError::not_found(format!(
            "the agent of this session ({}) is not enabled",
            s.agent
        ))
    })?;
    // The causes name the transcript's path: they go to the log, not to the answer
    let all = conversation::read(&s, &st.paths, agent.as_ref()).map_err(|e| {
        ApiError::not_found("the conversation of this session cannot be read").because(&e)
    })?;
    Ok(Json(conversation::page(&all, limit, q.before).to_json()))
}

#[derive(Deserialize)]
pub(super) struct ExportQ {
    format: Option<String>,
}

/// One session as a download: a self-contained HTML page (or Markdown with `format=md`), secrets
/// masked, made from the archive copy when the agent deleted the transcript.
pub(super) async fn api_export(
    State(st): State<Shared>,
    Path(id): Path<String>,
    Query(q): Query<ExportQ>,
) -> Result<axum::response::Response, ApiError> {
    use crate::pack::{export_session, Format};
    use axum::http::header;
    use axum::response::IntoResponse;
    let (format, mime) = match q.format.as_deref().unwrap_or("html") {
        "html" => (Format::Html, "text/html; charset=utf-8"),
        "md" => (Format::Markdown, "text/markdown; charset=utf-8"),
        other => {
            return Err(ApiError::bad(format!(
                "unknown format '{other}' (html or md)"
            )))
        }
    };
    let db = open_db(&st)?;
    if id.starts_with("idea:") {
        return Err(ApiError::bad("ideas have no conversation to export"));
    }
    let id = resolve(&db, &id)?;
    let quiet = st.card_ctx().quiet;
    let (name, text) = export_session(&db, &st.paths, &st.agents, &id, quiet, format)?;
    Ok((
        [
            (header::CONTENT_TYPE, mime.to_string()),
            (
                header::CONTENT_DISPOSITION,
                format!("attachment; filename=\"{name}\""),
            ),
            (header::CACHE_CONTROL, "no-store".to_string()),
            (header::X_CONTENT_TYPE_OPTIONS, "nosniff".to_string()),
            (
                header::CONTENT_SECURITY_POLICY,
                "default-src 'none'; style-src 'unsafe-inline'; sandbox".to_string(),
            ),
        ],
        text,
    )
        .into_response())
}

#[derive(Deserialize)]
pub(super) struct SearchQ {
    q: Option<String>,
    limit: Option<usize>,
    all: Option<String>,
}

pub(super) async fn api_search(State(st): State<Shared>, Query(q): Query<SearchQ>) -> ApiResult {
    let db = open_db(&st)?;
    let words: Vec<String> =
        q.q.unwrap_or_default()
            .split_whitespace()
            .map(String::from)
            .collect();
    if !search::has_terms(&words) {
        return Ok(Json(json!({"results": []})));
    }
    let now = now_ms();
    let cfg = st.fresh_cfg();
    let cx = st.card_ctx_with(&cfg);
    let hidden = hidden_set(&db, &cfg, wants_all(&q.all))?;
    let hits = search::find_without(
        &db,
        &words,
        q.limit.unwrap_or(30).clamp(1, 100),
        true,
        &hidden,
        cx.quiet,
        now,
    )?;
    let mut out = vec![];
    for h in &hits {
        out.push(json!({
            "card": load_card(&db, &h.session, now, cx)?,
            "snippet": h.snippet,
            // `score` keeps 0.2's order (lower is better); `relevance` is the same number turned around
            "score": -h.score,
            "relevance": h.score,
        }));
    }
    Ok(Json(json!({"results": out})))
}

#[cfg(test)]
mod tests;
