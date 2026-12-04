//! Tidying memory from the board: plan a tidy for tonight, read its diff when asked, and APPLY or undo
//! it. The run itself is a night run (see `night_routes`); its report and state come in its JSON as
//! `tidy`. Nothing here writes a memory folder except APPLY and undo, and those only after the
//! page asked the person (`confirm: true`). See `docs/night.md` and `docs/api.md`.

use super::api::{blocking, open_db, ApiError, ApiResult};
use super::night_routes::run_json;
use super::Shared;
use crate::memory::tidy::{self, PlanOpts};
use crate::night::{self, Limit};
use crate::util::now_ms;
use axum::extract::{Path, State};
use axum::Json;
use serde::Deserialize;
use serde_json::{json, Value};

#[derive(Deserialize, Default)]
#[serde(default)]
pub(super) struct PlanBody {
    /// The store, by name (`memory index`), or `agent:name`.
    store: Option<String>,
    /// The agent that does the tidying.
    agent: Option<String>,
    /// `30%`, `2M`, `500k`, `90m`, `2h`; empty: none.
    limit: Option<String>,
}

/// `POST /api/memory/tidy`: plan a tidy of one store for tonight.
pub(super) async fn api_tidy_plan(State(st): State<Shared>, Json(b): Json<PlanBody>) -> ApiResult {
    let limit = match b.limit.as_deref().map(str::trim).filter(|l| !l.is_empty()) {
        Some(l) => Some(Limit::parse(l).map_err(|e| ApiError::bad(format!("{e:#}")))?),
        None => None,
    };
    let opts = PlanOpts {
        store: b.store,
        agent: b.agent,
        limit,
    };
    let (run, note) = blocking(move || {
        let db = open_db(&st)?;
        let cfg = st.cfg.fresh(&st.paths.config_path());
        let (run, note) = tidy::plan(&db, &cfg, &st.agents, &opts)
            .map_err(|e| ApiError::bad(format!("{e:#}")))?;
        Ok((run_json(&st, &run, now_ms()), note))
    })
    .await?;
    Ok(Json(json!({"run": run, "note": note})))
}

/// A tidy run of the database, or why not.
fn tidy_run(db: &crate::db::Db, id: i64) -> Result<night::Run, ApiError> {
    let run = night::get(db, id)?.ok_or_else(|| ApiError::not_found("no such run"))?;
    if run.kind != tidy::KIND {
        return Err(ApiError::bad("this run is not a tidy of memory"));
    }
    Ok(run)
}

