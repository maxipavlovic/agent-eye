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
        let mut v = r.json();
        attach_tidy(&st, &db, &mut v)?;
        Ok(Json(v))
    })
    .await
}

/// Each store says where its latest tidy stands (`tidy`: the run, how it went, what can be done
/// with it), so the board can offer TIDY MEMORY TONIGHT or show the result. A store with no tidy
/// has `tidy: null`. Runs are matched to stores by the label a tidy is planned under.
fn attach_tidy(
    st: &super::AppState,
    db: &crate::db::Db,
    v: &mut serde_json::Value,
) -> anyhow::Result<()> {
    let runs = crate::night::list(db, false)?;
    let Some(stores) = v["stores"].as_array_mut() else {
        return Ok(());
    };
    for store in stores {
        let title = store["title"].as_str().unwrap_or_default();
        let label = memory::tidy::label(title);
        // newest first; a cancelled run leaves nothing to show
        let latest = runs.iter().find(|r| {
            r.kind == memory::tidy::KIND && r.prompt == label && r.status != crate::night::SKIPPED
        });
        store["tidy"] = match latest {
            None => serde_json::Value::Null,
            Some(r) => {
                let state = memory::tidy::view(&st.paths, &st.agents, r).map(|(_, s)| s.state);
                serde_json::json!({
                    "run": r.id, "status": r.status, "state": state, "night": r.night,
                    "session": r.run_session_id,
                })
            }
        };
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::super::test_support::*;
    use crate::memory::testing::{write_store, CANARY};
    use axum::http::StatusCode;

    /// A memory folder the settings of the test's Claude folder name, with three made-up notes.
    fn with_memory(e: &Env) -> std::path::PathBuf {
        let mem = e._tmp.path().join("memory");
        write_store(
            &mem,
            &[(
                "Notes",
                &[("a.md", "user"), ("b.md", "feedback"), ("c.md", "project")],
            )],
        );
        let claude = e._tmp.path().join("claude");
        std::fs::create_dir_all(&claude).unwrap();
        std::fs::write(
            claude.join("settings.json"),
            serde_json::json!({"autoMemoryDirectory": mem}).to_string(),
        )
        .unwrap();
        mem
    }

    #[tokio::test]
    async fn an_agent_with_no_memory_is_named_and_no_store_is_listed() {
        let e = env();
        let (s, v) = call(&e, req("GET", "/api/memory", None)).await;
        assert_eq!(s, StatusCode::OK);
        assert_eq!(v["stores"], serde_json::json!([]));
        assert_eq!(v["window_days"], 30);
        assert_eq!(v["none"], serde_json::json!(["Claude"]));
        assert_eq!(v["text"], "No memory found for Claude.");
    }

    #[tokio::test]
    async fn a_store_is_reported_with_its_sentences_and_use_not_read_yet() {
        let e = env();
        let mem = with_memory(&e);
        let (s, v) = call(&e, req("GET", "/api/memory", None)).await;
        assert_eq!(s, StatusCode::OK);
        let store = &v["stores"][0];
        assert_eq!(store["title"], "Claude · memory index (global)");
        assert_eq!(store["index"]["lines"], 5);
        assert_eq!(store["files"], 3);
        // the board reads what the daemon stored: nothing yet, and that is not 0
        assert_eq!(
            store["use"],
            serde_json::json!({"reported": false, "state": "not_read"})
        );
        assert!(store["stale"].is_null());
        let all = v.to_string();
        assert!(
            !all.contains(CANARY) && !all.contains(&mem.display().to_string()),
            "{all}"
        );
    }

    /// Does `key` stand in `text` as a whole word?
    fn has_word(text: &str, key: &str) -> bool {
        let is_word = |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric() || c == '_');
        text.match_indices(key).any(|(i, _)| {
            !is_word(text[..i].chars().next_back())
                && !is_word(text[i + key.len()..].chars().next())
        })
    }

    /// Every key that is an object's, at any depth.
    fn keys(v: &serde_json::Value, out: &mut Vec<String>) {
        match v {
            serde_json::Value::Object(o) => {
                for (k, v) in o {
                    out.push(k.clone());
                    keys(v, out);
                }
            }
            serde_json::Value::Array(a) => a.iter().for_each(|v| keys(v, out)),
            _ => {}
        }
    }

    #[tokio::test]
    async fn every_key_of_the_answer_is_in_the_api_docs_and_the_face_types() {
        let api = include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/docs/api.md"));
        let types = include_str!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/face/src/api/memory.ts"
        ));
        let row = api
            .lines()
            .find(|l| l.starts_with("| `GET /api/memory`"))
            .expect("the route has a row in docs/api.md");
        let e = env();
        with_memory(&e);
        let (_, v) = call(&e, req("GET", "/api/memory", None)).await;
        let mut all = vec![];
        keys(&v, &mut all);
        // what only a store whose use was read, one that grows and one that counts use itself carry
        all.extend(
            [
                "opened",
                "never_opened",
                "never_count",
                "last_opened",
                "files",
                "sessions",
                "last",
                "bytes_per_day",
                "weeks_left",
                "memories",
                "never_used",
                "last_used",
            ]
            .map(String::from),
        );
        for key in all {
            assert!(has_word(row, &key), "{key} is not in docs/api.md");
            assert!(has_word(types, &key), "{key} is not in api/memory.ts");
        }
    }

    #[tokio::test]
    async fn asking_for_the_report_writes_nothing() {
        let e = env();
        with_memory(&e);
        call(&e, req("GET", "/api/memory", None)).await;
        let n: i64 =
            e.db.conn
                .query_row("SELECT count(*) FROM memory_day", [], |r| r.get(0))
                .unwrap();
        assert_eq!(n, 0);
        assert!(e.db.meta_get("memory_opens:claude").unwrap().is_none());
    }
}
