//! APPLY and undo: the only places eye writes in a memory folder, and only when the person asks.
//!
//! APPLY backs the folder up (a time-stamped folder under `<eye home>/backups/memory/`, checked
//! against the folder before anything is written), refuses when the folder is not what the copy
//! was made from, refuses a copy that broke a rule (`check.rs`), and then makes the folder match
//! the copy: a file the copy changed or added is written through a temp file and a rename, a file
//! the copy removed is removed, and every other file is left alone, so its modification time is
//! too. If the folder does not come out equal to the copy, the backup is put back. Undo puts the
//! backup back the same way.
//!
//! Why not replace the folder with the copy as one rename: the folder may be a link, may sit in a
//! repo with a `.git`, may hold things the copy leaves out, and its files' modification times are
//! what "stale" is worked out from. Writing only what changed keeps all of that as it was.

use super::record::{Applied, Record};
use super::tree::{self, Tree};
use super::{check, find_store};
use crate::agents::Agents;
use crate::night::Run;
use crate::paths::Paths;
use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
use std::path::{Path, PathBuf};

/// Where the backups of memory folders are kept: next to the snapshots of the database, in a
/// folder of their own that the snapshots' rotation never looks into.
pub fn backups_dir(paths: &Paths) -> PathBuf {
    crate::backup::dir(paths).join("memory")
}

/// What a backup says about itself.
#[derive(Debug, Serialize, Deserialize)]
struct Manifest {
    run: i64,
    agent: String,
    store: String,
    at: i64,
    /// Why it was made: `apply` or `undo`.
    why: String,
    /// The hash of the folder it holds.
    hash: String,
}

fn private_dir(dir: &Path) -> Result<()> {
    std::fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(dir)
        .with_context(|| "making the backup folder".to_string())
}

/// `20261204-031500Z-run14-claude-memory-index`.
fn backup_name(at: i64, run: &Run, rec: &Record, why: &str) -> String {
    let stamp = jiff::Timestamp::from_millisecond(at)
        .map(|t| {
            t.to_zoned_datetime(jiff::tz::TimeZone::UTC)
                .datetime()
                .strftime("%Y%m%d-%H%M%SZ")
                .to_string()
        })
        .unwrap_or_else(|_| "0".into());
    let tail = if why == "undo" { "-before-undo" } else { "" };
    format!(
        "{stamp}-run{}-{}-{}{tail}",
        run.id,
        rec.agent,
        crate::night::slug(&rec.store)
    )
}

/// Back the folder up as it is: its files in scope, copied, then read back and compared.
fn back_up(
    paths: &Paths,
    live_dir: &Path,
    live: &Tree,
    run: &Run,
    rec: &Record,
    why: &str,
    now: i64,
) -> Result<String> {
    let root = backups_dir(paths);
    private_dir(&root)?;
    // two backups in one second (an apply, an undo and an apply again) must not share a folder
    let base = backup_name(now, run, rec, why);
    let (mut name, mut n) = (base.clone(), 1);
    while root.join(&name).exists() {
        n += 1;
        name = format!("{base}-{n}");
    }
    let dir = root.join(&name);
    private_dir(&dir)?;
    let files = dir.join("files");
    tree::copy_files(live_dir, &files, live)?;
    let held = tree::scan(&files)?;
    anyhow::ensure!(
        held == *live,
        "the backup does not hold what the folder holds: nothing was changed"
    );
    let m = Manifest {
        run: run.id,
        agent: rec.agent.clone(),
        store: rec.store.clone(),
        at: now,
        why: why.into(),
        hash: live.hash(),
    };
    crate::files::write_private(&dir.join("manifest.json"), &serde_json::to_string(&m)?)?;
    Ok(name)
}

/// A name that is safe to write below `dir`: no part of it is a link.
fn no_links(dir: &Path, name: &str) -> Result<PathBuf> {
    let mut p = dir.to_path_buf();
    for part in name.split('/') {
        p.push(part);
        if let Ok(md) = p.symlink_metadata() {
            anyhow::ensure!(
                !md.file_type().is_symlink(),
                "{name} is, or sits below, a link in your memory folder: eye does not write through links"
            );
        }
    }
    Ok(p)
}

