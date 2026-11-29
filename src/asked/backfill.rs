//! Sessions read before eye kept their questions have their cursors at the end of their files, so
//! the normal read never sees the questions they asked. The back-fill reads those from the
//! transcript, or from eye's archive copy when the original is gone, newest first, a few per pass,
//! and touches nothing else (no cursor, output, token count or summary). A session is read whole
//! once, which `store::seen_key` records: the daemon does a few per tick and `eye scan` all of
//! them. It stores what the whole read found over whatever a normal read stored of the session
//! meanwhile, and a question is one row whoever stores it, so nothing is stored twice. When none is
//! left the pass writes `asked_backfilled_at` to `meta`.

use super::store;
use crate::agents::{Agents, Asked, PROMPTS_CAP, REPLIES_CAP};
use crate::archive;
use crate::config::Config;
use crate::db::{fts_write, Db};
use crate::model::Session;
use crate::paths::Paths;
use anyhow::{Context, Result};
use rusqlite::{params, TransactionBehavior};

/// Sessions the daemon reads per pass, so the board and the picker stay quick.
pub const BATCH: usize = 5;
/// A pass stops early after this long, so a few very long transcripts do not hold up the daemon.
const PASS_BUDGET: std::time::Duration = std::time::Duration::from_secs(1);
/// A pass stops starting new sessions after reading this many bytes of transcripts (the first
/// session of a pass is always read, so a huge one still gets done, alone).
const PASS_BYTES: u64 = 32 << 20;
/// `meta` key set when no session is waiting any more.
pub const DONE_KEY: &str = "asked_backfilled_at";

/// What a pass did.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct Pass {
    pub read: usize,
    pub unreadable: usize,
    /// Sessions still waiting for the next pass.
    pub left: usize,
}

/// The sessions to read: those of an enabled agent that have a transcript or a copy of one and
/// were not read whole yet (a session of an agent that is switched off waits until it is switched
/// on).
const WAITING: &str = "FROM session s WHERE transcript_state IN ('present','archived')
    AND agent IN (SELECT value FROM json_each(?1))
    AND NOT EXISTS (SELECT 1 FROM meta m WHERE m.key='asked_seen:'||s.id)";

fn enabled_ids(agents: &Agents) -> String {
    serde_json::json!(agents.iter().map(|a| a.id()).collect::<Vec<_>>()).to_string()
}

/// Read up to `limit` sessions that were not read yet, the most recently active first.
pub fn run_batch(db: &mut Db, paths: &Paths, cfg: &Config, limit: usize) -> Result<Pass> {
    let agents = &crate::agents::enabled(cfg);
    let ids: Vec<String> = db
        .conn
        .prepare(&format!(
            "SELECT id {WAITING} ORDER BY last_activity_at DESC"
        ))?
        .query_map(params![enabled_ids(agents)], |r| r.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    let mut pass = Pass::default();
    let started = std::time::Instant::now();
    let mut read_bytes = 0u64;
    for id in &ids {
        if started.elapsed() > PASS_BUDGET
            || read_bytes >= PASS_BYTES
            || pass.read + pass.unreadable >= limit
        {
            break;
        }
        let Some(s) = db.session_by_id(id)? else {
            continue;
        };
        read_bytes += s
            .transcript_path
            .as_deref()
            .and_then(|p| std::fs::metadata(p).ok())
            .map_or(0, |m| m.len());
        // The file is read while the write lock is held: a scan in another process that stores
        // between this read and the store would otherwise be overwritten by an older read.
        let tx = db
            .conn
            .transaction_with_behavior(TransactionBehavior::Immediate)?;
        if !store::is_seen(&tx, id)? {
            if s.cwd.as_deref().is_some_and(|c| cfg.is_excluded(c)) {
                // left out like the scan leaves it out, and done, so it is not asked for again
                store::record(&tx, id, &[], true)?;
                pass.read += 1;
            } else {
                match read(&s, paths, agents) {
                    Ok(items) => {
                        store::record(&tx, id, &items, true)?;
                        fts_write(&tx, id, "", "", false, PROMPTS_CAP, REPLIES_CAP)?;
                        pass.read += 1;
                    }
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

/// Read every session that was not read yet, in batches of `BATCH`.
pub fn run_all(db: &mut Db, paths: &Paths, cfg: &Config) -> Result<Pass> {
    let mut total = Pass::default();
    loop {
        let pass = run_batch(db, paths, cfg, BATCH)?;
        total.read += pass.read;
        total.unreadable += pass.unreadable;
        total.left = pass.left;
        if pass.read + pass.unreadable == 0 || pass.left == 0 {
            return Ok(total);
        }
    }
}

/// One batch in the daemon's usage thread, so the board and the picker stay quick. The line to log,
/// when there is something to say.
pub fn round(paths: &Paths, cfg: &Config) -> Option<String> {
    match Db::open(&paths.db_path()).and_then(|mut db| run_batch(&mut db, paths, cfg, BATCH)) {
        Ok(p) if p.read + p.unreadable > 0 => Some(format!(
            "questions asked: {} sessions read, {} unreadable, {} to go",
            p.read, p.unreadable, p.left
        )),
        Ok(_) => None,
        Err(e) => Some(format!("questions asked: {e:#}")),
    }
}

/// How many sessions were not read yet.
pub fn waiting(db: &Db, agents: &Agents) -> Result<usize> {
    let n: i64 = db.conn.query_row(
        &format!("SELECT count(*) {WAITING}"),
        [enabled_ids(agents)],
        |r| r.get(0),
    )?;
    Ok(n as usize)
}

/// The questions of a session, from its transcript or, when that is gone, eye's copy of it.
fn read(s: &Session, paths: &Paths, agents: &Agents) -> Result<Vec<Asked>> {
    let agent = agents
        .of_session(s)
        .context("the agent of the session is not enabled")?;
    let readable = archive::readable(s, paths, agent.as_ref())?;
    agent.asked(&readable.path)
}
