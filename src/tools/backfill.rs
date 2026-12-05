//! Sessions read before eye kept tool calls have their cursors at the end of their files, so the
//! normal read never sees their past calls. The backfill reads the tool calls of those sessions (and
//! of their sub-agents) from the transcript, or from eye's archive copy when the original is gone,
//! newest first, a few per pass, and touches nothing else (no cursor, output, token count or
//! summary). A session is counted once: the daemon does a few per tick, `eye usage --by tool` all of
//! them, and `store::add` leaves a session that is not counted alone, so a pass that repeats or
//! meets a normal read of the same session adds nothing twice. A transcript that has grown since
//! the scan last read it waits for that scan: the backfill reads to the end of the file, and the
//! scan would read the same lines again from its older cursor. A call whose result is not in the
//! file yet is not counted here: the read that goes on from the cursor pairs it. A database counted
//! by older rules is cleared once first (`recount`), so every session is counted again by these.
//! When none is left the pass writes `tools_backfilled_at` to `meta`.

use super::{context, store, ToolCall};
use crate::agents::{Agent, Agents, ContextItem, Transcript};
use crate::archive;
use crate::config::Config;
use crate::db::{cursor_get, Db};
use crate::model::{Session, Stamp};
use crate::paths::Paths;
use anyhow::{Context, Result};
use rusqlite::{params, Connection, TransactionBehavior};
use std::path::PathBuf;

/// Sessions the daemon counts per tick, so the board and the picker stay quick.
pub const BATCH: usize = 5;
/// A pass stops early after this long, so a few very long transcripts do not hold up a tick.
const PASS_BUDGET: std::time::Duration = std::time::Duration::from_secs(1);
/// A pass stops starting new sessions after reading this many bytes of transcripts (the first
/// session of a pass is always read, so a huge one still gets done, alone).
const PASS_BYTES: u64 = 32 << 20;
/// `meta` key set when no session is waiting any more.
pub const DONE_KEY: &str = "tools_backfilled_at";

/// What a pass did.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Pass {
    pub counted: usize,
    pub unreadable: usize,
    /// Sessions still waiting for the next pass.
    pub left: usize,
}

/// The sessions to count: those of an enabled agent that have a transcript or a copy of one and no
/// tool calls yet (a session of an agent that is switched off waits until it is switched on).
const WAITING: &str = "FROM session s WHERE transcript_state IN ('present','archived')
    AND agent IN (SELECT value FROM json_each(?1))
    AND NOT EXISTS (SELECT 1 FROM tool_state w WHERE w.session_id=s.id)";

fn enabled_ids(agents: &Agents) -> String {
    serde_json::json!(agents.iter().map(|a| a.id()).collect::<Vec<_>>()).to_string()
}

