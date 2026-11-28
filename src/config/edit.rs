//! Rewriting `config.toml` in place: one lock for every writer, and no write of a file that would
//! not parse.

use super::{default_toml, Config};
use anyhow::{bail, Context, Result};
use std::fs::OpenOptions;
use std::os::unix::fs::OpenOptionsExt;
use std::os::unix::io::AsRawFd;
use std::path::Path;
use std::time::{Duration, Instant};

/// How long a writer waits for another one that is rewriting the file.
const WAIT: Duration = Duration::from_secs(5);

/// The text of the config file, or the defaults when it is not there.
fn text_or_default(path: &Path) -> Result<String> {
    if path.exists() {
        std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))
    } else {
        Ok(default_toml())
    }
}

/// Read the file (the defaults when it is missing), let `edit` change the text and write it back,
/// all while holding `config.lock` (flock) next to it, so two writers never lose each other's
/// change. A result that does not parse is refused and the file stays as it was.
pub fn rewrite(path: &Path, edit: impl FnOnce(&str) -> String) -> Result<()> {
    rewrite_within(path, WAIT, edit)
}

/// `rewrite`, waiting at most `wait` for another writer to let go of the lock.
fn rewrite_within(path: &Path, wait: Duration, edit: impl FnOnce(&str) -> String) -> Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let lock = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .open(path.with_file_name("config.lock"))
        .context("opening config.lock")?;
    let until = Instant::now() + wait;
    // SAFETY: flock on a file descriptor we own; it is released when `lock` is dropped.
    while unsafe { libc::flock(lock.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } != 0 {
        if Instant::now() >= until {
            bail!("config.toml is being changed by another eye; try again");
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    let text = edit(&text_or_default(path)?);
    if Config::parse(&text).is_err() {
        bail!("config.toml does not parse, so it was not changed; fix it or move it away");
    }
    crate::files::write_private(path, &text).with_context(|| format!("writing {}", path.display()))
}

/// Where the value that starts at byte `from` of `lines[first]` ends: the last line it occupies,
/// and the comment after it on that line. A list or table that is not closed on its first line
/// runs through the line that closes it. Strings are skipped, so a bracket or a `#` inside one
/// counts for nothing, and so do the comments between the elements of a list. A value that never
/// closes runs to the last line.
pub(crate) fn value_end<'a>(
    lines: &[&'a str],
    first: usize,
    from: usize,
) -> (usize, Option<&'a str>) {
    let (mut depth, mut multi, mut at, mut start) = (0i32, None::<&[u8]>, first, from);
    loop {
        let line = lines[at];
        let b = line.as_bytes();
        let mut comment = None;
        let mut p = start;
        while p < b.len() {
            if let Some(close) = multi {
                if b[p..].starts_with(close) {
                    multi = None;
                    p += 3;
                } else {
                    p += if close[0] == b'"' && b[p] == b'\\' {
                        2
                    } else {
                        1
                    };
                }
                continue;
            }
            match b[p] {
                q @ (b'"' | b'\'') => {
                    if b[p..].starts_with(&[q, q, q]) {
                        multi = Some(if q == b'"' { b"\"\"\"" } else { b"\'\'\'" });
                        p += 3;
                        continue;
                    }
                    p += 1;
                    while p < b.len() && b[p] != q {
                        p += if q == b'"' && b[p] == b'\\' { 2 } else { 1 };
                    }
                    p += 1;
                }
                b'[' | b'{' => {
                    depth += 1;
                    p += 1;
                }
                b']' | b'}' => {
                    depth -= 1;
                    p += 1;
                }
                b'#' => {
                    comment = Some(&line[p..]);
                    break;
                }
                _ => p += 1,
            }
        }
        if (multi.is_none() && depth <= 0) || at + 1 == lines.len() {
            return (at, comment);
        }
        at += 1;
        start = 0;
    }
}

/// Is this line the table header `header` (`[remind]`)? Spaces around and inside the brackets and a
/// trailing `# comment` do not matter, as in TOML.
fn is_header(line: &str, header: &str) -> bool {
    let code = line.split('#').next().unwrap_or_default();
    code.split_whitespace().collect::<String>() == header
}

/// Set `key = value` in the section with this header (`[board]`) of a config.toml text, keeping every
/// other line and comment: a key that is there is replaced (its comment stays), one that is not is
/// added under the header, and a section that is not there is added at the end.
fn set_key(text: &str, header: &str, key: &str, value: &str) -> String {
    let lines: Vec<&str> = text.lines().collect();
    let line = format!("{key} = {value}");
    let at = lines.iter().position(|l| is_header(l, header));
    let mut out: Vec<String> = lines.iter().map(|l| l.to_string()).collect();
    match at {
        Some(h) => {
            let end = lines[h + 1..]
                .iter()
                .position(|l| l.trim_start().starts_with('['))
                .map_or(lines.len(), |i| h + 1 + i);
            let found = (h + 1..end).find(|&i| {
                let t = lines[i].trim_start();
                t.strip_prefix(key)
                    .is_some_and(|r| r.trim_start().starts_with('='))
            });
            match found {
                Some(i) => {
                    let indent = &lines[i][..lines[i].len() - lines[i].trim_start().len()];
                    // the old value may run over several lines (a list written one name per line)
                    let from = lines[i].find('=').map_or(0, |e| e + 1);
                    let (last, comment) = value_end(&lines, i, from);
                    let new = match comment {
                        Some(c) => format!("{indent}{line}    {c}"),
                        None => format!("{indent}{line}"),
                    };
                    out.splice(i..=last, [new]);
                }
                None => out.insert(h + 1, line),
            }
        }
        None => {
            if out.last().is_some_and(|l| !l.trim().is_empty()) {
                out.push(String::new());
            }
            out.push(header.into());
            out.push(line);
        }
    }
    out.join("\n") + "\n"
}

/// Set `enabled` in the `[board]` section of a config.toml text, keeping every other line and comment.
pub fn set_board_enabled(text: &str, on: bool) -> String {
    set_key(text, "[board]", "enabled", &on.to_string())
}

/// Set `notify` in the `[remind]` section of a config.toml text, keeping every other line and comment.
pub fn set_remind_notify(text: &str, on: bool) -> String {
    set_key(text, "[remind]", "notify", &on.to_string())
}

/// A list of words as TOML: `["claude", "codex"]`.
pub fn toml_list(ids: &[String]) -> String {
    let list: Vec<String> = ids.iter().map(|i| format!("{i:?}")).collect();
    format!("[{}]", list.join(", "))
}

/// Set `enabled` in the `[agents]` section of a config.toml text to these agent ids.
pub fn set_agents_enabled(text: &str, ids: &[String]) -> String {
    set_key(text, "[agents]", "enabled", &toml_list(ids))
}

/// Write one `[night]` key into the config file (created from the defaults when missing).
pub fn write_night(path: &Path, key: &str, value: &str) -> Result<()> {
    rewrite(path, |t| set_key(t, "[night]", key, value))
}

/// Write `[board] enabled` into the config file (created from the defaults when missing).
pub fn write_board_enabled(path: &Path, on: bool) -> Result<()> {
    write_board(path, on, None)
}

/// Write `[board] enabled`, and `[board] port` when one is given, in one go: the daemon serves the
/// port the file names, so `eye board on --port N` has to put it there.
pub fn write_board(path: &Path, on: bool, port: Option<u16>) -> Result<()> {
    rewrite(path, |t| {
        let t = set_board_enabled(t, on);
        match port {
            Some(p) => set_key(&t, "[board]", "port", &p.to_string()),
            None => t,
        }
    })
}

/// Write `[remind] notify` into the config file (created from the defaults when missing).
pub fn write_remind_notify(path: &Path, on: bool) -> Result<()> {
    rewrite(path, |t| set_remind_notify(t, on))
}

/// Write several keys (`(header, key, value)`, a value already in TOML form) in one go, under one
/// lock, so the board's settings panel never leaves a half-saved file.
pub fn write_keys(path: &Path, keys: &[(&str, &str, String)]) -> Result<()> {
    rewrite(path, |t| {
        keys.iter()
            .fold(t.to_string(), |t, (h, k, v)| set_key(&t, h, k, v))
    })
}

/// Write `[agents] enabled` into the config file (created from the defaults when missing).
pub fn write_agents_enabled(path: &Path, ids: &[String]) -> Result<()> {
    rewrite(path, |t| set_agents_enabled(t, ids))
}

#[cfg(test)]
mod tests;
