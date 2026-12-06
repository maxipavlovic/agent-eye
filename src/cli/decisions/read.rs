//! `eye decisions --read`: the nightly decisions pass, now, with a line for each session.

use crate::cli::Global;
use crate::decisions::pass::{self, Plan, Progress, Take};
use crate::decisions::{models, plural};
use crate::util::{now_ms, printable};
use anyhow::{bail, Result};
use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

/// The width progress lines are cut to when the terminal's is not known.
const WIDTH: usize = 100;
/// The most columns a project name or a reason for a failure takes of a line.
const PROJECT_COLUMNS: usize = 24;
const REASON_COLUMNS: usize = 60;
/// The fewest columns a title keeps, however narrow the terminal.
const TITLE_COLUMNS: usize = 12;

/// `--read`: the pass the night runs, now, for the newest sessions `take` says, several at a time.
/// The progress goes to stderr, and what does not fit waits for the next run or the night.
pub fn read_now(g: &Global, take: Take) -> Result<()> {
    let mut env = g.open()?;
    if let Err(why) = models::gate(&env.cfg, &env.agents) {
        bail!("not read: {why}");
    }
    // a session that grew since the last scan is read to its end
    crate::scan::scan(&mut env.db, &env.cfg, false)?;
    let width = crossterm::terminal::size()
        .ok()
        .map(|(w, _)| usize::from(w))
        .filter(|w| *w > 0)
        .unwrap_or(WIDTH);
    let out = pass::run_plan(
        &env.db,
        &env.paths,
        &env.cfg,
        &env.agents,
        now_ms(),
        Plan::now(take),
        &mut |p| eprintln!("{}", progress_line(&p, width)),
    )?;
    println!("{}", outcome_line(&out));
    if let Some(why) = out.stopped {
        println!("stopped: {why}");
    }
    Ok(())
}

/// What the pass said, as one line of at most `width` columns.
fn progress_line(p: &Progress, width: usize) -> String {
    match p {
        Progress::Start {
            waiting,
            takes,
            parallel,
        } => format!(
            "{} {}; reading up to {takes}, newest first, {parallel} at a time",
            plural(*waiting, "session", "sessions"),
            if *waiting == 1 { "waits" } else { "wait" }
        ),
        Progress::Session {
            n,
            of,
            project,
            title,
            items,
            ..
        } => {
            // a session that failed before a model was asked is not one of the `of`
            let n = n.map_or("-".to_string(), |n| n.to_string());
            let head = format!("[{n}/{of}] {} · ", clip(&plain(project), PROJECT_COLUMNS));
            let tail = match items {
                Ok(k) => format!(" · {}", plural(*k, "item", "items")),
                Err(why) => format!(" · failed: {}", clip(&plain(why), REASON_COLUMNS)),
            };
            let room = width
                .saturating_sub(head.width() + tail.width())
                .max(TITLE_COLUMNS);
            format!("{head}{}{tail}", clip(&plain(title), room))
        }
    }
}

/// A text on one line, with nothing in it a terminal would act on.
fn plain(s: &str) -> String {
    printable(s)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// `s` cut to at most `columns` columns, with `…` where it was cut.
fn clip(s: &str, columns: usize) -> String {
    if s.width() <= columns {
        return s.to_string();
    }
    let mut out = String::new();
    let mut used = 0;
    for ch in s.chars() {
        let w = ch.width().unwrap_or(0);
        if used + w + 1 > columns {
            break;
        }
        out.push(ch);
        used += w;
    }
    out.push('…');
    out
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
    if o.unchanged > 0 {
        line += &format!(
            "; {} nothing new to read",
            plural(o.unchanged, "session had", "sessions had")
        );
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
mod tests;
