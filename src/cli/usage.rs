//! `eye usage`: what the sessions of the last days used and cost, and where the plan limits stand.

use super::usage_carried;
use super::Global;
use crate::tools;
use crate::usage::{backfill, prices, report, series};
use crate::util::{fmt_tokens, now_ms, printable};
use anyhow::{bail, Result};

pub fn run(g: &Global, days: i64, by: &str, by_day: bool, json: bool) -> Result<()> {
    match by {
        "tool" => return run_tools(g, days, by_day, json),
        "program" => return run_programs(g, days, by_day, json),
        "carried" => return run_carried(g, days, by_day, json),
        _ => {}
    }
    let Some(by) = report::By::parse(by) else {
        bail!("--by takes project, folder, agent, model or session, or tool for tool calls, program for the programs shell lines ran, or carried for what each agent loads, not '{by}'");
    };
    if days < 1 {
        bail!("--days takes a number of days from 1");
    }
    if by_day && !matches!(by, report::By::Project | report::By::Model) {
        bail!(
            "--by-day splits the days by project or model, not by '{}'",
            by.name()
        );
    }
    let mut env = g.open_reading()?;
    // Sessions read before usage by day existed are counted now, so the numbers are whole. A
    // database that cannot be written shows what the daemon has counted.
    if !env.db.is_read_only() {
        backfill::run_all(&mut env.db, &env.paths, &env.agents)?;
    }
    let now = now_ms();
    let r = report::build(
        &env.db.conn,
        &env.cfg.usage,
        &env.agents,
        days,
        by,
        now,
        &crate::worked::summary::local_offset_ms,
    )?;
    let by_day = by_day.then(|| {
        series::build(
            &env.db.conn,
            &env.cfg.usage,
            days,
            by,
            now,
            &crate::worked::summary::local_offset_ms,
        )
    });
    if json {
        let mut v = r.json(now);
        if let Some(s) = by_day {
            v["series"] = s?.json();
        }
        println!("{v}");
        return Ok(());
    }
    for l in r.limit_lines(now) {
        println!("{l}");
    }
    if !r.limits.is_empty() {
        println!();
    }
    println!(
        "{} to {} ({} day{}), by {}",
        r.from,
        r.to,
        r.days,
        if r.days == 1 { "" } else { "s" },
        by.name()
    );
    if r.rows.is_empty() {
        println!("no usage in this window");
        println!("{}", prices::LABEL);
        return Ok(());
    }
    if let Some(s) = by_day {
        return print_days(&r, &s?);
    }
    let width = r
        .rows
        .iter()
        .map(|x| display_name(by, x).chars().count())
        .max()
        .unwrap_or(0)
        .clamp(8, 48);
    println!(
        "{:<width$}  {:>8}  {:>8}  {:>8}  {:>10}",
        by.name(),
        "in",
        "out",
        "cache",
        "est. cost"
    );
    let line = |name: &str, s: &report::Sum| {
        println!(
            "{:<width$}  {:>8}  {:>8}  {:>8}  {:>10}",
            crate::util::head_chars(name, width),
            fmt_tokens(s.t[0]),
            fmt_tokens(s.t[1]),
            fmt_tokens(s.t[2] + s.t[3]),
            s.cost_text()
        );
    };
    for row in &r.rows {
        line(&display_name(by, row), &row.sum);
    }
    line("total", &r.totals);
    println!("{}", prices::LABEL);
    if r.totals.unpriced > 0 {
        println!(
            "{} tokens are on models without a price (see [usage.prices] in docs/config.md)",
            fmt_tokens(r.totals.unpriced)
        );
    }
    if r.backfill_left > 0 {
        println!(
            "{} sessions are still being counted in the background",
            r.backfill_left
        );
    }
    Ok(())
}

/// One row per day, the days with no usage included, then the total.
fn print_days(r: &report::Report, s: &series::Series) -> Result<()> {
    println!(
        "{:<10}  {:>8}  {:>8}  {:>8}  {:>10}",
        "day", "in", "out", "cache", "est. cost"
    );
    for (day, sum) in s.day_totals() {
        println!(
            "{day:<10}  {:>8}  {:>8}  {:>8}  {:>10}",
            fmt_tokens(sum.t[0]),
            fmt_tokens(sum.t[1]),
            fmt_tokens(sum.t[2] + sum.t[3]),
            sum.cost_text()
        );
    }
    println!(
        "{:<10}  {:>8}  {:>8}  {:>8}  {:>10}",
        "total",
        fmt_tokens(r.totals.t[0]),
        fmt_tokens(r.totals.t[1]),
        fmt_tokens(r.totals.t[2] + r.totals.t[3]),
        r.totals.cost_text()
    );
    println!("{}", prices::LABEL);
    Ok(())
}

