//! Reading what an agent is set up to load, for `Agent::carried`, from the agent's own folders:
//! an instructions file and the files it imports, skill folders, and the names of MCP servers in a
//! settings file. Each is a name and a size, read when asked.
//!
//! Every file here is read as text and never run: an MCP config names a command, and its names are
//! all that is kept (never the command, its arguments, environment, headers or URL). A file that is
//! missing, unreadable, empty or not what it should be gives nothing: an agent that does not have
//! it carries nothing.

use super::{Carried, CarriedKind};
use std::collections::{BTreeMap, BTreeSet};
use std::io::Read;
use std::path::{Path, PathBuf};

/// The biggest file that is read: instruction files are small, and a bigger one is not text a
/// person wrote.
const MAX_FILE: u64 = 1 << 20;
/// The longest name kept.
const MAX_NAME: usize = 80;
/// How deep a file imports another (Claude Code stops at five).
const MAX_DEPTH: usize = 5;

/// The text of the file at `path`, or None when it cannot be read as text.
pub fn read_text(path: &Path) -> Option<String> {
    let file = std::fs::File::open(path).ok()?;
    if file.metadata().ok()?.len() > MAX_FILE {
        return None;
    }
    let mut buf = String::new();
    file.take(MAX_FILE).read_to_string(&mut buf).ok()?;
    Some(buf)
}

/// Is this a name worth keeping: short, and no path, no line break, no markup?
pub fn valid_name(name: &str) -> bool {
    !name.is_empty()
        && name.chars().count() <= MAX_NAME
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | ':' | '+' | '-' | ' '))
}

/// An instructions file as a row, by its file name. None when it is not there or has no text.
pub fn instructions(path: &Path, from: &str) -> Option<Carried> {
    let chars = read_text(path)?.chars().count() as i64;
    let name = path.file_name()?.to_str()?;
    (chars > 0 && valid_name(name)).then(|| Carried {
        kind: CarriedKind::Instructions,
        name: name.to_string(),
        from: from.to_string(),
        chars: Some(chars),
    })
}

/// An instructions file and the files it imports with `@path` (relative to the file, or
/// `~/…`), each one a row. A file imported twice is one row.
pub fn instructions_with_imports(path: &Path, from: &str) -> Vec<Carried> {
    let mut seen: BTreeSet<PathBuf> = BTreeSet::new();
    let mut out = vec![];
    let mut todo = vec![(path.to_path_buf(), 0)];
    while let Some((file, depth)) = todo.pop() {
        if !seen.insert(file.clone()) {
            continue;
        }
        let Some(text) = read_text(&file) else {
            continue;
        };
        out.extend(instructions(&file, from));
        if depth < MAX_DEPTH {
            let base = file.parent().unwrap_or(Path::new("."));
            for import in import_paths(&text, base) {
                todo.push((import, depth + 1));
            }
        }
    }
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}

/// The files `text` imports with `@path` that are there. Code fences and the middle of a word
/// (an address) are left alone.
fn import_paths(text: &str, base: &Path) -> Vec<PathBuf> {
    let mut out = vec![];
    let mut fenced = false;
    for line in text.lines() {
        if line.trim_start().starts_with("```") {
            fenced = !fenced;
        }
        if fenced {
            continue;
        }
        for word in line.split_whitespace() {
            let Some(raw) = word.strip_prefix('@') else {
                continue;
            };
            let raw = raw.trim_end_matches(['.', ',', ';', ':', ')']);
            if raw.is_empty() {
                continue;
            }
            let path = if raw.starts_with('~') {
                crate::config::expand_tilde(raw)
            } else {
                base.join(raw)
            };
            if path.is_file() {
                out.push(path);
            }
        }
    }
    out
}

