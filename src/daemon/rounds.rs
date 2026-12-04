//! The rounds the daemon runs: a tick, the quiet sessions, loose ends, usage and the night shift.

use super::events::{apply_unplaced, drain_queue};
use super::files::log;
use crate::agents;
use crate::archive;
use crate::config::Config;
use crate::db::{meta_set, Db};
use crate::paths::Paths;
use crate::quiet::Quiet;
use crate::scan;
use crate::summarize;
use crate::tools;
use crate::turns;
use crate::usage;
use crate::util::{now_ms, short_id};
use crate::worked;
use anyhow::Result;
use rusqlite::params;
use std::time::Duration;

/// How often the daemon looks for loose ends (what sessions left behind).
const LOOSE_EVERY: Duration = Duration::from_secs(300);

/// The least time between two scans when a session just ended or stopped.
const LOOSE_MIN_GAP: Duration = Duration::from_secs(20);

const SUMMARIES_PER_ROUND: usize = 3;

const EVENT_KEEP_MS: i64 = 30 * 24 * 3600 * 1000;

/// Is a loose-ends scan due? The first one at once, then every five minutes, and a short while
/// after a session ended or stopped.
pub(super) fn loose_due(since_last: Option<Duration>, flagged: bool) -> bool {
    match since_last {
        None => true,
        Some(d) => d >= LOOSE_EVERY || (flagged && d >= LOOSE_MIN_GAP),
    }
}

/// One loose-ends scan, stored. Failures go to the log; the scan only reads.
pub(super) fn loose_round(paths: &Paths, cfg: &Config) {
    let r = Db::open(&paths.db_path())
        .and_then(|db| crate::loose::scan_and_store(&db, cfg, &agents::enabled(cfg), now_ms()));
    if let Err(e) = r {
        log(paths, &format!("leftovers scan: {e:#}"));
    }
}

/// One batch of the usage-by-day backfill (and then of the turn events, the tool calls and the
/// questions asked, each with its own batch). It runs in its own thread, never in the 2 s tick: a
/// large transcript is read while the database's write lock is held, and the tick's hook drain
/// would wait behind it.
pub(super) fn usage_round(paths: &Paths, cfg: &Config) {
    let r = Db::open(&paths.db_path()).and_then(|mut db| {
        usage::backfill::run_batch(
            &mut db,
            paths,
            &agents::enabled(cfg),
            usage::backfill::BATCH,
        )
    });
    match r {
        Ok(p) if p.counted + p.unreadable > 0 => log(
            paths,
            &format!(
                "usage by day: {} sessions counted, {} unreadable, {} to go",
                p.counted, p.unreadable, p.left
            ),
        ),
        Ok(_) => {}
        Err(e) => log(paths, &format!("usage by day: {e:#}")),
    }
    if let Some(line) = turns::backfill::round(paths, cfg) {
        log(paths, &line);
    }
    if let Some(line) = tools::backfill::round(paths, cfg) {
        log(paths, &line);
    }
    if let Some(line) = crate::asked::backfill::round(paths, cfg) {
        log(paths, &line);
    }
}

/// One look at the agents' memory: today's reading of each index and the transcripts that changed
/// since the last look (what files were opened). The config is read again, so an agent switched
/// off since is left alone. Failures go to the log.
pub(super) fn memory_round(paths: &Paths, cfg: &Config) {
    let cfg = cfg.fresh(&paths.config_path());
    if let Err(e) = crate::memory::refresh_all(paths, &cfg) {
        log(paths, &format!("memory: {e:#}"));
    }
}

/// One pass of the night shift. The config is read again, so a switch made on the board or with
/// `eye night on` counts at the next pass; a run that already goes is watched even when the shift
/// was switched off since. Failures go to the log.
pub(super) fn night_round(paths: &Paths, cfg: &Config) {
    let cfg = cfg.fresh(&paths.config_path());
    let agents = agents::enabled(&cfg);
    let sys = crate::night::sched::RealSys::new(paths, &cfg, &agents);
    let r = Db::open(&paths.db_path())
        .and_then(|mut db| crate::night::sched::tick(&mut db, &sys, &cfg));
    match r {
        Ok(p) if p.started.is_empty() && p.finished.is_empty() && p.stopped.is_empty() => {}
        Ok(p) => log(
            paths,
            &format!(
                "night: started {:?}, finished {:?}, stopped {:?}",
                p.started, p.finished, p.stopped
            ),
        ),
        Err(e) => log(paths, &format!("night: {e:#}")),
    }
}

/// A session of the worker round: id, last activity, whether it needs a summary, and origin.
pub type QuietRow = (String, i64, bool, Option<String>);

/// Sessions with no activity for `quiet_minutes`, or whose SessionEnd arrived after their last
/// activity, and that are not busy. A folder `[exclude]` leaves out has none: nothing is summarized
/// or archived there, even when the session was indexed before the folder was excluded.
pub fn quiet_sessions(db: &Db, cfg: &Config, now: i64) -> Result<Vec<QuietRow>> {
    let quiet_ms = cfg.summary.quiet_minutes as i64 * 60_000;
    let mut st = db.conn.prepare(
        "SELECT s.id, s.last_activity_at,
                (s.summary_at IS NULL OR s.last_activity_at > s.summary_at) AS needs_summary, s.origin,
                s.cwd
         FROM session s
         WHERE s.transcript_state='present' AND s.kind IS NOT 'history_only'
           AND s.live_status IS NOT 'busy' AND s.last_activity_at IS NOT NULL
           AND (?1 - s.last_activity_at >= ?2
                OR EXISTS(SELECT 1 FROM event e WHERE e.session_id=s.id AND e.kind='SessionEnd'
                          AND e.ts >= s.last_activity_at))
         ORDER BY s.last_activity_at DESC",
    )?;
    let rows = st.query_map(params![now, quiet_ms], |r| {
        Ok((
            (
                r.get::<_, String>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, bool>(2)?,
                r.get::<_, Option<String>>(3)?,
            ),
            r.get::<_, Option<String>>(4)?,
        ))
    })?;
    let mut out = vec![];
    for row in rows {
        let (row, cwd) = row?;
        if !cwd.is_some_and(|c| cfg.is_excluded(&c)) {
            out.push(row);
        }
    }
    Ok(out)
}

