//! What a night run could do outside its own folder, and what to check before its folder is opened.
//!
//! The barrier (see `barrier`) keeps a run out of the user's repo, with gaps it cannot close: a
//! command that builds the path of a new top-level file, a ref that only `packed-refs` holds on a
//! platform that does not stop the creation of a path that is missing. So eye also looks:
//!
//! * when a worktree run starts it writes down the refs of the original repo and the names at the
//!   top of the folders the run must leave alone (`outside.json` in the run's folder, which the
//!   run cannot write); when it ends, [`report`] says what is different, and the text goes on top
//!   of the run's diff stat, where it is read before RESUME or BRING;
//! * before RESUME, OPEN FOLDER and BRING, [`verify_folder`] checks that the folder's git pointer
//!   is the one eye made. An agent started in a folder runs git there, and git runs the program a
//!   configuration names (`core.fsmonitor`), so a folder whose pointer the run rewrote must not be
//!   handed to an agent.
//!
//! What differs may be the user's own doing (a branch made at night): the text says what changed,
//! not who did it.

use super::{iso, Run};
use crate::db::Db;
use crate::loose::Probe;
use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

/// The file in a run's folder that holds what the original looked like at the start.
const FILE: &str = "outside.json";
/// Lines of the text listing what changed; the rest is counted.
const SHOWN: usize = 12;
/// Runs' own branches live here: they change by design.
const NIGHT_REFS: &str = "refs/heads/night/";

/// The original repo at the start of a run.
#[derive(Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
struct Start {
    /// `refname -> object id`, without the run branches.
    refs: BTreeMap<String, String>,
    /// For each folder the run must leave alone, the names directly in it.
    tops: BTreeMap<String, BTreeSet<String>>,
}

/// Every ref of `repo` with its object id, the `night/` branches left out. None when git said no.
fn refs_of(p: &dyn Probe, repo: &Path) -> Option<BTreeMap<String, String>> {
    let out = p.git(repo, &["for-each-ref", "--format=%(refname) %(objectname)"])?;
    Some(
        out.lines()
            .filter_map(|l| l.split_once(' '))
            .filter(|(name, _)| !name.starts_with(NIGHT_REFS))
            .map(|(n, o)| (n.to_string(), o.to_string()))
            .collect(),
    )
}