fn display_name(by: report::By, row: &report::Row) -> String {
    let name = printable(&row.name).replace('\n', " ");
    match (by, &row.id) {
        (report::By::Session, Some(id)) => {
            format!("{}  {}", crate::util::short_id(id), name)
        }
        _ => name,
    }
}

/// The tool rows `--by tool` prints; the rest are counted in a line.
const TOOL_ROWS: usize = 25;
/// The program rows `--by program` prints.
const PROGRAM_ROWS: usize = 25;
/// The rows `--by carried` prints, the ones carried but unused first.
const CARRIED_ROWS: usize = 40;

/// Open the index and count the tool calls of the sessions that are not counted yet, then build
/// the report `--by tool`, `--by program` and `--by carried` read.
fn tool_report(
    g: &Global,
    days: i64,
    by_day: bool,
    by: &str,
) -> Result<(super::Env, tools::report::Report)> {
    if days < 1 {
        bail!("--days takes a number of days from 1");
    }
    if by_day {
        bail!("--by-day splits the days by project or model, not by '{by}'");
    }
    let mut env = g.open_reading()?;
    // Sessions read before tool calls were kept are counted now, so the numbers are whole. A
    // database that cannot be written shows what the daemon has counted.
    if !env.db.is_read_only() {
        tools::backfill::run_all(&mut env.db, &env.paths, &env.cfg)?;
    }
    let r = tools::report::build(
        &env.db,
        &env.cfg,
        days,
        now_ms(),
        &crate::worked::summary::local_offset_ms,
    )?;
    Ok((env, r))
}

/// `eye usage --by tool`: the tool calls of the last days, with how each ended, sub-agents
/// included.
fn run_tools(g: &Global, days: i64, by_day: bool, json: bool) -> Result<()> {
    let (env, r) = tool_report(g, days, by_day, "tool")?;
    if json {
        println!("{}", r.json());
        return Ok(());
    }
    println!(
        "{} to {} ({} day{}), by tool",
        r.from,
        r.to,
        r.days,
        if r.days == 1 { "" } else { "s" }
    );
    if r.tools.is_empty() {
        println!("no tool calls in this window");
    }
    for a in &r.agents {
        println!("{}: {}", env.agents.short_name(&a.agent), a.text());
    }
    if r.tools.is_empty() {
        return Ok(());
    }
    let many = r.agents.len() > 1;
    let name = |t: &tools::report::ToolRow| {
        let tool = printable(&t.tool).replace('\n', " ");
        if many {
            format!("{} {tool}", t.agent)
        } else {
            tool
        }
    };
    let width = r
        .tools
        .iter()
        .take(TOOL_ROWS)
        .map(|t| name(t).chars().count())
        .max()
        .unwrap_or(0)
        .clamp(8, 48);
    // an outcome the agent's records cannot show is "-", never 0; the total shows it when any agent can
    let line = |name: &str, c: &tools::store::Counts, agents: &[&tools::report::AgentRow]| {
        let cell = |outcome: tools::ToolOutcome, n: i64| {
            if agents.iter().any(|a| a.reports(outcome)) {
                tools::report::commas(n)
            } else {
                "-".to_string()
            }
        };
        println!(
            "{:<width$}  {:>8}  {:>7}  {:>7}  {:>8}  {:>7}  {:>7}  {:>9}",
            crate::util::head_chars(name, width),
            tools::report::commas(c.calls),
            cell(tools::ToolOutcome::Error, c.errors),
            cell(tools::ToolOutcome::Blocked, c.blocked),
            cell(tools::ToolOutcome::Declined, c.declined),
            cell(tools::ToolOutcome::Interrupted, c.interrupted),
            cell(tools::ToolOutcome::Unknown, c.unknown),
            tools::report::bytes_text(c.out_bytes)
        );
    };
    println!(
        "{:<width$}  {:>8}  {:>7}  {:>7}  {:>8}  {:>7}  {:>7}  {:>9}",
        "tool", "calls", "failed", "blocked", "declined", "stopped", "unknown", "results"
    );
    let mut total = tools::store::Counts::default();
    for t in &r.tools {
        total.merge(&t.counts);
    }
    for t in r.tools.iter().take(TOOL_ROWS) {
        let of: Vec<&tools::report::AgentRow> =
            r.agents.iter().filter(|a| a.agent == t.agent).collect();
        line(&name(t), &t.counts, &of);
    }
    if r.tools.len() > TOOL_ROWS {
        println!(
            "and {} more tools (--json lists them all)",
            r.tools.len() - TOOL_ROWS
        );
    }
    line("total", &total, &r.agents.iter().collect::<Vec<_>>());
    println!("failed: the call ran and went wrong. stopped: you interrupted it at the prompt. unknown: a tool that does not exist.");
    if r.agents
        .iter()
        .any(|a| tools::ToolOutcome::ALL.iter().any(|o| !a.reports(*o)))
    {
        println!("-: the agent's records do not show that outcome (not reported, which is not 0; docs/agents.md).");
    }
    let fake: Vec<String> = r
        .tools
        .iter()
        .filter(|t| t.kind == "unknown")
        .map(|t| printable(&t.tool).replace('\n', " "))
        .collect();
    if !fake.is_empty() {
        println!(
            "not a real tool: {} (the agent asked for a name that does not exist)",
            fake.join(", ")
        );
    }
    if r.backfill_left > 0 {
        println!(
            "{} sessions are still being counted in the background",
            r.backfill_left
        );
    }
    Ok(())
}

