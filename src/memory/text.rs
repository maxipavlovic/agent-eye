//! What a store's health says, in words and in JSON. The server writes every sentence once here:
//! `eye memory`, the board and the CARRIED table print them as they are and never rebuild one from
//! the numbers. Only names and numbers are in them, never a memory's text.

use super::health::{Health, Use};
use super::trend::Trend;
use crate::tools::report::{bytes_text, commas};
use crate::usage::day_of;
use serde_json::{json, Value};

/// The names a sentence lists before it says how many more there are.
const NAMES_SHOWN: usize = 40;
/// The names a JSON list holds.
const NAMES_SENT: usize = 500;

/// What the sentences need besides the health: the time, and the time zone for day names.
pub struct Say<'a> {
    pub now: i64,
    pub offset: &'a dyn Fn(i64) -> i64,
}

fn plural(n: usize, one: &str, many: &str) -> String {
    format!("{} {}", commas(n as i64), if n == 1 { one } else { many })
}

/// `18.7 KB` as the agent's own messages write sizes (1 KB is 1,024 bytes).
fn kb(n: i64) -> String {
    format!("{:.1} KB", n as f64 / 1024.0)
}

/// `a.md, b.md and 3 more`.
fn names(list: &[String]) -> String {
    let shown = list.iter().take(NAMES_SHOWN).cloned().collect::<Vec<_>>();
    let mut out = shown.join(", ");
    if list.len() > NAMES_SHOWN {
        out += &format!(" and {} more", list.len() - NAMES_SHOWN);
    }
    out
}

fn weeks(w: f64) -> String {
    if w < 1.0 {
        "less than a week".into()
    } else if w >= 52.0 {
        "more than a year".into()
    } else {
        let n = w.round() as i64;
        format!("about {n} week{}", if n == 1 { "" } else { "s" })
    }
}

impl Health {
    /// `Claude · memory index (global)`.
    pub fn title(&self) -> String {
        format!("{} · {} ({})", self.agent_name, self.store, self.from)
    }

    /// The short line for the CARRIED table: how full, how long it lasts, how much is unused.
    pub fn note(&self) -> String {
        let mut parts = vec![];
        if let Some(l) = &self.loaded {
            if !l.cut.is_empty() {
                parts.push(format!(
                    "{} past the cut",
                    plural(l.cut.len(), "entry", "entries")
                ));
            }
            match l.percent() {
                Some(p) => parts.push(format!("{p}% of its limit")),
                None => parts.push("no limit documented".into()),
            }
        }
        if let Trend::Growing {
            weeks_left: Some(w),
            ..
        } = &self.trend
        {
            parts.push(format!("{} left", weeks(*w)));
        }
        match &self.uses {
            Use::Opens(u) if !u.never.is_empty() => {
                parts.push(format!("{} never opened", commas(u.never.len() as i64)))
            }
            _ => {}
        }
        if let Some(r) = &self.recorded {
            if r.never_used > 0 {
                parts.push(format!("{} never used", commas(r.never_used)));
            }
        }
        if parts.is_empty() {
            format!("{} files.", commas(self.files))
        } else {
            parts.join(" · ")
        }
    }

