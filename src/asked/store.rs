//! Keeping the questions in `stream`: the write of one read, the marker that says a session was
//! read whole, and the reads of what is stored.

use super::{Stored, KIND};
use crate::agents::Asked;
use crate::db::meta_set;
use crate::util::head_chars;
use anyhow::Result;
use rusqlite::{params, Connection};

/// The most characters of a question, and of its answer with the note.
const TITLE_CAP: usize = 200;
const DETAIL_CAP: usize = 300;
/// The most of those the answer takes; the note gets what is left.
const ANSWER_CAP: usize = 240;

fn one_line(s: &str, cap: usize) -> String {
    head_chars(&s.split_whitespace().collect::<Vec<_>>().join(" "), cap)
}

/// What `detail` holds for a question: the picks on one line, and on a second line the note you
/// typed. The whole is at most 300 characters.
fn detail(a: &Asked) -> String {
    let answer = one_line(&a.answers.join("; "), ANSWER_CAP);
    let room = DETAIL_CAP.saturating_sub(answer.chars().count() + 1);
    match a.note.as_deref().map(|n| one_line(n, room)) {
        Some(note) if !note.is_empty() => format!("{answer}\n{note}"),
        _ => answer,
    }
}

/// Where a question sorts in its session: when it was asked, then its place in the call.
fn sort_key(a: &Asked) -> i64 {
    let index = a
        .key
        .rsplit(':')
        .next()
        .and_then(|i| i.parse::<i64>().ok())
        .unwrap_or(0);
    a.ts.saturating_mul(16).saturating_add(index.clamp(0, 15))
}

/// The `meta` key that says the whole of a session was read for its questions.
pub fn seen_key(sid: &str) -> String {
    format!("asked_seen:{sid}")
}

/// Has the whole session been read for its questions (or given up on)?
pub fn is_seen(conn: &Connection, sid: &str) -> Result<bool> {
    Ok(conn
        .prepare("SELECT 1 FROM meta WHERE key=?1")?
        .exists([seen_key(sid)])?)
}

/// Note that a session cannot be read, so the back-fill does not try it again at every pass. A full
/// scan reads it if it comes back.
pub fn mark_unreadable(tx: &Connection, sid: &str) -> Result<()> {
    tx.execute(
        "INSERT OR IGNORE INTO meta(key,value) VALUES(?1,'unreadable')",
        [seen_key(sid)],
    )?;
    Ok(())
}

/// Store what one read found. `replaces`: it stands for the whole session, so what was stored goes
/// first, and the session counts as read. Otherwise it is what is new, and goes on top of what is
/// there: a settled question replaces its row, an open one only comes if there is none, so the same
/// questions twice, or in another order, give the same rows.
pub fn record(tx: &Connection, sid: &str, items: &[Asked], replaces: bool) -> Result<()> {
    if replaces {
        tx.execute(
            "DELETE FROM stream WHERE session_id=?1 AND kind=?2",
            params![sid, KIND],
        )?;
    }
    let mut put = tx.prepare_cached(
        "INSERT INTO stream(session_id, kind, key, title, status, detail, sort, updated_at)
         VALUES(?1,?2,?3,?4,?5,?6,?7,?8)
         ON CONFLICT(session_id, kind, key) DO UPDATE SET title=excluded.title,
           status=excluded.status, detail=excluded.detail, sort=excluded.sort,
           updated_at=excluded.updated_at
         WHERE excluded.status<>'open'",
    )?;
    for a in items {
        put.execute(params![
            sid,
            KIND,
            a.key,
            one_line(&a.question, TITLE_CAP),
            a.status.as_str(),
            detail(a),
            sort_key(a),
            a.answered_at.unwrap_or(a.ts)
        ])?;
    }
    if replaces {
        meta_set(tx, &seen_key(sid), "1")?;
    }
    Ok(())
}

/// The questions of one session, oldest first.
pub fn of_session(conn: &Connection, sid: &str) -> Result<Vec<Stored>> {
    query(conn, Some(sid))
}

/// The questions of every session, oldest first.
pub fn all(conn: &Connection) -> Result<Vec<Stored>> {
    query(conn, None)
}

fn query(conn: &Connection, sid: Option<&str>) -> Result<Vec<Stored>> {
    let mut st = conn.prepare(
        "SELECT session_id, kind, key, title, status, detail, updated_at FROM stream
         WHERE kind=?1 AND (?2 IS NULL OR session_id=?2) ORDER BY sort, id",
    )?;
    let rows = st.query_map(params![KIND, sid], |r| {
        Ok(Stored::from_parts(
            &r.get::<_, String>(0)?,
            &r.get::<_, String>(1)?,
            &r.get::<_, String>(2)?,
            r.get::<_, Option<String>>(3)?.as_deref(),
            r.get::<_, Option<String>>(4)?.as_deref(),
            r.get::<_, Option<String>>(5)?.as_deref(),
            r.get::<_, Option<i64>>(6)?,
        ))
    })?;
    Ok(rows
        .collect::<rusqlite::Result<Vec<_>>>()?
        .into_iter()
        .flatten()
        .collect())
}
