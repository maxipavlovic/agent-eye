//! `GET /api/memory`: how full each agent's memory is and what in it is unused, stale, oversized
//! or repeated, for the board. It reports what the daemon has read and stored, and reads nothing
//! itself: the daemon looks at the memory every few minutes.

use super::api::{blocking, open_db, ApiResult};
use super::Shared;
use crate::memory::{self, Options};
use crate::util::now_ms;
use axum::extract::State;
use axum::Json;

/// The report (see `docs/api.md`): every store of every followed agent, the sentences about it
/// written by the server, and the agents that keep none.
pub(super) async fn api_memory(State(st): State<Shared>) -> ApiResult {
    blocking(move || {
        let db = open_db(&st)?;
        let r = memory::build(&db, &st.agents, now_ms(), Options { refresh: false })?;
        Ok(Json(r.json()))
    })
    .await
}