    /// The health, one finding to a sentence.
    pub fn lines(&self, say: &Say) -> Vec<String> {
        let mut out = vec![];
        if let Some(l) = &self.loaded {
            out.push(self.index_line(l));
            if l.limit.is_some() {
                out.push(if l.cut.is_empty() && l.read_lines == l.lines {
                    if l.percent().is_some_and(|p| p >= super::NEAR_PERCENT) {
                        "Nothing is past the cut yet, but it is close to its limit.".to_string()
                    } else {
                        "Nothing is past the cut.".to_string()
                    }
                } else {
                    let files: Vec<String> = l.cut.iter().map(|c| c.file.clone()).collect();
                    let kinds = kinds_of(l.cut.iter().map(|c| c.kind.as_deref()));
                    format!(
                        "{} past the cut and not loaded{}: {}.",
                        plural(l.cut.len(), "entry is", "entries are"),
                        kinds,
                        names(&files)
                    )
                });
            }
            if !l.tail.is_empty() {
                let kinds: Vec<String> = l.tail.iter().map(|(k, n)| format!("{n} {k}")).collect();
                out.push(format!(
                    "The last {} entries, the first a cut would drop, are {}.",
                    l.tail_entries,
                    kinds.join(", ")
                ));
            }
        }
        out.push(self.growth_line());
        out.push(format!(
            "{}, {}.",
            plural(self.files as usize, "file", "files"),
            bytes_text(self.bytes)
        ));
        out.extend(self.use_lines(say));
        if let Some(stale) = &self.stale {
            out.push(if stale.is_empty() {
                "No file is stale.".to_string()
            } else {
                format!(
                    "{} stale (not changed and not opened for 30 days): {}.",
                    plural(stale.len(), "file is", "files are"),
                    names(stale)
                )
            });
        }
        if !self.oversized.is_empty() {
            let list: Vec<String> = self
                .oversized
                .iter()
                .map(|(f, b)| format!("{f} ({})", bytes_text(*b)))
                .collect();
            out.push(format!(
                "{} over 10 KB (about 2,500 tokens each time one is opened): {}.",
                plural(list.len(), "file is", "files are"),
                names(&list)
            ));
        }
        match &self.similar {
            Some(p) if !p.is_empty() => {
                let list: Vec<String> = p.iter().map(|(a, b)| format!("{a} and {b}")).collect();
                out.push(format!(
                    "{} say nearly the same (at least 80% of their words): {}.",
                    plural(p.len(), "pair", "pairs"),
                    names(&list)
                ));
            }
            Some(_) => {}
            None => out.push("There are too many files to look for ones that say the same.".into()),
        }
        if self.links_checked {
            if !self.missing.is_empty() {
                out.push(format!(
                    "{} to a file that is not there: {}.",
                    plural(self.missing.len(), "entry points", "entries point"),
                    names(&self.missing)
                ));
            }
            if !self.unlisted.is_empty() {
                out.push(format!(
                    "{} the index does not list: {}.",
                    plural(self.unlisted.len(), "file is one", "files are ones"),
                    names(&self.unlisted)
                ));
            }
            if self.missing.is_empty() && self.unlisted.is_empty() {
                out.push("Every entry has its file and every file is listed.".into());
            }
        }
        if !self.complete {
            out.push("The folder has more files than eye reads; the rest are not counted.".into());
        }
        out
    }

    fn index_line(&self, l: &super::health::Loaded) -> String {
        match l.limit {
            Some(lim) => format!(
                "{} loads {} of {} lines and {} of {} ({}%), about {} tokens in every session.",
                l.file,
                commas(l.lines),
                commas(lim.lines),
                kb(l.bytes),
                kb(lim.bytes),
                l.percent().unwrap_or(0),
                tokens_text(l.tokens())
            ),
            None => format!(
                "{} loads {} lines and {}, about {} tokens in every session. No limit is documented.",
                l.file,
                commas(l.lines),
                kb(l.bytes),
                tokens_text(l.tokens())
            ),
        }
    }

    fn growth_line(&self) -> String {
        match &self.trend {
            Trend::TooShort { days } => format!(
                "Growth shows after {} days of readings; there {} {days} so far.",
                super::TREND_MIN_DAYS,
                if *days == 1 { "is" } else { "are" }
            ),
            Trend::Flat { days } => format!("It did not grow over the last {days} days."),
            Trend::Growing {
                days,
                bytes_per_day,
                weeks_left,
            } => {
                let pace = format!(
                    "It grows by about {} a day ({days} days of readings)",
                    bytes_text(bytes_per_day.round() as i64)
                );
                match weeks_left {
                    Some(w) => format!(
                        "{pace}; at that pace it reaches its limit in {}.",
                        weeks(*w)
                    ),
                    None => format!("{pace}."),
                }
            }
        }
    }

    fn use_lines(&self, say: &Say) -> Vec<String> {
        let mut out = vec![];
        match &self.uses {
            Use::NotReported if self.recorded.is_none() => out.push(format!(
                "eye cannot see which of its files {} opens.",
                self.agent_name
            )),
            Use::NotReported => {}
            Use::NotRead => out.push(
                "Which files get opened is not read yet: the daemon reads the transcripts in the background."
                    .into(),
            ),
            Use::Opens(u) => {
                let window = if u.covered_days >= super::WINDOW_DAYS {
                    format!("the last {} days", super::WINDOW_DAYS)
                } else {
                    format!("the {} days of transcripts there are", u.covered_days)
                };
                let last = u
                    .last
                    .map(|t| format!(", last on {}", day_of(t, say.offset)))
                    .unwrap_or_default();
                out.push(format!(
                    "{} of {} were opened in {window}{last}.",
                    commas(u.opened),
                    plural(self.files as usize, "file", "files")
                ));
                if !u.never.is_empty() {
                    out.push(format!(
                        "{} never opened: {}.",
                        plural(u.never.len(), "file was", "files were"),
                        names(&u.never)
                    ));
                }
                if u.covered_days < super::WINDOW_DAYS {
                    out.push(format!(
                        "Stale files need {} days of transcripts; there are {}.",
                        super::WINDOW_DAYS,
                        u.covered_days
                    ));
                }
            }
        }
        if let Some(r) = &self.recorded {
            let last = r
                .last_used
                .map(|t| format!(", the last on {}", day_of(t, say.offset)))
                .unwrap_or_default();
            out.push(format!(
                "{} counts use itself: {} kept, {} never used{last}.",
                self.agent_name,
                commas(r.memories),
                commas(r.never_used)
            ));
        }
        out
    }