/// Count up to `limit` sessions that have no tool calls yet, the most recently active first.
pub fn run_batch(db: &mut Db, paths: &Paths, cfg: &Config, limit: usize) -> Result<Pass> {
    // counted by older rules: forgotten first, so that this pass and the next count it again
    super::recount::once(db)?;
    let agents = &crate::agents::enabled(cfg);
    let enabled = enabled_ids(agents);
    let ids: Vec<String> = db
        .conn
        .prepare(&format!(
            "SELECT id {WAITING} ORDER BY last_activity_at DESC"
        ))?
        .query_map(params![enabled], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    let mut pass = Pass::default();
    let started = std::time::Instant::now();
    let mut read_bytes = 0u64;
    for id in &ids {
        if started.elapsed() > PASS_BUDGET
            || read_bytes >= PASS_BYTES
            || pass.counted + pass.unreadable >= limit
        {
            break;
        }
        let Some(s) = db.session_by_id(id)? else {
            continue;
        };
        // The files are read while the write lock is held: a scan in another process that appends
        // between this read and the store would otherwise be counted twice.
        let tx = db
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        if !store::is_counted(&tx, id)? {
            if s.cwd.as_deref().is_some_and(|c| cfg.is_excluded(c)) {
                // left out like the scan leaves it out, and done, so it is not asked for again
                store::replace(&tx, &s.agent, id, &[], &[])?;
                pass.counted += 1;
            } else if caught_up(&tx, &s, agents)? {
                // A session that waits for its scan is passed over without using up the pass, so
                // a big transcript that is still being written does not hold the others back.
                read_bytes += s
                    .transcript_path
                    .as_deref()
                    .and_then(|p| std::fs::metadata(p).ok())
                    .map_or(0, |m| m.len());
                match read(&s, paths, agents) {
                    Ok(r) if caught_up(&tx, &s, agents)? => {
                        store::replace(&tx, &s.agent, id, &r.main, &r.sub)?;
                        context::add(&tx, id, &r.seen)?;
                        pass.counted += 1;
                    }
                    Ok(_) => {}
                    Err(_) => {
                        store::mark_unreadable(&tx, id)?;
                        pass.unreadable += 1;
                    }
                }
            }
        }
        tx.commit()?;
    }
    pass.left = waiting(db, agents)?;
    if pass.left == 0 && db.meta_get(DONE_KEY)?.is_none() {
        db.meta_set(DONE_KEY, &crate::util::now_ms().to_string())?;
    }
    Ok(pass)
}

/// The transcript the session has now, and its sub-agents' while the original is there. None when
/// the original is gone and eye holds the only copy: nothing a scan could read again. Its stamp is
/// the agent's own (a folder or a database has no file stamp), the one the scan stored.
fn transcript_of(s: &Session, agent: &dyn Agent) -> Option<Transcript> {
    let path = s
        .transcript_path
        .as_deref()
        .map(PathBuf::from)
        .filter(|p| agent.transcript_exists(p))?;
    Some(Transcript {
        project_dir: s.project_dir.clone().unwrap_or_default(),
        session_id: s.id.clone(),
        stamp: agent
            .transcript_stamp(&path)
            .unwrap_or(Stamp { size: 0, mtime: 0 }),
        path,
    })
}

/// Has the scan read the transcript, and every sub-agent's, as far as they go now? A file that
/// grew since waits for the next scan. A transcript with no cursor has nothing a scan could read
/// again (its first read leaves the session to this pass), but a sub-agent file with none will be
/// read whole and added, so the pass waits for that.
fn caught_up(conn: &Connection, s: &Session, agents: &Agents) -> Result<bool> {
    let Some(agent) = agents.of_session(s) else {
        return Ok(true);
    };
    let Some(t) = transcript_of(s, agent.as_ref()) else {
        return Ok(true);
    };
    if let Some(read) = cursor_get(conn, &t.path.to_string_lossy())? {
        if read.stamp != t.stamp {
            return Ok(false);
        }
    }
    for src in agent.subagents(&t).transcripts {
        match cursor_get(conn, &src.path.to_string_lossy())? {
            Some(read) if read.stamp == src.stamp => {}
            _ => return Ok(false),
        }
    }
    Ok(true)
}

/// Count every session that has no tool calls yet, in batches of `BATCH`.
pub fn run_all(db: &mut Db, paths: &Paths, cfg: &Config) -> Result<Pass> {
    let mut total = Pass::default();
    loop {
        let pass = run_batch(db, paths, cfg, BATCH)?;
        total.counted += pass.counted;
        total.unreadable += pass.unreadable;
        total.left = pass.left;
        if pass.counted + pass.unreadable == 0 || pass.left == 0 {
            return Ok(total);
        }
    }
}

/// One batch in the daemon's usage thread, so the board and the picker stay quick. The line to
/// log, when there is something to say.
pub fn round(paths: &Paths, cfg: &Config) -> Option<String> {
    match Db::open(&paths.db_path()).and_then(|mut db| run_batch(&mut db, paths, cfg, BATCH)) {
        Ok(p) if p.counted + p.unreadable > 0 => Some(format!(
            "tool calls: {} sessions counted, {} unreadable, {} to go",
            p.counted, p.unreadable, p.left
        )),
        Ok(_) => None,
        Err(e) => Some(format!("tool calls: {e:#}")),
    }
}

/// How many sessions have no tool calls yet.
pub fn waiting(db: &Db, agents: &Agents) -> Result<usize> {
    let n: i64 = db.conn.query_row(
        &format!("SELECT count(*) {WAITING}"),
        [enabled_ids(agents)],
        |r| r.get(0),
    )?;
    Ok(n as usize)
}

/// What reading a session gives: its own calls, its sub-agents' calls, and what it carried.
struct Counted {
    main: Vec<ToolCall>,
    sub: Vec<ToolCall>,
    seen: Vec<ContextItem>,
}

/// The calls of a session, and what it carried: its transcript (or eye's copy of it when that is
/// gone), and, while the original is there, its sub-agents' transcripts. A sub-agent that cannot
/// be read is left out, as the scan leaves it out of `tok_sub`; the skills it ran count with the
/// session's, what it listed does not.
fn read(s: &Session, paths: &Paths, agents: &Agents) -> Result<Counted> {
    let agent = agents
        .of_session(s)
        .context("the agent of the session is not enabled")?;
    let readable = archive::readable(s, paths, agent.as_ref())?;
    let main = agent.tool_calls(&readable.path)?;
    let mut seen = agent.context_seen(&readable.path)?;
    let mut sub = vec![];
    if let Some(t) = transcript_of(s, agent.as_ref()) {
        for src in agent.subagents(&t).transcripts {
            if let Ok(c) = agent.tool_calls(&src.path) {
                sub.extend(c);
            }
            if let Ok(c) = agent.context_seen(&src.path) {
                seen.extend(c);
            }
        }
    }
    Ok(Counted { main, sub, seen })
}
