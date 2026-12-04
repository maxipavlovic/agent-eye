//! The fixture's memory and its tidy: a made-up memory folder in the shape Claude Code writes, the
//! Claude settings that name it, and a finished night run of kind `memory` that the real code made:
//! the copy is prepared by `tidy::prepare`, an agent's edit is done by hand (a section moved, a
//! long line cut), and the result is measured by `tidy::finish`. So the board shows exactly what a
//! night run leaves, and APPLY works on a real folder.

use agent_eye::agents;
use agent_eye::config::Config;
use agent_eye::db::Db;
use agent_eye::memory::tidy;
use agent_eye::night;
use agent_eye::paths::Paths;
use anyhow::{Context, Result};
use rusqlite::params;
use std::path::Path;

/// A memory file in Claude Code's shape: front matter with a type, then the made-up text.
fn note(name: &str, kind: &str, body: &str) -> String {
    format!(
        "---\nname: {name}\ndescription: a made-up note\nmetadata:\n  type: {kind}\n  node_type: memory\n  originSessionId: 0000\n  modified: 2026-11-01\n---\n\n{body}\n"
    )
}

fn line(title: &str, file: &str, hook: &str) -> String {
    format!("- [{title}]({file}) — {hook}\n")
}

/// The memory folder under `dir/memory` and Claude's settings that name it.
fn write_memory(dir: &Path) -> Result<()> {
    let mem = dir.join("memory");
    std::fs::create_dir_all(&mem)?;
    let notes = [
        (
            "user-role.md",
            "user",
            "The user leads a small payments team.",
        ),
        (
            "feedback-plain-words.md",
            "feedback",
            "Answer in plain words, with an example.",
        ),
        (
            "feedback-commit-format.md",
            "feedback",
            "A commit message starts with the ticket key.",
        ),
        (
            "project-billing-recon.md",
            "project",
            "The billing export must show every adjustment.",
        ),
        (
            "project-queue-move.md",
            "project",
            "Invoices move to the new queue in December.",
        ),
        (
            "reference-dashboards.md",
            "reference",
            "The dashboards live in the monitoring tool.",
        ),
    ];
    for (f, k, b) in notes {
        std::fs::write(mem.join(f), note(f, k, b))?;
    }
    let long = "what the export must show so finance can close the month without manual fixes, who checks it before the report goes out, which accounts are left out and why, and where the numbers come from each night";
    let index =
        format!(
        "# Memory\n\n## Who\n{}\n## How to work\n{}{}\n## Projects\n{}{}\n## Where things are\n{}",
        line("User role", "user-role.md", "the user"),
        line("Plain words", "feedback-plain-words.md", "answer plainly"),
        line("Commit format", "feedback-commit-format.md", "ticket key first"),
        line("Billing recon", "project-billing-recon.md", long),
        line("Queue move", "project-queue-move.md", "December"),
        line("Dashboards", "reference-dashboards.md", "monitoring"),
    );
    std::fs::write(mem.join("MEMORY.md"), index)?;
    std::fs::write(
        dir.join("claude/settings.json"),
        serde_json::json!({"autoMemoryDirectory": mem}).to_string(),
    )?;
    Ok(())
}

/// What an agent does in the copy: the section of where things are moves before the projects, and
/// the long line is cut short.
fn tidy_the_copy(copy: &Path) -> Result<()> {
    let p = copy.join("MEMORY.md");
    let text = std::fs::read_to_string(&p)?;
    let (head, rest) = text
        .split_once("## Projects\n")
        .context("the fixture's index has no projects")?;
    let (projects, where_) = rest
        .split_once("## Where things are\n")
        .context("the fixture's index has no places")?;
    let cut: String = projects
        .lines()
        .map(|l| {
            if l.chars().count() > 200 {
                let end = l.find(" — ").map_or(l.len(), |i| i + " — ".len());
                format!(
                    "{}what the export must show so finance can close the month",
                    &l[..end]
                )
            } else {
                l.to_string()
            }
        })
        .collect::<Vec<_>>()
        .join("\n");
    std::fs::write(
        &p,
        format!(
            "{head}## Where things are\n{where_}\n## Projects\n{}\n",
            cut.trim_end()
        ),
    )?;
    Ok(())
}

/// Make the memory and its tidy: a run that is done and waits to be applied, on session `run_session`.
pub fn add(db: &Db, paths: &Paths, dir: &Path, run_session: &str, now: i64) -> Result<()> {
    write_memory(dir)?;
    let mem = dir.join("memory");
    db.conn.execute(
        "INSERT INTO night_run(kind, agent, folder, prompt, night, status, run_session_id, started_at, created_at, isolation)
         VALUES('memory','claude',?1,?2,'2026-11-20','running',?3,?4,?5,'copy')",
        params![
            mem.to_string_lossy(),
            "Tidy memory: Claude · memory index (global)",
            run_session,
            now - 3 * 3_600_000,
            now - 4 * 3_600_000
        ],
    )?;
    let id = db.conn.last_insert_rowid();
    let run = night::get(db, id)?.context("the run just made is gone")?;
    let agents = agents::enabled(&Config::with_claude_dir(&dir.join("claude")));
    let prepared = tidy::prepare(db, paths, &agents, &run, now - 3 * 3_600_000)?;
    tidy_the_copy(&prepared.iso.root.join(tidy::COPY))?;
    db.conn.execute(
        "UPDATE night_run SET status='done', worktree=?2, base_ref=?3, ended_at=?4 WHERE id=?1",
        params![
            id,
            prepared.iso.root.to_string_lossy(),
            prepared.iso.base_ref,
            now - 3 * 3_600_000 + 12 * 60_000
        ],
    )?;
    let run = night::get(db, id)?.context("the run just made is gone")?;
    let (report, stat) = tidy::finish(paths, &agents, &run);
    db.conn.execute(
        "UPDATE night_run SET report=?2, diff_stat=?3 WHERE id=?1",
        params![id, report, stat],
    )?;
    Ok(())
}
