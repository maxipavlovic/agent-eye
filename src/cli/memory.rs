//! `eye memory`: how full each agent's memory is, and what in it is unused, stale, oversized or
//! repeated. Names and numbers only: no memory text is read out. `eye memory tidy` plans a night run
//! that proposes a tidier copy, and applies or undoes it when you say so.

use super::args::{MemoryCmd, TidyCmd};
use super::Global;
use crate::memory::tidy::{self, PlanOpts};
use crate::memory::{self, Options};
use crate::night::{self, Limit};
use crate::util::now_ms;
use anyhow::{Context, Result};

pub fn run(g: &Global, json: bool, sub: Option<MemoryCmd>) -> Result<()> {
    match sub {
        None => health(g, json),
        Some(MemoryCmd::Tidy {
            tonight,
            store,
            agent,
            limit,
            sub,
        }) => match sub {
            Some(TidyCmd::Show { run, json }) => show(g, run, json),
            Some(TidyCmd::Diff { run }) => diff(g, run),
            Some(TidyCmd::Apply { run, yes }) => apply(g, run, yes),
            Some(TidyCmd::Undo {
                run,
                yes,
                even_if_changed,
            }) => undo(g, run, yes, even_if_changed),
            None => {
                anyhow::ensure!(
                    tonight,
                    "say when: `eye memory tidy --tonight` plans a tidy for tonight (and `eye memory tidy show|diff|apply|undo <run>` follow one)"
                );
                plan(g, store, agent, limit)
            }
        },
    }
}

fn health(g: &Global, json: bool) -> Result<()> {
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

fn plan(
    g: &Global,
    store: Option<String>,
    agent: Option<String>,
    limit: Option<String>,
) -> Result<()> {
    let env = g.open()?;
    let opts = PlanOpts {
        store,
        agent,
        limit: limit.as_deref().map(Limit::parse).transpose()?,
    };
    let (r, note) = tidy::plan(&env.db, &env.cfg, &env.agents, &opts)?;
    println!(
        "planned run {} for the night of {}: {} (by {})",
        r.id,
        r.night,
        r.prompt.trim_start_matches("Tidy memory: "),
        r.agent
    );
    println!(
        "Nothing in your memory changes until you apply the result: `eye memory tidy show {0}` says what the run did, `eye memory tidy apply {0}` applies it after a backup.",
        r.id
    );
    if let Some(n) = note {
        println!("{n}");
    }
    if !env.cfg.night.enabled {
        println!("The night shift is off: `eye night on` lets it start.");
    }
    Ok(())
}

/// The run, which must be a tidy.
fn tidy_run(env: &super::Env, id: i64) -> Result<night::Run> {
    let r = night::get(&env.db, id)?.context("no such run")?;
    anyhow::ensure!(r.kind == tidy::KIND, "run {id} is not a tidy of memory");
    Ok(r)
}

fn show(g: &Global, id: i64, json: bool) -> Result<()> {
    let env = g.open_reading()?;
    let r = tidy_run(&env, id)?;
    let (rec, st) = tidy::view(&env.paths, &env.agents, &r)
        .context("this run has no tidy record: it has not started")?;
    if json {
        println!("{}", tidy::report::json(&r, &rec, &st));
    } else {
        println!("run {id}: {}, {}", rec.title, r.status);
        for l in tidy::report::lines(&r, &rec, &st) {
            println!("{l}");
        }
        if let Some(d) = r.diff_stat.as_deref().filter(|d| !d.is_empty()) {
            println!("Changed files:");
            for l in d.lines() {
                println!("  {}", crate::util::printable(l));
            }
        }
    }
    Ok(())
}

fn diff(g: &Global, id: i64) -> Result<()> {
    let env = g.open_reading()?;
    let r = tidy_run(&env, id)?;
    let text = tidy::show_diff(&env.paths, &env.agents, &r)?;
    for l in text.lines() {
        println!("{}", crate::util::printable(l));
    }
    Ok(())
}

fn apply(g: &Global, id: i64, yes: bool) -> Result<()> {
    let env = g.open()?;
    let r = tidy_run(&env, id)?;
    let (rec, st) = tidy::view(&env.paths, &env.agents, &r)
        .context("this run has no tidy record: it has not started")?;
    anyhow::ensure!(
        st.can_apply,
        "run {id} cannot be applied: {}",
        st.why_not.as_deref().unwrap_or("not now")
    );
    if !yes {
        let q = format!(
            "Back up {} and replace it with the result of run {id}?",
            rec.title
        );
        if !super::ask::confirm(&q, super::ask::From::Terminal("go on without asking"))? {
            println!("left as it is");
            return Ok(());
        }
    }
    let a = tidy::apply::apply(&env.paths, &env.agents, &r, now_ms())?;
    println!(
        "applied. Your memory was backed up as {} first; `eye memory tidy undo {id}` puts it back.",
        a.backup
    );
    Ok(())
}

fn undo(g: &Global, id: i64, yes: bool, even_if_changed: bool) -> Result<()> {
    let env = g.open()?;
    let r = tidy_run(&env, id)?;
    if !yes {
        let q = format!("Put back the backup that applying run {id} made?");
        if !super::ask::confirm(&q, super::ask::From::Terminal("go on without asking"))? {
            println!("left as it is");
            return Ok(());
        }
    }
    let u = tidy::apply::undo(&env.paths, &env.agents, &r, even_if_changed, now_ms())?;
    println!("undone: {} is back.", u.backup);
    if let Some(b) = u.before_undo {
        println!("Your memory as it was just before is kept as {b}.");
    }
    Ok(())
}