/// `eye usage --by program`: the programs shell lines ran in the last days, ranked by how often
/// each started a command. The ones that mostly filter a pipe are named in one line after the list.
fn run_programs(g: &Global, days: i64, by_day: bool, json: bool) -> Result<()> {
    let (_env, r) = tool_report(g, days, by_day, "program")?;
    if json {
        println!("{}", r.json());
        return Ok(());
    }
    println!(
        "{} to {} ({} day{}), by program",
        r.from,
        r.to,
        r.days,
        if r.days == 1 { "" } else { "s" }
    );
    if r.programs.is_empty() && r.filters.is_empty() {
        println!("no shell commands in this window");
    }
    if !r.programs.is_empty() {
        let width = r
            .programs
            .iter()
            .take(PROGRAM_ROWS)
            .map(|p| p.program.chars().count())
            .max()
            .unwrap_or(0)
            .clamp(7, 32);
        println!("{:<width$}  {:>8}  {:>8}", "program", "starts", "lines");
        for p in r.programs.iter().take(PROGRAM_ROWS) {
            println!(
                "{:<width$}  {:>8}  {:>8}",
                p.program,
                tools::report::commas(p.starts),
                tools::report::commas(p.lines)
            );
        }
        if r.programs.len() > PROGRAM_ROWS {
            println!(
                "and {} more programs (--json lists them all)",
                r.programs.len() - PROGRAM_ROWS
            );
        }
    }
    let filters = r.filters_text();
    if !filters.is_empty() {
        println!("{filters}");
    }
    if !r.programs.is_empty() {
        println!("{}", tools::report::PROGRAMS_NOTE);
    }
    if r.backfill_left > 0 {
        println!(
            "{} sessions are still being counted in the background",
            r.backfill_left
        );
    }
    Ok(())
}

/// `eye usage --by carried`: what each agent loads into a session, carried but unused first, with
/// the server's note for every row.
fn run_carried(g: &Global, days: i64, by_day: bool, json: bool) -> Result<()> {
    let (env, r) = tool_report(g, days, by_day, "carried")?;
    let v = r.json();
    if json {
        println!("{v}");
        return Ok(());
    }
    println!(
        "{} to {} ({} day{}), carried",
        r.from,
        r.to,
        r.days,
        if r.days == 1 { "" } else { "s" }
    );
    let rows = v["carried"].as_array().map_or(&[][..], Vec::as_slice);
    if rows.is_empty() {
        println!("nothing carried is reported for this window");
        return Ok(());
    }
    let name = |id: &str| env.agents.short_name(id).to_string();
    for l in usage_carried::lines(&rows[..rows.len().min(CARRIED_ROWS)], &name) {
        println!("{l}");
    }
    if rows.len() > CARRIED_ROWS {
        println!(
            "and {} more (--json lists them all)",
            rows.len() - CARRIED_ROWS
        );
    }
    println!("{}", usage_carried::HELP);
    if r.backfill_left > 0 {
        println!(
            "{} sessions are still being counted in the background",
            r.backfill_left
        );
    }
    Ok(())
}
