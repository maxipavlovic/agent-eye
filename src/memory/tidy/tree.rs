//! The files of a memory folder as eye sees them for a tidy run: what is copied, hashed, compared
//! and written back. A folder's *scope* is every regular file in it at any depth, except links and
//! anything whose name starts with a dot (`.git`, `.DS_Store`). What is outside the scope is never
//! copied, never hashed and never touched by APPLY or undo, so a folder that is also a git repo, or
//! holds a link to another folder, comes out of a tidy as it went in.

use anyhow::{bail, Context, Result};
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// Deepest folder looked into, most files, most bytes in all and most bytes of one file. A folder
/// past these is not a memory store, and a copy of it would be no safe thing to replace it with.
pub const MAX_DEPTH: usize = 8;
pub const MAX_FILES: usize = 5_000;
pub const MAX_TOTAL: u64 = 64 << 20;
pub const MAX_FILE: u64 = 16 << 20;

/// One file of a folder.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// The sha256 of its bytes, in hex.
    pub hash: String,
    pub bytes: u64,
}

/// The files of a folder, by path relative to it (with `/` between folders), in name order.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Tree {
    pub files: BTreeMap<String, Entry>,
}

impl Tree {
    /// One hash for the whole folder: its names and the hashes of its files.
    pub fn hash(&self) -> String {
        let mut h = Sha256::new();
        for (name, e) in &self.files {
            h.update(name.as_bytes());
            h.update([0]);
            h.update(e.hash.as_bytes());
            h.update([b'\n']);
        }
        crate::util::hex(&h.finalize())
    }

    /// The names that are in one tree and not in the other, or are in both with other bytes, in
    /// name order.
    pub fn differs(&self, other: &Tree) -> Vec<String> {
        let mut out: Vec<String> = self
            .files
            .iter()
            .filter(|(n, e)| other.files.get(*n).is_none_or(|o| o.hash != e.hash))
            .map(|(n, _)| n.clone())
            .collect();
        out.extend(
            other
                .files
                .keys()
                .filter(|n| !self.files.contains_key(*n))
                .cloned(),
        );
        out.sort();
        out
    }

    /// A tree of the names and hashes a record keeps (sizes are not kept).
    pub fn from_manifest(m: &BTreeMap<String, String>) -> Tree {
        Tree {
            files: m
                .iter()
                .map(|(n, h)| {
                    (
                        n.clone(),
                        Entry {
                            hash: h.clone(),
                            bytes: 0,
                        },
                    )
                })
                .collect(),
        }
    }

    /// The names and hashes only, as the run's record keeps them.
    pub fn manifest(&self) -> BTreeMap<String, String> {
        self.files
            .iter()
            .map(|(n, e)| (n.clone(), e.hash.clone()))
            .collect()
    }
}

/// Is this name one a folder's scope leaves out?
fn hidden(name: &str) -> bool {
    name.starts_with('.')
}

/// Read the folder: every file in scope, hashed.
pub fn scan(dir: &Path) -> Result<Tree> {
    let mut tree = Tree::default();
    let mut total = 0u64;
    walk(dir, "", 0, &mut tree, &mut total)?;
    Ok(tree)
}

fn walk(dir: &Path, prefix: &str, depth: usize, tree: &mut Tree, total: &mut u64) -> Result<()> {
    let rd = std::fs::read_dir(dir).with_context(|| "reading the memory folder".to_string())?;
    for e in rd.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        let Ok(md) = e.path().symlink_metadata() else {
            continue;
        };
        if hidden(&name) || md.file_type().is_symlink() {
            continue;
        }
        let rel = format!("{prefix}{name}");
        if md.is_dir() {
            if depth < MAX_DEPTH {
                walk(&e.path(), &format!("{rel}/"), depth + 1, tree, total)?;
            }
            continue;
        }
        if !md.is_file() {
            continue;
        }
        if md.len() > MAX_FILE {
            bail!("a file in the memory folder is over 16 MB: this is not a memory store eye will copy");
        }
        *total += md.len();
        if tree.files.len() >= MAX_FILES || *total > MAX_TOTAL {
            bail!("the memory folder holds more than 5,000 files or 64 MB: eye will not copy it for a tidy run");
        }
        let bytes = std::fs::read(e.path()).with_context(|| "reading a memory file".to_string())?;
        tree.files.insert(
            rel,
            Entry {
                hash: crate::util::hex(&Sha256::digest(&bytes)),
                bytes: bytes.len() as u64,
            },
        );
    }
    Ok(())
}

/// Copy the files of `tree` from `from` to `to`, keeping each one's mode and modification time (a
/// file the tidy leaves alone then looks the same, to the agent in the copy and, as it is never
/// written back, in the folder).
pub fn copy_files(from: &Path, to: &Path, tree: &Tree) -> Result<()> {
    for name in tree.files.keys() {
        copy_one(&from.join(name), &to.join(name))?;
    }
    Ok(())
}

/// Copy one file, making its folders, with its mode and modification time.
pub fn copy_one(src: &Path, dst: &Path) -> Result<()> {
    if let Some(d) = dst.parent() {
        std::fs::create_dir_all(d)?;
    }
    std::fs::copy(src, dst).context("copying a memory file")?;
    if let Ok(t) = std::fs::metadata(src).and_then(|m| m.modified()) {
        if let Ok(f) = std::fs::File::options().write(true).open(dst) {
            let _ = f.set_modified(t);
        }
    }
    Ok(())
}

/// The path of a name below a folder, refusing a name that climbs out or is not plain.
pub fn below(dir: &Path, name: &str) -> Result<PathBuf> {
    let plain = name
        .split('/')
        .all(|p| !p.is_empty() && p != "." && p != ".." && !p.contains('\\'));
    anyhow::ensure!(plain, "a file name in the copy is not a plain path");
    Ok(dir.join(name))
}

#[cfg(test)]
mod tests;