/// The names directly in a folder.
fn names_in(dir: &Path) -> BTreeSet<String> {
    std::fs::read_dir(dir)
        .map(|rd| {
            rd.flatten()
                .map(|e| e.file_name().to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default()
}

/// The folders whose top level matters: the repo and the folder the run was planned for.
fn folders(p: &dyn Probe, run: &Run) -> Vec<PathBuf> {
    let folder = PathBuf::from(&run.folder);
    let mut v = vec![];
    if let Some(top) = iso::repo_root(p, &folder) {
        v.push(top);
    }
    if !v.contains(&folder) {
        v.push(folder);
    }
    v
}

/// Write down what the original looks like, in `run_dir`, for a run that is about to start in
/// `made`. Only a run in a worktree of a repo has anything to compare: a copy's original is locked
/// whole.
pub fn record(p: &dyn Probe, run_dir: &Path, run: &Run, made: &iso::Isolation) -> Result<()> {
    if run.mode() != super::Mode::Worktree || made.branch.is_none() {
        return Ok(());
    }
    let dirs = folders(p, run);
    let top = dirs.first().context("the folder is not in a repo")?;
    let start = Start {
        refs: refs_of(p, top).context("git could not list the refs")?,
        tops: dirs
            .iter()
            .map(|d| (d.to_string_lossy().into_owned(), names_in(d)))
            .collect(),
    };
    crate::files::write_file(&run_dir.join(FILE), &serde_json::to_vec(&start)?, 0o600)
}

fn short(id: &str) -> &str {
    id.get(..7).unwrap_or(id)
}

/// `main moved`, `v9 added`: one line for a ref that differs.
fn ref_line(name: &str, was: Option<&str>, now: Option<&str>) -> String {
    let (kind, short_name) = if let Some(n) = name.strip_prefix("refs/heads/") {
        ("branch", n)
    } else if let Some(n) = name.strip_prefix("refs/tags/") {
        ("tag", n)
    } else if let Some(n) = name.strip_prefix("refs/remotes/") {
        ("remote-tracking branch", n)
    } else {
        ("ref", name)
    };
    match (was, now) {
        (Some(a), Some(b)) => format!("{kind} {short_name} moved {} -> {}", short(a), short(b)),
        (None, Some(b)) => format!("{kind} {short_name} added at {}", short(b)),
        (Some(a), None) => format!("{kind} {short_name} removed (was {})", short(a)),
        (None, None) => String::new(),
    }
}

/// The text for what differs from the start: every ref that moved, appeared or went, and every
/// new name at the top of a folder. Empty when nothing differs, or when there is nothing written
/// down (a run that started before this check, a copy, a plain folder).
pub fn report(p: &dyn Probe, run_dir: &Path, run: &Run) -> String {
    let Some(start) = std::fs::read(run_dir.join(FILE))
        .ok()
        .and_then(|b| serde_json::from_slice::<Start>(&b).ok())
    else {
        return String::new();
    };
    let mut lines = vec![];
    let top = folders(p, run).into_iter().next();
    if let Some(now) = top.as_deref().and_then(|t| refs_of(p, t)) {
        let names: BTreeSet<&String> = start.refs.keys().chain(now.keys()).collect();
        for n in names {
            let (a, b) = (start.refs.get(n), now.get(n));
            if a != b {
                lines.push(ref_line(n, a.map(String::as_str), b.map(String::as_str)));
            }
        }
    }
    for (dir, was) in &start.tops {
        let new: Vec<String> = names_in(Path::new(dir)).difference(was).cloned().collect();
        if !new.is_empty() {
            lines.push(format!("new in {dir}: {}", new.join(", ")));
        }
    }
    if lines.is_empty() {
        return String::new();
    }
    let more = lines.len().saturating_sub(SHOWN);
    lines.truncate(SHOWN);
    if more > 0 {
        lines.push(format!("... and {more} more"));
    }
    format!(
        "WARNING: your repo changed outside the run's folder while it ran. If you did not do this, look before you resume the run or bring anything in:\n  {}",
        lines.join("\n  ")
    )
}

/// The text of a run's diff stat with the report of what changed outside in front of it.
pub fn with_report(report: &str, diff_stat: String) -> String {
    match (report.is_empty(), diff_stat.is_empty()) {
        (true, _) => diff_stat,
        (false, true) => report.to_string(),
        (false, false) => format!("{report}\n\n{diff_stat}"),
    }
}

/// The `.git` of the repo a folder is in, when that is a folder (a plain repo, not a worktree).
fn original_git(folder: &Path) -> Option<PathBuf> {
    for d in folder.ancestors() {
        let g = d.join(".git");
        if g.is_dir() {
            return Some(g);
        }
        if g.exists() {
            return None;
        }
    }
    None
}

fn real(p: &Path) -> PathBuf {
    p.canonicalize().unwrap_or_else(|_| p.to_path_buf())
}

/// Is the pointer of the worktree `root` what `git worktree add` wrote: `gitdir: <repo>/.git/
/// worktrees/<name>` (relative to `root` when `worktree.useRelativePaths` is on), a folder whose
/// `commondir` is `../..` and whose `gitdir` leads back to this pointer, in the repo the run was
/// planned for.
fn check_pointer(root: &Path, folder: &Path) -> Result<()> {
    let git = root.join(".git");
    let text = std::fs::read_to_string(&git).context("it cannot be read")?;
    let said = text
        .strip_suffix('\n')
        .unwrap_or(&text)
        .strip_prefix("gitdir: ")
        .filter(|p| !p.is_empty() && !p.contains('\n'))
        .with_context(|| {
            format!(
                "it reads {:?}, not `gitdir: <repo>/.git/worktrees/<name>`",
                text.trim()
            )
        })?;
    let admin = root
        .join(said)
        .canonicalize()
        .with_context(|| format!("it points at {said}, which is not there"))?;
    let common = admin
        .parent()
        .filter(|w| w.file_name().is_some_and(|n| n == "worktrees"))
        .and_then(Path::parent)
        .with_context(|| {
            format!(
                "it points at {}, which is not a worktree's folder in a repo",
                admin.display()
            )
        })?;
    anyhow::ensure!(
        !real(&admin).starts_with(real(root)),
        "it points at {}, inside the run's own folder",
        admin.display()
    );
    let read = |name: &str| std::fs::read_to_string(admin.join(name)).unwrap_or_default();
    anyhow::ensure!(
        read("commondir").trim() == "../..",
        "the folder it points at ({}) has another `commondir`",
        admin.display()
    );
    let back = read("gitdir");
    anyhow::ensure!(
        real(&admin.join(back.trim())) == real(&git),
        "the folder it points at ({}) leads back to {:?}, not here",
        admin.display(),
        back.trim()
    );
    if let Some(orig) = original_git(folder) {
        anyhow::ensure!(
            real(common) == real(&orig),
            "it points into {}, not into your repo's {}",
            common.display(),
            orig.display()
        );
    }
    Ok(())
}

/// Refuse to open a run's folder in which the run changed the git pointer. Called before RESUME,
/// OPEN FOLDER and BRING: git runs a program that the configuration it finds names, and the
/// pointer decides which configuration that is. A worktree must still point at its own folder in
/// your repo's `.git/worktrees`; the copy of a repo must have a `.git` folder of its own; a copy of a
/// plain folder must have none (it had none when it was made, and one made since may carry
/// settings).
pub fn verify_folder(run: &Run) -> Result<()> {
    let Some(root) = run.worktree.as_deref().map(Path::new) else {
        return Ok(());
    };
    let git = root.join(".git");
    let kind = std::fs::symlink_metadata(&git).ok();
    let checked = if run.branch.is_none() {
        match kind {
            None => Ok(()),
            Some(_) => Err(anyhow::anyhow!(
                "the copy has a .git that it did not have when it was made, and git settings in it could run a program"
            )),
        }
    } else if run.mode() == super::Mode::Copy {
        match kind {
            Some(m) if m.is_dir() => Ok(()),
            _ => Err(anyhow::anyhow!(
                "the copy's .git is not a folder of its own any more"
            )),
        }
    } else {
        match kind {
            Some(m) if m.is_file() => check_pointer(root, Path::new(&run.folder)),
            Some(_) => Err(anyhow::anyhow!("its .git is not a plain file any more")),
            None => Err(anyhow::anyhow!("its .git is gone")),
        }
    };
    if let Err(e) = checked {
        bail!(
            "eye did not open {}: the run changed what git there follows ({e:#}), and git runs the programs its configuration names. Look at the folder yourself, or discard the run",
            root.display()
        );
    }
    Ok(())
}

/// The check of [`verify_folder`] for a session that is about to be opened in `cwd`: it applies
/// when `cwd` is inside the folder of a night run.
pub fn check_cwd(db: &Db, cwd: &str) -> Result<()> {
    let here = real(Path::new(cwd));
    for run in super::list(db, false)? {
        if run
            .worktree
            .as_deref()
            .is_some_and(|w| here.starts_with(real(Path::new(w))))
        {
            verify_folder(&run)?;
        }
    }
    Ok(())
}