/// `GET /api/night/:id/diff`: what the copy changed, line by line. It holds the text of memories,
/// so it is built only when the page asks for it.
pub(super) async fn api_tidy_diff(State(st): State<Shared>, Path(id): Path<i64>) -> ApiResult {
    let text = blocking(move || {
        let db = open_db(&st)?;
        let run = tidy_run(&db, id)?;
        tidy::show_diff(&st.paths, &st.agents, &run)
            .map_err(|e| ApiError::conflict("not_done", format!("{e:#}")))
    })
    .await?;
    Ok(Json(json!({"text": text})))
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub(super) struct ApplyBody {
    /// The page asked and the person said yes.
    confirm: bool,
}

/// `POST /api/night/:id/apply`: back up the memory and replace it with the result.
pub(super) async fn api_tidy_apply(
    State(st): State<Shared>,
    Path(id): Path<i64>,
    Json(b): Json<ApplyBody>,
) -> ApiResult {
    if !b.confirm {
        return Err(ApiError::bad(
            "applying a tidy changes your memory and needs the person's confirmation (confirm: true)",
        ));
    }
    let run = blocking(move || {
        let db = open_db(&st)?;
        let run = tidy_run(&db, id)?;
        let (_, state) = tidy::view(&st.paths, &st.agents, &run)
            .ok_or_else(|| ApiError::conflict("not_done", "this run has no tidy record"))?;
        if !state.can_apply {
            return Err(ApiError::conflict(
                "not_done",
                state
                    .why_not
                    .unwrap_or_else(|| "it cannot be applied now".into()),
            ));
        }
        tidy::apply::apply(&st.paths, &st.agents, &run, now_ms())
            .map_err(|e| ApiError::conflict("not_done", format!("{e:#}")))?;
        Ok(run_json(&st, &run, now_ms()))
    })
    .await?;
    Ok(Json(json!({"ok": true, "run": run})))
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub(super) struct UndoBody {
    confirm: bool,
    /// Undo even though the memory changed since APPLY (it is backed up first).
    even_if_changed: bool,
}

/// `POST /api/night/:id/undo`: put back the backup APPLY made.
pub(super) async fn api_tidy_undo(
    State(st): State<Shared>,
    Path(id): Path<i64>,
    Json(b): Json<UndoBody>,
) -> ApiResult {
    if !b.confirm {
        return Err(ApiError::bad(
            "undoing a tidy changes your memory and needs the person's confirmation (confirm: true)",
        ));
    }
    let (run, note): (Value, Option<String>) = blocking(move || {
        let db = open_db(&st)?;
        let run = tidy_run(&db, id)?;
        let u = tidy::apply::undo(&st.paths, &st.agents, &run, b.even_if_changed, now_ms())
            .map_err(|e| ApiError::conflict("not_done", format!("{e:#}")))?;
        Ok((run_json(&st, &run, now_ms()), u.before_undo))
    })
    .await?;
    Ok(Json(json!({"ok": true, "run": run, "kept": note})))
}

#[cfg(test)]
mod tests {
    use crate::memory::testing::{write_store, CANARY};
    use crate::memory::tidy;
    use crate::night;
    use crate::paths::Paths;
    use crate::server::test_support::*;
    use axum::http::StatusCode;
    use serde_json::json;
    use std::path::PathBuf;

    /// An app that plans a Claude night run where its sandbox is missing too (Linux CI has no
    /// socat), as the plan's own tests do.
    fn env() -> Env {
        let mut cfg = crate::config::Config::default();
        cfg.night.allow_unsandboxed = true;
        env_cfg(cfg)
    }

    /// An app whose Claude folder names a made-up memory folder of four notes.
    fn with_memory(e: &Env) -> PathBuf {
        let mem = e._tmp.path().join("memory");
        write_store(
            &mem,
            &[(
                "Notes",
                &[
                    ("a.md", "user"),
                    ("b.md", "feedback"),
                    ("c.md", "project"),
                    ("d.md", "project"),
                ],
            )],
        );
        let claude = e._tmp.path().join("claude");
        std::fs::create_dir_all(&claude).unwrap();
        std::fs::write(
            claude.join("settings.json"),
            json!({"autoMemoryDirectory": mem}).to_string(),
        )
        .unwrap();
        mem
    }

    fn paths(e: &Env) -> Paths {
        Paths {
            home: e._tmp.path().join("home"),
        }
    }

    fn agents(e: &Env) -> crate::agents::Agents {
        crate::agents::enabled(&crate::config::Config::with_claude_dir(
            &e._tmp.path().join("claude"),
        ))
    }

    /// Plan through the API, then do what the night shift does: make the copy, let an agent shorten
    /// one index line in it, measure it, and mark the run done.
    async fn done(e: &Env) -> i64 {
        let (s, v) = call(e, req("POST", "/api/memory/tidy", Some(json!({})))).await;
        assert_eq!(s, StatusCode::OK, "{v}");
        let id = v["run"]["id"].as_i64().unwrap();
        let run = night::get(&e.db, id).unwrap().unwrap();
        let (paths, agents) = (paths(e), agents(e));
        let p = tidy::prepare(&e.db, &paths, &agents, &run, crate::util::now_ms()).unwrap();
        let copy = p.iso.root.join(tidy::COPY);
        let index = std::fs::read_to_string(copy.join("MEMORY.md")).unwrap();
        std::fs::write(
            copy.join("MEMORY.md"),
            index.replace("— zebracanary hook", "—"),
        )
        .unwrap();
        e.db.conn
            .execute(
                "UPDATE night_run SET status='done', worktree=?2, base_ref=?3 WHERE id=?1",
                rusqlite::params![id, p.iso.root.to_string_lossy(), p.iso.base_ref],
            )
            .unwrap();
        let run = night::get(&e.db, id).unwrap().unwrap();
        let (report, stat) = tidy::finish(&paths, &agents, &run);
        e.db.conn
            .execute(
                "UPDATE night_run SET report=?2, diff_stat=?3 WHERE id=?1",
                rusqlite::params![id, report, stat],
            )
            .unwrap();
        id
    }

    #[tokio::test]
    async fn a_tidy_is_planned_from_the_board_and_the_store_says_where_it_stands() {
        let e = env();
        with_memory(&e);
        let (_, m) = call(&e, req("GET", "/api/memory", None)).await;
        assert!(m["stores"][0]["tidy"].is_null());
        let (s, v) = call(
            &e,
            req("POST", "/api/memory/tidy", Some(json!({"limit": "90m"}))),
        )
        .await;
        assert_eq!(s, StatusCode::OK, "{v}");
        assert_eq!(v["run"]["kind"], "memory");
        assert_eq!(v["run"]["status"], "planned");
        assert_eq!(v["run"]["limit"]["kind"], "minutes");
        assert_eq!(
            v["run"]["folder"],
            "Tidy memory: Claude · memory index (global)"
        );
        let (_, m) = call(&e, req("GET", "/api/memory", None)).await;
        assert_eq!(m["stores"][0]["tidy"]["run"], v["run"]["id"]);
        assert_eq!(m["stores"][0]["tidy"]["status"], "planned");
        // one at a time, and a bad store or limit is refused with the reason
        let (s, v) = call(&e, req("POST", "/api/memory/tidy", Some(json!({})))).await;
        assert_eq!(s, StatusCode::BAD_REQUEST);
        assert!(
            v["error"].as_str().unwrap().contains("already planned"),
            "{v}"
        );
        let (s, _) = call(
            &e,
            req("POST", "/api/memory/tidy", Some(json!({"limit": "soon"}))),
        )
        .await;
        assert_eq!(s, StatusCode::BAD_REQUEST);
        let (s, v) = call(
            &e,
            req("POST", "/api/memory/tidy", Some(json!({"store": "none"}))),
        )
        .await;
        assert_eq!(s, StatusCode::BAD_REQUEST);
        assert!(
            v["error"]
                .as_str()
                .unwrap()
                .contains("no memory store is called"),
            "{v}"
        );
    }

    #[tokio::test]
    async fn a_finished_tidy_shows_counts_and_names_and_no_memory_text() {
        let e = env();
        let mem = with_memory(&e);
        let id = done(&e).await;
        let (_, n) = call(&e, req("GET", "/api/night", None)).await;
        let t = &n["recent"][0]["tidy"];
        assert_eq!(t["state"], "proposed", "{t}");
        assert_eq!(t["can_apply"], true);
        assert_eq!(t["shortened"], 4);
        assert!(t["after"]["bytes"].as_i64() < t["before"]["bytes"].as_i64());
        // the card of the run's session carries the same
        let all = [n.to_string(), n["recent"][0]["report"].to_string()].join("\n");
        assert!(!all.contains(CANARY), "{all}");
        assert!(!all.contains(&mem.to_string_lossy().to_string()), "{all}");
        let (_, m) = call(&e, req("GET", "/api/memory", None)).await;
        assert_eq!(m["stores"][0]["tidy"]["state"], "proposed");
        assert_eq!(m["stores"][0]["tidy"]["run"], id);
    }

    #[tokio::test]
    async fn the_diff_holds_memory_text_and_is_built_only_when_asked() {
        let e = env();
        with_memory(&e);
        let id = done(&e).await;
        let (s, v) = call(&e, req("GET", &format!("/api/night/{id}/diff"), None)).await;
        assert_eq!(s, StatusCode::OK);
        let text = v["text"].as_str().unwrap();
        assert!(
            text.contains("--- MEMORY.md (changed)") && text.contains(CANARY),
            "{text}"
        );
        // a run that is not a tidy has none
        let (s, _) = call(&e, req("GET", "/api/night/99/diff", None)).await;
        assert_eq!(s, StatusCode::NOT_FOUND);
    }

    #[tokio::test]
    async fn apply_needs_the_persons_confirmation_and_then_backs_up_and_writes() {
        let e = env();
        let mem = with_memory(&e);
        let before = std::fs::read(mem.join("MEMORY.md")).unwrap();
        let id = done(&e).await;
        let uri = format!("/api/night/{id}/apply");
        let (s, _) = call(&e, req("POST", &uri, Some(json!({})))).await;
        assert_eq!(s, StatusCode::BAD_REQUEST);
        assert_eq!(std::fs::read(mem.join("MEMORY.md")).unwrap(), before);
        let (s, v) = call(&e, req("POST", &uri, Some(json!({"confirm": true})))).await;
        assert_eq!(s, StatusCode::OK, "{v}");
        assert_eq!(v["run"]["tidy"]["state"], "applied");
        assert_ne!(std::fs::read(mem.join("MEMORY.md")).unwrap(), before);
        assert!(e._tmp.path().join("home/backups/memory").is_dir());
        // twice is refused, and undo puts the bytes back
        let (s, _) = call(&e, req("POST", &uri, Some(json!({"confirm": true})))).await;
        assert_eq!(s, StatusCode::CONFLICT);
        let uri = format!("/api/night/{id}/undo");
        let (s, _) = call(&e, req("POST", &uri, Some(json!({})))).await;
        assert_eq!(s, StatusCode::BAD_REQUEST);
        let (s, v) = call(&e, req("POST", &uri, Some(json!({"confirm": true})))).await;
        assert_eq!(s, StatusCode::OK, "{v}");
        assert_eq!(v["run"]["tidy"]["state"], "undone");
        assert_eq!(std::fs::read(mem.join("MEMORY.md")).unwrap(), before);
    }

    #[tokio::test]
    async fn apply_is_refused_when_the_memory_changed_and_nothing_is_written() {
        let e = env();
        let mem = with_memory(&e);
        let id = done(&e).await;
        std::fs::write(mem.join("a.md"), "written in the night\n").unwrap();
        let before = std::fs::read(mem.join("MEMORY.md")).unwrap();
        let (s, v) = call(
            &e,
            req(
                "POST",
                &format!("/api/night/{id}/apply"),
                Some(json!({"confirm": true})),
            ),
        )
        .await;
        assert_eq!(s, StatusCode::CONFLICT, "{v}");
        assert!(
            v["error"]
                .as_str()
                .unwrap()
                .contains("changed after the run started"),
            "{v}"
        );
        assert_eq!(std::fs::read(mem.join("MEMORY.md")).unwrap(), before);
        let (_, n) = call(&e, req("GET", "/api/night", None)).await;
        assert_eq!(n["recent"][0]["tidy"]["state"], "live_changed");
        assert_eq!(n["recent"][0]["tidy"]["can_apply"], false);
    }

    #[tokio::test]
    async fn the_calls_need_the_token_and_a_tidy_run() {
        let e = env();
        with_memory(&e);
        let mut r = req("POST", "/api/night/1/apply", Some(json!({"confirm": true})));
        r.headers_mut().remove("x-eye-token");
        let (s, _, _) = raw(&e, r).await;
        assert_eq!(s, StatusCode::UNAUTHORIZED);
        // a run that is not a tidy
        e.db.conn
            .execute(
                "INSERT INTO night_run(kind, agent, folder, prompt, night, status, created_at)
                 VALUES('idea','claude','/tmp/x','p','2026-12-05','done',1)",
                [],
            )
            .unwrap();
        let (s, v) = call(
            &e,
            req("POST", "/api/night/1/apply", Some(json!({"confirm": true}))),
        )
        .await;
        assert_eq!(s, StatusCode::BAD_REQUEST, "{v}");
        let (s, _) = call(
            &e,
            req("POST", "/api/night/1/undo", Some(json!({"confirm": true}))),
        )
        .await;
        assert_eq!(s, StatusCode::BAD_REQUEST);
    }
}
