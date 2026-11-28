//! The one-time code that opens the board. `eye board` writes it into the database and puts it in the
//! link; the page trades it for the token with one POST, and the code is gone. A link ends up in a
//! browser's history, in the argument list of the browser it starts and in an installed app's start
//! address, so it must never hold anything that still works afterwards.

use super::api::{open_db, ApiError};
use super::guard::{ensure_token, same};
use super::Shared;
use crate::db::Db;
use crate::paths::Paths;
use crate::util::{hex, now_ms, random_bytes};
use anyhow::Result;
use axum::extract::State;
use axum::http::header;
use axum::response::{IntoResponse, Response};
use axum::Json;
use rusqlite::{Transaction, TransactionBehavior};
use serde::Deserialize;
use serde_json::json;
use sha2::{Digest, Sha256};

/// How long a link works after `eye board` printed it.
const LIFE_MS: i64 = 5 * 60 * 1000;
/// The `meta` key that holds the codes in force, one line each: `<sha256 of the code> <expires, ms>`.
/// The database holds only hashes, so a copy of it opens nothing.
const KEY: &str = "board_codes";
/// Codes in force at once; a new one past this replaces the oldest.
const MOST: usize = 16;

/// A new code for a link, written under the database's write lock so the daemon sees it at once.
/// The token is made first, so a link never exists before the secret it trades for.
pub fn mint(paths: &Paths) -> Result<String> {
    ensure_token(paths)?;
    let db = Db::open(&paths.db_path())?;
    mint_at(&db, now_ms())
}

fn mint_at(db: &Db, now: i64) -> Result<String> {
    let code = hex(&random_bytes(16)?);
    let digest = digest(&code);
    with_codes(db, now, |codes| {
        codes.push((digest, now + LIFE_MS));
        let extra = codes.len().saturating_sub(MOST);
        codes.drain(..extra);
    })?;
    Ok(code)
}

/// Use up `code`: true when it was in force, and then never again. Two askers at once cannot both win.
fn redeem(db: &Db, code: &str, now: i64) -> Result<bool> {
    let want = digest(code);
    with_codes(db, now, |codes| {
        let at = codes.iter().position(|(d, _)| same(d, &want));
        at.map(|i| codes.remove(i)).is_some()
    })
}

fn digest(code: &str) -> String {
    hex(&Sha256::digest(code.as_bytes()))
}

/// Run `f` on the codes still in force at `now`, inside one write transaction, and keep what it
/// leaves. Nothing is written when nothing changed, so a wrong guess costs no write.
fn with_codes<T>(db: &Db, now: i64, f: impl FnOnce(&mut Vec<(String, i64)>) -> T) -> Result<T> {
    let tx = Transaction::new_unchecked(&db.conn, TransactionBehavior::Immediate)?;
    let before = db.meta_get(KEY)?.unwrap_or_default();
    let mut codes = parse(&before, now);
    let out = f(&mut codes);
    let after = render(&codes);
    if after != before {
        db.meta_set(KEY, &after)?;
    }
    tx.commit()?;
    Ok(out)
}

fn parse(text: &str, now: i64) -> Vec<(String, i64)> {
    text.lines()
        .filter_map(|l| {
            let (digest, until) = l.split_once(' ')?;
            Some((digest.to_string(), until.parse::<i64>().ok()?))
        })
        .filter(|(_, until)| *until > now)
        .collect()
}

fn render(codes: &[(String, i64)]) -> String {
    codes
        .iter()
        .map(|(d, until)| format!("{d} {until}"))
        .collect::<Vec<_>>()
        .join("\n")
}

#[derive(Deserialize)]
pub(super) struct Landing {
    code: String,
}

