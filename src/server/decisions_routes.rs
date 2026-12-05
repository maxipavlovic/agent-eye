//! `GET /api/decisions`: the log `eye decisions --json` prints, for the board's DECISIONS view.
//! One function makes both (`decisions::build`), so the board and the command never disagree.

use super::api::{blocking, open_db, ApiError, ApiResult};
use super::Shared;
use crate::decisions::{self, Options};
use crate::search::query;
use crate::util::now_ms;
use axum::extract::{Query, State};
use axum::Json;
use serde::Deserialize;

#[derive(Deserialize)]
pub(super) struct DecisionsQ {
    /// Words an item must match, as typed.
    q: Option<String>,
    open: Option<String>,
    all: Option<String>,
    project: Option<String>,
    limit: Option<usize>,
}

/// `?open=1` and the like: on for `1` and `true`.
fn on(v: &Option<String>) -> bool {
    matches!(v.as_deref(), Some("1" | "true"))
}

/// The log of every project (the folder the server runs in is no project to go by), newest first,
/// the open questions after the decisions. The settings are read from the file now, so a quiet
/// origin or an excluded folder counts at once. Every label and day is the server's own text.
pub(super) async fn api_decisions(
    State(st): State<Shared>,
    Query(q): Query<DecisionsQ>,
) -> ApiResult {
    let limit = q.limit.unwrap_or(decisions::DEFAULT_LIMIT);
    if !(1..=decisions::MAX_LIMIT).contains(&limit) {
        return Err(ApiError::bad(format!(
            "limit takes a number from 1 to {}",
            decisions::MAX_LIMIT
        )));
    }
    let words: Vec<String> =
        q.q.as_deref()
            .unwrap_or("")
            .split_whitespace()
            .map(String::from)
            .collect();
    if !words.is_empty() && query::parse(&words).is_empty() {
        return Err(ApiError::bad("nothing to search for in those words"));
    }
    let opts = Options {
        words,
        project: q.project.filter(|p| !p.trim().is_empty()),
        open: on(&q.open),
        all: on(&q.all),
        everywhere: true,
        limit,
    };
    blocking(move || {
        let db = open_db(&st)?;
        let log = decisions::build(&db, &st.fresh_cfg(), &opts, None, now_ms())?;
        Ok(Json(log.to_json()))
    })
    .await
}

#[cfg(test)]
mod tests;
