//! The Codex CLI adapter, from rollouts in the shape Codex 0.167 writes (`tests/fixtures/codex-home`:
//! a paginated session with tool calls and tokens, a legacy one with an IDE-made prompt and a
//! compaction, a renamed one, a fork, a sub-agent, a `codex exec` run that stays hidden, an
//! archived session, and two sessions recorded by a real Codex 0.167) through the scanner, search,
//! conversations, summaries' tail, resume lines, the archive and the board.

#[allow(dead_code)]
#[path = "../support/fixtures.rs"]
mod fixtures;
#[allow(dead_code)]
#[path = "../support/world.rs"]
mod world;

use agent_eye::archive::{self, Archived};
use agent_eye::config::Config;
use agent_eye::conversation;
use agent_eye::db::Db;
use agent_eye::search;
use agent_eye::server::{new_state, router};
use agent_eye::summarize;
use axum::body::Body;
use axum::http::Request;
use axum::Router;
use http_body_util::BodyExt;
use serde_json::{json, Value};
use std::io::Write;
use std::path::{Path, PathBuf};
use tower::ServiceExt;
use world::World;

const TOKEN: &str = "0123456789abcdef0123456789abcdef0123456789abcdef";
/// A paginated session: tool calls, tokens, a commit, a patch, a changed folder.
const A: &str = "019a6b2e-7c10-7a41-9d3e-5f0c2b7a1e44";
/// A legacy session, renamed with `/rename`.
const B: &str = "019a6a00-1111-7aaa-8bbb-000000000001";
/// A `codex exec` run: hidden.
const C: &str = "019a6c00-2222-7bbb-8ccc-000000000002";
/// A sub-agent of A.
const D: &str = "019a6b2f-3333-7ccc-8ddd-000000000003";
/// A fork of A with a turn still open.
const E: &str = "019a6d00-4444-7ddd-8eee-000000000004";
/// A session `codex archive` moved away.
const F: &str = "019a5f00-5555-7eee-8fff-000000000005";
/// Two sessions of a real Codex 0.167 (sanitized): code mode tools, one prompt, a change to `calc.py`.
const R1: &str = "01a1c43f-c156-7973-bc1f-98ddad8d4ad8";
const R2: &str = "01a1c441-54b9-7610-b102-c889d7d3e6f8";

/// The recorded Codex folder, copied into a temp folder.
fn world() -> World {
    let tmp = tempfile::tempdir().unwrap();
    let codex = tmp.path().join("codex");
    fixtures::copy_dir(
        &Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/codex-home"),
        &codex,
    );
    around(tmp, codex)
}

/// An empty Codex folder.
fn empty() -> World {
    let tmp = tempfile::tempdir().unwrap();
    let codex = tmp.path().join("codex");
    std::fs::create_dir_all(&codex).unwrap();
    around(tmp, codex)
}

fn around(tmp: tempfile::TempDir, codex: PathBuf) -> World {
    World::around(tmp, codex.clone(), |_| {
        let mut cfg = Config::parse(&format!(
            "[agents]\nenabled = [\"codex\"]\n[agents.codex]\ndir = \"{}\"\n[outputs]\njira_projects = [\"APP\"]\n",
            codex.display()
        ))
        .unwrap();
        cfg.summary.enabled = true;
        cfg
    })
}

impl World {
    /// Where the rollout of a thread is in the tree.
    fn rollout(&self, id: &str) -> PathBuf {
        let mut stack = vec![self.dir.clone()];
        while let Some(d) = stack.pop() {
            for e in std::fs::read_dir(&d).unwrap().flatten() {
                let p = e.path();
                if p.is_dir() {
                    stack.push(p);
                } else if p.to_string_lossy().contains(id) {
                    return p;
                }
            }
        }
        panic!("no rollout of {id}");
    }

    fn app(&self) -> Router {
        router(new_state(
            self.paths.clone(),
            self.cfg.clone(),
            TOKEN.into(),
            7420,
        ))
    }
}

fn hits(db: &Db, word: &str) -> Vec<String> {
    search::find(db, &[word.to_string()], 10, false, 0)
        .unwrap()
        .into_iter()
        .map(|h| h.session.id)
        .collect()
}

async fn call(app: &Router, method: &str, uri: &str, body: Option<Value>) -> Value {
    let req = Request::builder()
        .method(method)
        .uri(uri)
        .header("host", "127.0.0.1:7420")
        .header("x-eye-token", TOKEN)
        .header("origin", "http://127.0.0.1:7420")
        .header("content-type", "application/json")
        .body(Body::from(body.map(|b| b.to_string()).unwrap_or_default()))
        .unwrap();
    let resp = app.clone().oneshot(req).await.unwrap();
    let bytes = resp.into_body().collect().await.unwrap().to_bytes();
    serde_json::from_slice(&bytes).unwrap_or(Value::Null)
}

fn append(path: &Path, text: &str) {
    let mut f = std::fs::OpenOptions::new().append(true).open(path).unwrap();
    f.write_all(text.as_bytes()).unwrap();
}

mod install_cli;
mod live;
mod read;
mod setup;
mod summaries;