/// `POST /api/landing`: the code from the link, for the token. It sits outside the token check, as it
/// must, but behind the Host and Origin checks; a code is 128 random bits and works once.
pub(super) async fn api_landing(
    State(st): State<Shared>,
    Json(b): Json<Landing>,
) -> Result<Response, ApiError> {
    let db = open_db(&st)?;
    if !redeem(&db, &b.code, now_ms())? {
        return Err(ApiError::unauthorized(format!(
            "this link was used already or has run out: run `{} board` for a new one",
            crate::pick::bin_name()
        )));
    }
    Ok((
        [(header::CACHE_CONTROL, "no-store")],
        Json(json!({"token": st.token})),
    )
        .into_response())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::server::test_support::*;
    use axum::http::StatusCode;
    use serde_json::json;

    fn db() -> (tempfile::TempDir, Db) {
        let tmp = tempfile::tempdir().unwrap();
        let db = Db::open(&tmp.path().join("eye.db")).unwrap();
        (tmp, db)
    }

    #[test]
    fn a_code_works_once() {
        let (_t, db) = db();
        let code = mint_at(&db, 1_000).unwrap();
        assert_eq!(code.len(), 32);
        assert!(redeem(&db, &code, 2_000).unwrap());
        assert!(!redeem(&db, &code, 2_001).unwrap());
    }

    #[test]
    fn a_code_runs_out() {
        let (_t, db) = db();
        let code = mint_at(&db, 1_000).unwrap();
        assert!(!redeem(&db, &code, 1_000 + LIFE_MS).unwrap());
        // and one that is still in force just before is fine
        let code = mint_at(&db, 1_000).unwrap();
        assert!(redeem(&db, &code, 1_000 + LIFE_MS - 1).unwrap());
    }

    #[test]
    fn a_guess_opens_nothing_and_leaves_the_real_codes_alone() {
        let (_t, db) = db();
        let code = mint_at(&db, 1_000).unwrap();
        for guess in [
            "",
            "0",
            &code[1..],
            &code.to_uppercase(),
            &format!("{code}0"),
        ] {
            assert!(!redeem(&db, guess, 2_000).unwrap(), "{guess}");
        }
        assert!(redeem(&db, &code, 2_000).unwrap());
    }

    #[test]
    fn two_links_asked_for_in_a_row_both_work_and_each_once() {
        let (_t, db) = db();
        let (a, b) = (mint_at(&db, 1_000).unwrap(), mint_at(&db, 1_001).unwrap());
        assert_ne!(a, b);
        assert!(redeem(&db, &b, 2_000).unwrap());
        assert!(redeem(&db, &a, 2_000).unwrap());
        assert!(!redeem(&db, &a, 2_000).unwrap());
    }

    #[test]
    fn the_database_holds_no_code_and_codes_that_ran_out_are_dropped() {
        let (_t, db) = db();
        let old = mint_at(&db, 1_000).unwrap();
        let new = mint_at(&db, 1_000 + LIFE_MS).unwrap();
        let stored = db.meta_get(KEY).unwrap().unwrap();
        assert!(!stored.contains(&old) && !stored.contains(&new), "{stored}");
        assert_eq!(
            stored.lines().count(),
            1,
            "the old one was dropped: {stored}"
        );
    }

    #[test]
    fn only_the_newest_codes_are_kept() {
        let (_t, db) = db();
        let all: Vec<String> = (0..MOST + 3)
            .map(|i| mint_at(&db, 1_000 + i as i64).unwrap())
            .collect();
        let now = 2_000;
        assert!(!redeem(&db, &all[0], now).unwrap());
        assert!(redeem(&db, all.last().unwrap(), now).unwrap());
        assert_eq!(
            parse(&db.meta_get(KEY).unwrap().unwrap(), now).len(),
            MOST - 1
        );
    }

    #[test]
    fn askers_at_once_cannot_both_use_a_code() {
        let tmp = tempfile::tempdir().unwrap();
        let path = tmp.path().join("eye.db");
        let code = mint_at(&Db::open(&path).unwrap(), now_ms()).unwrap();
        let handles: Vec<_> = (0..8)
            .map(|_| {
                let (path, code) = (path.clone(), code.clone());
                std::thread::spawn(move || {
                    redeem(&Db::open(&path).unwrap(), &code, now_ms()).unwrap()
                })
            })
            .collect();
        let won = handles
            .into_iter()
            .map(|h| h.join().unwrap())
            .filter(|won| *won)
            .count();
        assert_eq!(won, 1);
    }

    fn post(code: &str) -> axum::extract::Request {
        let mut r = req("POST", "/api/landing", Some(json!({"code": code})));
        // the page has no token yet: that is what the code is for
        r.headers_mut().remove("x-eye-token");
        r
    }

    #[tokio::test]
    async fn the_page_trades_a_code_for_the_token_once() {
        let e = env();
        let code = mint_at(&e.db, now_ms()).unwrap();
        let (st, h, body) = raw(&e, post(&code)).await;
        assert_eq!(st, StatusCode::OK);
        assert_eq!(h[header::CACHE_CONTROL], "no-store");
        assert_eq!(
            serde_json::from_str::<serde_json::Value>(&body).unwrap(),
            json!({"token": TOKEN})
        );
        let (st, _, body) = raw(&e, post(&code)).await;
        assert_eq!(st, StatusCode::UNAUTHORIZED);
        assert!(!body.contains(TOKEN) && body.contains("board"), "{body}");
    }

    #[tokio::test]
    async fn a_wrong_code_and_a_broken_body_give_no_token() {
        let e = env();
        mint_at(&e.db, now_ms()).unwrap();
        for body in [json!({"code": "nope"}), json!({"code": ""})] {
            let mut r = req("POST", "/api/landing", Some(body));
            r.headers_mut().remove("x-eye-token");
            let (st, _, text) = raw(&e, r).await;
            assert_eq!(st, StatusCode::UNAUTHORIZED);
            assert!(!text.contains(TOKEN));
        }
        for body in [json!({}), json!({"code": 7}), json!([])] {
            let mut r = req("POST", "/api/landing", Some(body));
            r.headers_mut().remove("x-eye-token");
            let (st, _, text) = raw(&e, r).await;
            assert!(st.is_client_error(), "{st}");
            assert!(!text.contains(TOKEN));
        }
    }

    #[tokio::test]
    async fn the_trade_is_a_write_and_needs_a_loopback_origin_like_every_write() {
        let e = env();
        let code = mint_at(&e.db, now_ms()).unwrap();
        for origin in [
            None,
            Some("http://evil.example"),
            Some("http://127.0.0.1:9999"),
        ] {
            let mut r = post(&code);
            r.headers_mut().remove("origin");
            if let Some(o) = origin {
                r.headers_mut().insert("origin", o.parse().unwrap());
            }
            assert_eq!(raw(&e, r).await.0, StatusCode::FORBIDDEN, "{origin:?}");
        }
        // none of those used the code up
        assert_eq!(raw(&e, post(&code)).await.0, StatusCode::OK);
    }

    #[tokio::test]
    async fn the_trade_answers_only_the_boards_own_host_names() {
        let e = env();
        let code = mint_at(&e.db, now_ms()).unwrap();
        let mut r = post(&code);
        r.headers_mut()
            .insert("host", "evil.example:7420".parse().unwrap());
        assert_eq!(raw(&e, r).await.0, StatusCode::FORBIDDEN);
        assert_eq!(raw(&e, post(&code)).await.0, StatusCode::OK);
    }
}
