//! The folders a `*** Begin Patch` body writes in.

use std::path::{Component, Path, PathBuf};

/// The files an `apply_patch` text adds, changes, deletes or moves to.
pub fn patch_files(patch: &str) -> Vec<&str> {
    const MARKS: [&str; 4] = [
        "*** Add File: ",
        "*** Update File: ",
        "*** Delete File: ",
        "*** Move to: ",
    ];
    patch
        .lines()
        .filter_map(|l| MARKS.iter().find_map(|m| l.strip_prefix(m)))
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .collect()
}

/// `a/b/../c` as `a/c`, without asking the file system.
fn normalized(p: PathBuf) -> PathBuf {
    let mut out = PathBuf::new();
    for c in p.components() {
        match c {
            Component::ParentDir => {
                out.pop();
            }
            Component::CurDir => {}
            c => out.push(c),
        }
    }
    out
}

/// The folders a patch writes in, each once, for a command run in `cwd`.
pub fn patch_dirs(patch: &str, cwd: Option<&str>) -> Vec<String> {
    file_dirs(&patch_files(patch), cwd)
}

/// The folders of `files` (relative ones are taken against `cwd`), each once.
pub(super) fn file_dirs(files: &[&str], cwd: Option<&str>) -> Vec<String> {
    let mut dirs: Vec<String> = vec![];
    for &f in files {
        let path = match (Path::new(f).is_absolute(), cwd) {
            (true, _) => PathBuf::from(f),
            (false, Some(c)) => Path::new(c).join(f),
            (false, None) => continue,
        };
        let Some(dir) = normalized(path)
            .parent()
            .map(|d| d.to_string_lossy().into_owned())
        else {
            continue;
        };
        if !dir.is_empty() && !dirs.contains(&dir) {
            dirs.push(dir);
        }
    }
    dirs
}
