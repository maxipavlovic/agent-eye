//! `eye memory`: how full each agent's memory is, and what in it is unused, stale, oversized or
//! repeated. Names and numbers only: no memory text is read out.

use super::Global;
use crate::memory::{self, Options};
use crate::util::now_ms;
use anyhow::Result;

pub fn run(g: &Global, json: bool) -> Result<()> {
    let env = g.open_reading()?;
    // The transcripts that changed and today's reading are taken first, so the report is current.
    // A database that cannot be written shows what the daemon has stored.
    let opts = Options {
        refresh: !env.db.is_read_only(),
    };
    let report = memory::build(&env.db, &env.agents, now_ms(), opts)?;
    if json {
        println!("{}", report.json());
    } else {
        for line in report.lines() {
            println!("{line}");
        }
    }
    Ok(())
}
