//! `GET /api/tools`: the tool calls of the last days and what each agent carries, for the board's
//! TOOLS view in USAGE.

use super::api::{blocking, open_db, ApiError, ApiResult};
use super::Shared;
use crate::tools::report;
use crate::usage::MAX_DAYS;
use crate::util::now_ms;
use axum::extract::{Query, State};
use axum::Json;
use serde::Deserialize;

#[derive(Deserialize)]
pub(super) struct ToolsQ {
    days: Option<i64>,
}

/// The report (see `docs/api.md`) over `days` local days (default 30, at most 366), made with the
/// settings in the file now, so a quiet origin or an agent switched off in the gear counts at once.
/// The server writes every sentence; the board draws them as they are.
pub(super) async fn api_tools(State(st): State<Shared>, Query(q): Query<ToolsQ>) -> ApiResult {
    let days = q.days.unwrap_or(30);
    if !(1..=MAX_DAYS).contains(&days) {
        return Err(ApiError::bad(format!(
            "days takes a number from 1 to {MAX_DAYS}"
        )));
    }
    blocking(move || {
        let db = open_db(&st)?;
        let r = report::build(
            &db,
            &st.fresh_cfg(),
            days,
            now_ms(),
            &crate::worked::summary::local_offset_ms,
        )?;
        Ok(Json(r.json()))
    })
    .await
}

#[cfg(test)]
mod tests;
