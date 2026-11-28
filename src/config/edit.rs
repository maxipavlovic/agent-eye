//! Rewriting `config.toml` in place: one lock for every writer, `toml_edit` to change a key
//! without touching the rest of the file, and no write of a file that would not parse.

use super::{default_toml, Config};
use anyhow::{bail, Context, Result};
use std::fs::OpenOptions;
use std::os::unix::fs::OpenOptionsExt;
use std::os::unix::io::AsRawFd;
use std::path::Path;
use std::time::{Duration, Instant};
use toml_edit::{DocumentMut, Item, Value};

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

/// `text` with plain line breaks, and one at the end: how eye has always written the file.
fn plain(text: &str) -> String {
    let mut out = text.lines().collect::<Vec<_>>().join("\n");
    if !text.is_empty() {
        out.push('\n');
    }
    out
}

/// `text` with the table `header` and `key = value` at its end, after a blank line unless one is
/// already there.
fn appended(text: &str, header: &str, key: &str, value: &str) -> String {
    let mut out = text.to_string();
    if out.lines().last().is_some_and(|l| !l.trim().is_empty()) {
        out.push('\n');
    }
    out.push_str(&format!("{header}\n{key} = {value}\n"));
    out
}

/// Set `key = value` in the table with this header (`[board]`) of a config.toml text, keeping every
/// other line and comment: a key that is there is replaced (a comment after it stays, four spaces
/// from the value), one that is not is added right under the header, and a table that is not
/// written out in the text (not there, or only the parent of `[agents.claude]`) is added at the end.
/// Text that is not TOML comes back as it was, and a value that is not TOML is written as given,
/// so `rewrite` refuses the result.
fn set_key(text: &str, header: &str, key: &str, value: &str) -> String {
    let plain = plain(text);
    let Ok(mut doc) = plain.parse::<DocumentMut>() else {
        return text.to_string();
    };
    let Ok(mut new) = value.parse::<Value>() else {
        return appended(&plain, header, key, value);
    };
    let name = header.trim_start_matches('[').trim_end_matches(']');
    let written = doc
        .get_mut(name)
        .and_then(Item::as_table_mut)
        .filter(|t| !t.is_implicit() && !t.is_dotted());
    let Some(table) = written else {
        return appended(&plain, header, key, value);
    };
    new.decor_mut().set_prefix(" ");
    match table.get_key_value_mut(key) {
        Some((mut k, old)) => {
            let comment = old
                .as_value()
                .and_then(|v| v.decor().suffix())
                .and_then(|s| s.as_str())
                .map(str::trim_start)
                .filter(|s| s.starts_with('#'));
            new.decor_mut()
                .set_suffix(comment.map_or(String::new(), |c| format!("    {c}")));
            k.leaf_decor_mut().set_suffix(" ");
            *old = Item::Value(new);
        }
        None => {
            new.decor_mut().set_suffix("");
            table.insert(key, Item::Value(new));
            table.sort_values_by(|a, _, b, _| (b.get() == key).cmp(&(a.get() == key)));
        }
    }
    doc.to_string()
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
