//! Hook events and the waiting state of sessions: what the daemon applies to the index.

use super::LOOSE_FLAG;
use crate::agents::{Agents, Wait, LEGACY_ID};
use crate::db::{meta_set, Db};
use crate::hook;
use crate::paths::Paths;
use crate::util::now_ms;
use anyhow::Result;
use rusqlite::{params, TransactionBehavior};
use serde_json::Value;
use std::io::{Read, Seek, SeekFrom};

pub(super) const QUEUE_ROTATE: u64 = 1 << 20;

/// The wait after an event, given the wait the earlier events left (None: none known). A
/// notification follows the PermissionRequest of the same prompt and says less: it keeps the note
/// already there. An event that only ends a prompt leaves any other wait alone.
fn fold_wait(cur: Option<Wait>, kind: &str, w: Wait) -> Option<Wait> {
    if w.only_if_prompt {
        return cur.map(|c| if c.prompt && c.since.is_some() { w } else { c });
    }
    Some(match cur {
        Some(c) if kind == "Notification" && c.since.is_some() => Wait {
            note: c.note.or(w.note),
            ..w
        },
        _ => w,
    })
}

/// Recompute the wait of every session marked waiting from its stored hook events (since the last
/// prompt, start or end): fixes waits recorded under older rules and fills in their notes.
pub fn refresh_waits(db: &Db, agents: &Agents) -> Result<usize> {
    let ids: Vec<(String, String)> = {
        let mut st = db
            .conn
            .prepare("SELECT id, agent FROM session WHERE waiting_since IS NOT NULL")?;
        let rows = st.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?;
        rows.collect::<rusqlite::Result<_>>()?
    };
    let mut st = db.conn.prepare(
        "SELECT kind, ts, payload FROM event WHERE session_id=?1
           AND ts >= COALESCE((SELECT MAX(ts) FROM event WHERE session_id=?1
                              AND kind IN ('SessionStart','UserPromptSubmit','SessionEnd')), 0)
         ORDER BY ts, id",
    )?;
    let mut n = 0;
    for (id, agent_id) in ids {
        let Some(agent) = agents.get(&agent_id) else {
            continue;
        };
        let mut cur: Option<Wait> = None;
        let rows = st.query_map([&id], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, String>(2)?,
            ))
        })?;
        for row in rows {
            let (kind, ts, payload) = row?;
            let Ok(ev) = serde_json::from_str::<Value>(&payload) else {
                continue;
            };
            if let Some(w) = agent.wait_effect(&kind, &ev, ts) {
                cur = fold_wait(cur, &kind, w);
            }
        }
        let Some(w) = cur else { continue };
        n += db.conn.execute(
            "UPDATE session SET waiting_since=?2, waiting_note=?3, waiting_prompt=?4 WHERE id=?1",
            params![id, w.since, w.note, w.prompt],
        )?;
    }
    Ok(n)
}

/// Change the wait of the session `sid` as `kind` says; the number of rows changed (0: no such
/// session, or the event does not change a wait).
fn apply_wait(
    db: &Db,
    agent: &crate::agents::AgentRef,
    kind: &str,
    ev: &Value,
    ts: i64,
    sid: &str,
) -> Result<usize> {
    let Some(w) = agent.wait_effect(kind, ev, ts) else {
        return Ok(1);
    };
    // `?5` limits the change to a wait that is a prompt
    let sql = if kind == "Notification" {
        "UPDATE session SET waiting_since=?2, waiting_note=CASE WHEN waiting_since IS NULL
           THEN ?3 ELSE COALESCE(waiting_note, ?3) END, waiting_prompt=?4
         WHERE id=?1 AND (NOT ?5 OR waiting_prompt=1)"
    } else {
        "UPDATE session SET waiting_since=?2, waiting_note=?3, waiting_prompt=?4
         WHERE id=?1 AND (NOT ?5 OR waiting_prompt=1)"
    };
    let n = db.conn.execute(
        sql,
        params![sid, w.since, w.note, w.prompt, w.only_if_prompt],
    )?;
    // an update that finds the session but changes nothing (`?5`) is not a missing session
    Ok(if n == 0 && session_exists(db, sid) {
        1
    } else {
        n
    })
}

fn session_exists(db: &Db, sid: &str) -> bool {
    db.conn
        .query_row("SELECT 1 FROM session WHERE id=?1", [sid], |_| Ok(()))
        .is_ok()
}

/// Events of sessions the index did not have yet, with how many passes they have waited.
static UNPLACED: std::sync::Mutex<Vec<(Value, u8)>> = std::sync::Mutex::new(Vec::new());

fn remember_unplaced(ev: &Value) {
    let mut v = UNPLACED.lock().unwrap_or_else(|e| e.into_inner());
    if v.len() < 200 {
        v.push((ev.clone(), 0));
    }
}

