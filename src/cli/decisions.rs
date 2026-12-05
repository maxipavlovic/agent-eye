//! `eye decisions`: what was decided, and what is still open.

use super::Global;
use crate::decisions::{self, models, pass, plural, Options};
use crate::util::now_ms;
use anyhow::{bail, Result};

pub fn run(g: &Global, opts: Options, json: bool) -> Result<()> {
    if opts.limit < 1 {
        bail!("--limit takes a number from 1");
    }
    let mut env = g.open_reading()?;
    // Sessions read before the questions were kept are read now, so the log is whole. A database
    // that cannot be written shows what the daemon has read.
    if !env.db.is_read_only() {
        crate::asked::backfill::run_all(&mut env.db, &env.paths, &env.cfg)?;
    }
    let cwd = std::env::current_dir().ok();
    let log = decisions::build(&env.db, &env.cfg, &opts, cwd.as_deref(), now_ms())?;
    if json {
        println!("{}", log.to_json());
    } else {
        for line in log.lines() {
            println!("{line}");
        }
    }
    Ok(())
}

/// `--read`: the nightly decisions pass, now, with a progress line per session. It reads what one
/// night would, and what does not fit waits for the next run or the night.
pub fn read_now(g: &Global) -> Result<()> {
    let mut env = g.open()?;
    if let Err(why) = models::gate(&env.cfg, &env.agents) {
        bail!("not read: {why}");
    }
    // a session that grew since the last scan is read to its end
    crate::scan::scan(&mut env.db, &env.cfg, false)?;
    let out = pass::run(
        &env.db,
        &env.paths,
        &env.cfg,
        &env.agents,
        now_ms(),
        &mut |l| eprintln!("{l}"),
    )?;
    println!("{}", outcome_line(&out));
    if let Some(why) = out.stopped {
        println!("stopped: {why}");
    }
    Ok(())
}

fn outcome_line(o: &pass::Outcome) -> String {
    if o.read + o.waiting + o.failed == 0 {
        return "Nothing new to read: every session is read to its end.".into();
    }
    let mut line = format!(
        "{} read, {} stored",
        plural(o.read, "session", "sessions"),
        plural(o.written, "item", "items")
    );
    if o.failed > 0 {
        line += &format!(", {} failed", o.failed);
    }
    if o.waiting > 0 {
        line += &format!(
            "; {} still to read: run it again, or the night reads them",
            plural(o.waiting, "session", "sessions")
        );
    }
    line
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_line_says_what_was_read_and_what_waits() {
        let o = |read, written, waiting, failed| pass::Outcome {
            read,
            written,
            waiting,
            failed,
            stopped: None,
        };
        assert_eq!(
            outcome_line(&o(0, 0, 0, 0)),
            "Nothing new to read: every session is read to its end."
        );
        assert_eq!(
            outcome_line(&o(1, 1, 0, 0)),
            "1 session read, 1 item stored"
        );
        assert_eq!(
            outcome_line(&o(30, 212, 41, 2)),
            "30 sessions read, 212 items stored, 2 failed; 41 sessions still to read: run it again, or the night reads them"
        );
    }
}
