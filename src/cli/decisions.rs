//! `eye decisions`: what was decided, and what is still open.

mod read;

use super::Global;
use crate::decisions::{self, Options};
use crate::util::now_ms;
use anyhow::{bail, Result};

pub use read::read_now;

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