/// After a scan: apply the waits of events whose session was not there before. An event that
/// still finds none after a few passes is dropped.
pub fn apply_unplaced(db: &Db, agents: &Agents) -> Result<()> {
    let pending: Vec<(Value, u8)> =
        std::mem::take(&mut *UNPLACED.lock().unwrap_or_else(|e| e.into_inner()));
    for (ev, tries) in pending {
        let kind = ev.get("event").and_then(Value::as_str).unwrap_or("");
        let ts = ev.get("ts").and_then(Value::as_i64).unwrap_or_else(now_ms);
        let agent_id = ev.get("agent").and_then(Value::as_str).unwrap_or(LEGACY_ID);
        let (Some(sid), Some(agent)) = (
            ev.get("session_id").and_then(Value::as_str),
            agents.get(agent_id),
        ) else {
            continue;
        };
        // a later event of the session has said more since: it wins
        let later = db
            .conn
            .query_row(
                "SELECT 1 FROM event WHERE session_id=?1 AND ts>?2 LIMIT 1",
                params![sid, ts],
                |_| Ok(()),
            )
            .is_ok();
        if later {
            continue;
        }
        if apply_wait(db, agent, kind, &ev, ts, sid)? == 0 && tries < 3 {
            UNPLACED
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .push((ev, tries + 1));
        }
    }
    Ok(())
}

/// Apply the effect of one queue line on the session row.
fn apply_event(db: &Db, agents: &Agents, ev: &Value) -> Result<()> {
    let kind = ev.get("event").and_then(Value::as_str).unwrap_or("");
    let ts = ev.get("ts").and_then(Value::as_i64).unwrap_or_else(now_ms);
    let sid = ev.get("session_id").and_then(Value::as_str);
    db.conn.execute(
        "INSERT INTO event(session_id, ts, kind, payload) VALUES(?1,?2,?3,?4)",
        params![sid, ts, kind, ev.to_string()],
    )?;
    let Some(sid) = sid else { return Ok(()) };
    // An event of an agent that is not enabled is kept in the log and changes nothing.
    let agent_id = ev.get("agent").and_then(Value::as_str).unwrap_or(LEGACY_ID);
    let Some(agent) = agents.get(agent_id) else {
        return Ok(());
    };
    if apply_wait(db, agent, kind, ev, ts, sid)? == 0 {
        // the session is not in the index yet (a session that began a moment ago is found by the
        // scan after this drain): try again after the next scan
        remember_unplaced(ev);
    }
    if kind == "SessionEnd" {
        db.conn.execute(
            "UPDATE session SET ended_at=?2 WHERE id=?1",
            params![sid, ts],
        )?;
    }
    if matches!(kind, "SessionEnd" | "Stop") {
        // the loose-ends scan looks again soon: what the session left is known now
        meta_set(&db.conn, LOOSE_FLAG, "1")?;
    }
    Ok(())
}

/// Read what the hooks queued since the last pass. Returns the number of events.
pub fn drain_queue(db: &Db, paths: &Paths, agents: &Agents) -> Result<usize> {
    let p = hook::queue_path(paths);
    let Ok(mut f) = std::fs::File::open(&p) else {
        return Ok(0);
    };
    let size = f.metadata()?.len();
    let mut offset: u64 = db
        .meta_get("queue_offset")?
        .and_then(|v| v.parse().ok())
        .unwrap_or(0);
    if offset > size {
        offset = 0;
    }
    if offset < size {
        return drain_from(db, agents, &mut f, offset, size);
    }
    if size > QUEUE_ROTATE {
        return rotate_queue(db, agents, &p, &mut f, size);
    }
    Ok(0)
}

/// A queue that was read to its end and has grown big is moved aside, and the next hook starts a
/// new one. A hook that opened the old file before the move still writes into it, so what came
/// after `size` is read from the moved file before the offset starts again at 0.
pub(super) fn rotate_queue(
    db: &Db,
    agents: &Agents,
    p: &std::path::Path,
    f: &mut std::fs::File,
    size: u64,
) -> Result<usize> {
    if std::fs::rename(p, p.with_extension("jsonl.old")).is_err() {
        return Ok(0);
    }
    let end = f.metadata()?.len();
    let n = if end > size {
        drain_from(db, agents, f, size, end)?
    } else {
        0
    };
    meta_set(&db.conn, "queue_offset", "0")?;
    Ok(n)
}

/// Apply the complete lines of `f` between `offset` and `end`, and remember where they stopped.
fn drain_from(
    db: &Db,
    agents: &Agents,
    f: &mut std::fs::File,
    offset: u64,
    end: u64,
) -> Result<usize> {
    f.seek(SeekFrom::Start(offset))?;
    let mut buf = Vec::new();
    f.take(end - offset).read_to_end(&mut buf)?;
    let mut n = 0;
    let mut used = 0usize;
    let mut newest: Option<i64> = None;
    let tx = rusqlite::Transaction::new_unchecked(&db.conn, TransactionBehavior::Immediate)?;
    while let Some(i) = buf[used..].iter().position(|&b| b == b'\n') {
        let line = &buf[used..used + i];
        used += i + 1;
        let Ok(v) = serde_json::from_slice::<Value>(line) else {
            continue;
        };
        apply_event(db, agents, &v)?;
        newest = newest.max(v.get("ts").and_then(Value::as_i64));
        n += 1;
    }
    meta_set(
        &db.conn,
        "queue_offset",
        &(offset + used as u64).to_string(),
    )?;
    if let Some(t) = newest {
        meta_set(&db.conn, "last_hook_ts", &t.to_string())?;
    }
    tx.commit()?;
    Ok(n)
}