/// Write one file below `live_dir` through a temp file in the same folder and a rename.
fn write_one(live_dir: &Path, from: &Path, name: &str) -> Result<()> {
    let target = no_links(live_dir, name)?;
    if let Ok(md) = target.symlink_metadata() {
        anyhow::ensure!(
            md.is_file(),
            "{name} is not a plain file in your memory folder"
        );
    }
    let dir = target.parent().context("a file with no folder")?;
    std::fs::create_dir_all(dir)?;
    let file = target.file_name().unwrap_or_default().to_string_lossy();
    let tmp = dir.join(format!(".{file}.eye-tmp"));
    let _ = std::fs::remove_file(&tmp);
    let bytes = std::fs::read(from)?;
    let mode = std::fs::metadata(from).map_or(0o644, |m| m.permissions().mode() & 0o777);
    {
        use std::io::Write;
        let mut f = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&tmp)?;
        f.set_permissions(std::fs::Permissions::from_mode(mode))?;
        f.write_all(&bytes)?;
        f.sync_all()?;
        if let Ok(t) = std::fs::metadata(from).and_then(|m| m.modified()) {
            let _ = f.set_modified(t);
        }
    }
    std::fs::rename(&tmp, &target).inspect_err(|_| {
        let _ = std::fs::remove_file(&tmp);
    })?;
    Ok(())
}

/// Make the folder's files in scope equal to those of `src`, writing only what differs.
fn sync(live_dir: &Path, live: &Tree, src_dir: &Path, src: &Tree) -> Result<()> {
    for (name, e) in &src.files {
        if live.files.get(name).is_some_and(|l| l.hash == e.hash) {
            continue;
        }
        write_one(live_dir, &tree::below(src_dir, name)?, name)?;
    }
    for name in live.files.keys().filter(|n| !src.files.contains_key(*n)) {
        let p = no_links(live_dir, name)?;
        std::fs::remove_file(&p).with_context(|| format!("removing {name}"))?;
    }
    Ok(())
}

/// Sync, and make sure the folder is now what `src` is; if not, put `rollback` back.
fn sync_checked(
    live_dir: &Path,
    live: &Tree,
    src_dir: &Path,
    src: &Tree,
    rollback: (&Path, &Tree),
) -> Result<()> {
    let done = sync(live_dir, live, src_dir, src).and_then(|()| {
        let now = tree::scan(live_dir)?;
        anyhow::ensure!(
            now.hash() == src.hash(),
            "the folder does not match what was meant to be written"
        );
        Ok(())
    });
    if let Err(e) = done {
        // put the folder back as it was before this call
        let now = tree::scan(live_dir).unwrap_or_default();
        let back = sync(live_dir, &now, rollback.0, rollback.1);
        bail!(
            "{e:#}; {}",
            if back.is_ok() {
                "your memory was put back as it was"
            } else {
                "putting your memory back failed too: the backup holds it, and eye memory tidy undo puts it back"
            }
        );
    }
    Ok(())
}

/// The folder as it is now, and where it is, for the run's store.
fn live_of(agents: &Agents, run: &Run, rec: &Record) -> Result<(PathBuf, Tree)> {
    let store = find_store(agents, run, rec)
        .context("eye does not find that memory store any more, so it will not write to it")?;
    let t = tree::scan(&store.dir)?;
    Ok((store.dir, t))
}

/// The hash of the folder now: whether it is what the copy was made from. None when the store is
/// not found any more.
pub fn live_unchanged(agents: &Agents, run: &Run, rec: &Record) -> Option<bool> {
    let (_, t) = live_of(agents, run, rec).ok()?;
    Some(Some(t.hash().as_str()) == run.base_ref.as_deref())
}

/// A sentence naming the files that differ, for a refusal.
fn names(list: &[String]) -> String {
    let mut out = list.iter().take(6).cloned().collect::<Vec<_>>().join(", ");
    if list.len() > 6 {
        out += &format!(" and {} more", list.len() - 6);
    }
    out
}