/// One worker round: summarize recent quiet sessions (when enabled), then archive every quiet
/// session whose transcript changed. A session of an origin `[board] quiet` lists gets no summary
/// here (`eye summarize <id>` still writes one); the key is read from the file each round, so a
/// switch on the board counts at the next.
pub fn quiet_round(db: &mut Db, paths: &Paths, cfg: &Config) -> Result<(usize, usize)> {
    let now = now_ms();
    let quiet = quiet_sessions(db, cfg, now)?;
    let mut summarized = 0;
    if cfg.summary.enabled {
        let horizon = now - cfg.summary.auto_days as i64 * 24 * 3600 * 1000;
        let kept_quiet = Quiet::of(&cfg.fresh(&paths.config_path()));
        let tidies = crate::memory::tidy::session_ids(db)?;
        let mut ids = vec![];
        for (id, last, needs, origin) in &quiet {
            if !needs
                || *last < horizon
                || ids.len() >= SUMMARIES_PER_ROUND
                || kept_quiet.holds(origin.as_deref())
                || tidies.contains(id)
            {
                continue;
            }
            let key = format!("quiet_tried:{id}");
            if db.meta_get(&key)?.as_deref() == Some(last.to_string().as_str()) {
                continue;
            }
            meta_set(&db.conn, &key, &last.to_string())?;
            ids.push(id.clone());
        }
        if !ids.is_empty() {
            let out = summarize::summarize(
                db,
                paths,
                cfg,
                &summarize::Options {
                    ids: ids.clone(),
                    all: false,
                    dry_run: false,
                    max: None,
                    force: false,
                    print_excerpt: false,
                },
            )?;
            for o in &out {
                log(paths, &format!("summary {} {}", short_id(&o.id), o.result));
            }
            summarized = out.iter().filter(|o| o.summary.is_some()).count();
        }
    }
    let mut archived = 0;
    let agents = agents::enabled(cfg);
    for (id, ..) in &quiet {
        match archive::archive_session(db, paths, &agents, id) {
            Ok(archive::Archived::Copied(n)) => {
                archived += 1;
                log(paths, &format!("archived {} ({n} bytes)", short_id(id)));
            }
            Ok(_) => {}
            Err(e) => log(paths, &format!("archive {id}: {e:#}")),
        }
    }
    Ok((summarized, archived))
}

/// Tell about the reminders that came due, once each. While `[remind] notify` is off they are still
/// marked as told, with no notice, so switching it on covers only what falls due afterwards. The
/// file is read again each time, so a switch made while the daemon runs counts at once.
pub(super) fn notify_reminders(
    db: &Db,
    paths: &Paths,
    cfg: &Config,
    send: &mut dyn FnMut(&str, &str),
) {
    let on = crate::remind::notices::is_on(paths, cfg.remind.notify);
    let mut silent = |_: &str, _: &str| {};
    let send: &mut dyn FnMut(&str, &str) = if on { send } else { &mut silent };
    match crate::remind::notify_due(db, now_ms(), send) {
        Ok(0) => {}
        Ok(n) => log(paths, &format!("tick: {n} reminders due")),
        Err(e) => log(paths, &format!("reminders: {e:#}")),
    }
}

/// One pass of the main loop: events, then the incremental scan, a few sessions of the work timeline
/// backfill, then due reminders. (The usage backfill has its own thread, see `usage_round`.)
pub fn tick(db: &mut Db, paths: &Paths, cfg: &Config) -> Result<()> {
    let n = drain_queue(db, paths, &agents::enabled(cfg))?;
    let st = scan::scan(db, cfg, false)?;
    apply_unplaced(db, &agents::enabled(cfg))?;
    if n > 0 || st.files_parsed > 0 {
        log(
            paths,
            &format!(
                "tick: {n} events, {} transcripts changed, {} ms",
                st.files_parsed, st.elapsed_ms
            ),
        );
    }
    match worked::backfill::run_batch(db, paths, cfg, worked::backfill::BATCH) {
        Ok(p) if p.counted + p.unreadable > 0 => log(
            paths,
            &format!(
                "work timeline: {} sessions counted, {} unreadable, {} to go",
                p.counted, p.unreadable, p.left
            ),
        ),
        Ok(_) => {}
        Err(e) => log(paths, &format!("work timeline: {e:#}")),
    }
    notify_reminders(db, paths, cfg, &mut |title, body| {
        if !crate::platform::notify::send(title, body) {
            log(paths, "reminder notice not shown");
        }
    });
    let cutoff = now_ms() - EVENT_KEEP_MS;
    if n == 0
        && db.meta_get("event_pruned_day")?.as_deref() != Some(&(cutoff / 86_400_000).to_string())
    {
        db.conn.execute(
            "DELETE FROM event WHERE kind!='summary' AND ts < ?1",
            [cutoff],
        )?;
        meta_set(
            &db.conn,
            "event_pruned_day",
            &(cutoff / 86_400_000).to_string(),
        )?;
    }
    Ok(())
}