    /// The JSON of one store (`GET /api/memory`, `eye memory --json`).
    pub fn json(&self, say: &Say) -> Value {
        let cap = |v: &[String]| v.iter().take(NAMES_SENT).cloned().collect::<Vec<_>>();
        let index = self.loaded.as_ref().map(|l| {
            json!({
                "file": l.file, "lines": l.lines, "bytes": l.bytes,
                "line_limit": l.limit.map(|x| x.lines), "byte_limit": l.limit.map(|x| x.bytes),
                "percent": l.percent(), "tokens": l.tokens(), "tokens_known": true,
                "entries": l.entries, "read_lines": l.read_lines, "read_bytes": l.read_bytes,
                "cut": {
                    "count": l.cut.len(),
                    "entries": l.cut.iter().take(NAMES_SENT)
                        .map(|c| json!({"file": c.file, "kind": c.kind})).collect::<Vec<_>>(),
                },
                "tail": {"entries": l.tail_entries,
                    "kinds": l.tail.iter().map(|(k, n)| json!({"kind": k, "entries": n})).collect::<Vec<_>>()},
            })
        });
        let uses = match &self.uses {
            Use::NotReported => json!({"reported": false, "state": "not_reported"}),
            Use::NotRead => json!({"reported": false, "state": "not_read"}),
            Use::Opens(u) => json!({
                "reported": true, "state": "read", "days": u.covered_days, "opened": u.opened,
                "never_opened": cap(&u.never), "never_count": u.never.len(), "last_opened": u.last,
                "files": u.used.iter().take(NAMES_SENT)
                    .map(|(f, s, t)| json!({"file": f, "sessions": s, "last": t})).collect::<Vec<_>>(),
            }),
        };
        let trend = match &self.trend {
            Trend::TooShort { days } => json!({"state": "short", "days": days}),
            Trend::Flat { days } => json!({"state": "flat", "days": days}),
            Trend::Growing {
                days,
                bytes_per_day,
                weeks_left,
            } => json!({"state": "growing", "days": days,
                "bytes_per_day": bytes_per_day.round(), "weeks_left": weeks_left.map(|w| (w * 10.0).round() / 10.0)}),
        };
        json!({
            "agent": self.agent, "store": self.store, "from": self.from,
            "title": self.title(), "note": self.note(),
            "index": index, "files": self.files, "bytes": self.bytes,
            "use": uses,
            "recorded": self.recorded.map(|r| json!({"memories": r.memories,
                "never_used": r.never_used, "last_used": r.last_used})),
            "stale": self.stale.as_ref().map(|s| cap(s)),
            "oversized": self.oversized.iter().take(NAMES_SENT)
                .map(|(f, b)| json!({"file": f, "bytes": b})).collect::<Vec<_>>(),
            "similar": self.similar.as_ref().map(|p| p.iter().take(NAMES_SENT)
                .map(|(a, b)| json!([a, b])).collect::<Vec<_>>()),
            "links": {"missing": cap(&self.missing), "unlisted": cap(&self.unlisted)},
            "trend": trend,
            "text": self.lines(say),
        })
    }
}

/// ` (2 reference, 1 project)` for the kinds of the entries; empty when no kind is known.
fn kinds_of<'a>(kinds: impl Iterator<Item = Option<&'a str>>) -> String {
    let mut count: std::collections::BTreeMap<&str, usize> = Default::default();
    for k in kinds.flatten() {
        *count.entry(k).or_default() += 1;
    }
    let mut v: Vec<(&str, usize)> = count.into_iter().collect();
    v.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(b.0)));
    if v.is_empty() {
        return String::new();
    }
    format!(
        " ({})",
        v.iter()
            .map(|(k, n)| format!("{n} {k}"))
            .collect::<Vec<_>>()
            .join(", ")
    )
}

/// `4.6k` for 4,600; whole numbers under a thousand.
fn tokens_text(n: i64) -> String {
    if n < 1000 {
        commas(n)
    } else {
        format!("{:.1}k", n as f64 / 1000.0)
    }
}

#[cfg(test)]
mod tests;