/// APPLY: back up, check, write. Everything that can refuse does so before the first write.
pub fn apply(paths: &Paths, agents: &Agents, run: &Run, now: i64) -> Result<Applied> {
    let mut rec = Record::load(paths, run.id)?.context("this run has no tidy record")?;
    anyhow::ensure!(
        run.kind == super::KIND,
        "run {} is not a tidy of memory",
        run.id
    );
    anyhow::ensure!(
        rec.applied.as_ref().is_none_or(|a| a.undone_at.is_some()),
        "run {} is applied already; eye memory tidy undo {} puts your memory back",
        run.id,
        run.id
    );
    anyhow::ensure!(
        run.status == crate::night::DONE && rec.outcome.is_some(),
        "run {} has no result to apply (it is {})",
        run.id,
        run.status
    );
    let copy_dir = super::copy_dir(run).context("the run's copy is gone")?;
    anyhow::ensure!(copy_dir.is_dir(), "the run's copy is gone");
    let (live_dir, live) = live_of(agents, run, &rec)?;
    if Some(live.hash().as_str()) != run.base_ref.as_deref() {
        let was = Tree::from_manifest(&rec.files);
        bail!(
            "your memory changed after the run started ({}), so the result no longer fits it and nothing was changed. Discard this run and tidy again",
            names(&live.differs(&was))
        );
    }
    let copy = tree::scan(&copy_dir)?;
    let verdict = check::compare(&live_dir, &copy_dir, &live, &copy, &rec);
    anyhow::ensure!(
        verdict.problems.is_empty(),
        "the result breaks a rule of the tidy ({}), so nothing was changed. Discard this run and tidy again",
        names(&verdict.problems.iter().map(|p| p.file.clone()).collect::<Vec<_>>())
    );
    let backup = back_up(paths, &live_dir, &live, run, &rec, "apply", now)?;
    let held = backups_dir(paths).join(&backup).join("files");
    let held_tree = tree::scan(&held)?;
    sync_checked(&live_dir, &live, &copy_dir, &copy, (&held, &held_tree))?;
    let applied = Applied {
        at: now,
        backup,
        hash_after: copy.hash(),
        files_after: copy.manifest(),
        undone_at: None,
        undo_backup: None,
    };
    rec.applied = Some(applied.clone());
    rec.save(paths, run.id)?;
    Ok(applied)
}

/// What undo did.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Undone {
    /// The backup that was put back.
    pub backup: String,
    /// The backup of the folder as it was just before, when it had changed since APPLY.
    pub before_undo: Option<String>,
}

/// Undo: put the backup of APPLY back. Refuses when the folder changed since APPLY (the changes
/// would be lost), unless `even_if_changed`; then the folder as it is now is backed up first.
pub fn undo(
    paths: &Paths,
    agents: &Agents,
    run: &Run,
    even_if_changed: bool,
    now: i64,
) -> Result<Undone> {
    let mut rec = Record::load(paths, run.id)?.context("this run has no tidy record")?;
    let applied = rec
        .applied
        .clone()
        .filter(|a| a.undone_at.is_none())
        .with_context(|| format!("run {} is not applied, so there is nothing to undo", run.id))?;
    let held = backups_dir(paths).join(&applied.backup);
    let manifest: Manifest = serde_json::from_str(
        &std::fs::read_to_string(held.join("manifest.json"))
            .context("the backup of this run is not there")?,
    )
    .context("the backup's manifest cannot be read")?;
    let files = held.join("files");
    let kept = tree::scan(&files)?;
    anyhow::ensure!(
        kept.hash() == manifest.hash,
        "the backup has changed since it was made, so eye will not put it back"
    );
    let (live_dir, live) = live_of(agents, run, &rec)?;
    let mut before_undo = None;
    if live.hash() != applied.hash_after {
        if !even_if_changed {
            let after = Tree::from_manifest(&applied.files_after);
            bail!(
                "your memory changed after the tidy was applied ({}); undoing would lose those changes. Nothing was changed. To undo anyway, with the memory as it is now backed up first: eye memory tidy undo {} --even-if-changed",
                names(&live.differs(&after)),
                run.id
            );
        }
        before_undo = Some(back_up(paths, &live_dir, &live, run, &rec, "undo", now)?);
    }
    let rollback_dir = rollback_dir(paths, run)?;
    tree::copy_files(&live_dir, &rollback_dir, &live)?;
    let result = sync_checked(&live_dir, &live, &files, &kept, (&rollback_dir, &live));
    let _ = std::fs::remove_dir_all(&rollback_dir);
    result?;
    if let Some(a) = rec.applied.as_mut() {
        a.undone_at = Some(now);
        a.undo_backup = before_undo.clone();
    }
    rec.save(paths, run.id)?;
    Ok(Undone {
        backup: applied.backup,
        before_undo,
    })
}

/// A folder of the run's own to hold a copy of the memory while undo writes, so that a failed
/// write can be put back.
fn rollback_dir(paths: &Paths, run: &Run) -> Result<PathBuf> {
    let d = crate::night::run_dir(paths, run.id).join("undo-rollback");
    let _ = std::fs::remove_dir_all(&d);
    private_dir(&d)?;
    Ok(d)
}

#[cfg(test)]
mod tests;