/// The `name` and `description` of a skill's front matter (the lines between the first two `---`).
/// A value goes on in the indented lines under it, as YAML's folded style does.
fn front_matter(text: &str) -> (Option<String>, Option<String>) {
    let mut lines = text.lines();
    if lines.next().map(str::trim_end) != Some("---") {
        return (None, None);
    }
    let mut values: BTreeMap<&str, String> = BTreeMap::new();
    let mut key: Option<&str> = None;
    for line in lines {
        if line.trim_end() == "---" {
            break;
        }
        if line.starts_with(char::is_whitespace) {
            let more = line.trim();
            if let (Some(k), false) = (key, more.is_empty()) {
                let v = values.entry(k).or_default();
                if !v.is_empty() {
                    v.push(' ');
                }
                v.push_str(more);
            }
        } else if let Some((k, v)) = line.split_once(':') {
            key = match k.trim() {
                "name" => Some("name"),
                "description" => Some("description"),
                _ => None,
            };
            if let Some(k) = key {
                let v = v.trim().trim_matches(['"', '\'']);
                // `>` and `|` only start a block, whose lines come next
                let v = if matches!(v, ">" | "|" | ">-" | "|-") {
                    ""
                } else {
                    v
                };
                values.insert(k, v.to_string());
            }
        }
    }
    (values.remove("name"), values.remove("description"))
}

/// The skills in the folders `dir/<skill>/SKILL.md`. A skill is its name and the line the agent
/// lists in every session (`- name: description`), not the whole file: the rest is read only when
/// the skill runs. A folder with no `SKILL.md` is no skill, and a name that is not a plain name is
/// left out.
pub fn skills(dir: &Path, from: &str) -> Vec<Carried> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return vec![];
    };
    let mut out: Vec<Carried> = entries
        .filter_map(Result::ok)
        .filter_map(|e| {
            let folder = e.file_name().to_str()?.to_string();
            if folder.starts_with('.') {
                return None;
            }
            let text = read_text(&e.path().join("SKILL.md"))?;
            let (name, description) = front_matter(&text);
            let name = name.filter(|n| !n.is_empty()).unwrap_or(folder);
            let line = format!("- {name}: {}\n", description.unwrap_or_default());
            valid_name(&name).then(|| Carried {
                kind: CarriedKind::Skill,
                name,
                from: from.to_string(),
                chars: Some(line.chars().count() as i64),
            })
        })
        .collect();
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}

/// MCP servers by name, for rows: `from` says where they are set.
pub fn servers(names: impl IntoIterator<Item = String>, from: &str) -> Vec<Carried> {
    let unique: BTreeSet<String> = names.into_iter().filter(|n| valid_name(n)).collect();
    unique
        .into_iter()
        .map(|name| Carried {
            kind: CarriedKind::Mcp,
            name,
            from: from.to_string(),
            chars: None,
        })
        .collect()
}

/// The names of the servers in the JSON object `key` of the file at `path`
/// (`{"mcpServers": {"docs": {...}}}`), those that are not switched off. A file that is empty or
/// not JSON gives none.
pub fn json_servers(path: &Path, key: &str) -> Vec<String> {
    read_text(path)
        .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
        .and_then(|v| v.get(key).cloned())
        .map(|o| json_server_names(&o))
        .unwrap_or_default()
}

/// The names of the entries of a JSON object of servers that are not switched off
/// (`"enabled": false` or `"disabled": true`). Anything that is not an object of objects gives none.
pub fn json_server_names(servers: &serde_json::Value) -> Vec<String> {
    servers
        .as_object()
        .into_iter()
        .flatten()
        .filter(|(_, s)| {
            s.is_object()
                && s.get("enabled").and_then(|e| e.as_bool()) != Some(false)
                && s.get("disabled").and_then(|d| d.as_bool()) != Some(true)
        })
        .map(|(name, _)| name.clone())
        .collect()
}

/// The names of the tables under `[<table>]` in the TOML file at `path` (`[mcp_servers.docs]`),
/// those that are not switched off (`enabled = false`).
pub fn toml_servers(path: &Path, table: &str) -> Vec<String> {
    read_text(path)
        .and_then(|t| t.parse::<toml::Table>().ok())
        .and_then(|t| t.get(table)?.as_table().cloned())
        .into_iter()
        .flatten()
        .filter(|(_, s)| {
            s.as_table()
                .is_some_and(|t| t.get("enabled").and_then(|e| e.as_bool()) != Some(false))
        })
        .map(|(name, _)| name)
        .collect()
}

#[cfg(test)]
mod tests;
