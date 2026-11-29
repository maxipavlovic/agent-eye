//! Storing what a transcript parse found: the session row, tokens, outputs and search text.

use crate::activity::to_column;
use crate::agents::{Agent, Delta, Transcript, PROMPTS_CAP, REPLIES_CAP};
use crate::config::Config;
use crate::db::{fts_write, meta_set};
use crate::util::{head_chars, now_ms};
use anyhow::Result;
use rusqlite::{params, Connection, OptionalExtension};
use std::collections::{BTreeMap, HashMap};

#[derive(Default)]
struct Ex {
    title: Option<String>,
    title_source: Option<String>,
    recap_at: Option<i64>,
    prompt_count: i64,
    reply_count: i64,
    first_prompt: Option<String>,
    started_at: Option<i64>,
    last_activity_at: Option<i64>,
    kind: Option<String>,
    cwd: Option<String>,
    transcript_state: Option<String>,
}

fn title_rank(s: &str) -> u8 {
    match s {
        "custom" => 4,
        "ai" => 3,
        "agent" => 2,
        "prompt" => 1,
        _ => 0,
    }
}

pub(super) fn prompt_title(p: &str) -> String {
    head_chars(&p.split_whitespace().collect::<Vec<_>>().join(" "), 80)
}

/// The night run that made `sid`: its worktree or copy (gone after DISCARD) and the folder it was
/// planned for.
fn night_run_of(tx: &Connection, sid: &str) -> Option<(Option<String>, String)> {
    tx.query_row(
        "SELECT worktree, folder FROM night_run WHERE run_session_id=?1 ORDER BY id DESC LIMIT 1",
        [sid],
        |r| Ok((r.get(0)?, r.get(1)?)),
    )
    .optional()
    .ok()?
}

/// A night run's session lives (and resumes) where the run worked. A continued session's fork starts
/// with the copied conversation of the original folder, so its transcript names that folder first.
fn night_cwd(wt: &str, cwd: Option<String>) -> Option<String> {
    let w = wt.trim_end_matches('/');
    let inside = cwd
        .as_deref()
        .is_some_and(|c| c == w || c.starts_with(&format!("{w}/")));
    if inside {
        cwd
    } else {
        Some(wt.to_string())
    }
}

/// Store what one parse of a transcript found: the session row, its tokens, outputs and search text.
/// False when the session is not indexed (it is in an excluded or temp folder), so nothing else
/// about it is stored either. The steps run in this order: later ones read what earlier ones wrote.
pub(super) fn apply(
    tx: &Connection,
    agent: &dyn Agent,
    f: &Transcript,
    d: &Delta,
    reset_in: bool,
    cfg: &Config,
    repo_cache: &mut HashMap<String, Option<String>>,
) -> Result<bool> {
    let p = Parse::load(tx, agent, f, d, cfg, reset_in)?;
    let Some(place) = p.place(repo_cache) else {
        return Ok(false);
    };
    p.store_session(&place)?;
    p.store_origin()?;
    p.store_signals()?;
    p.store_tokens()?;
    p.clear_stored()?;
    p.store_jira()?;
    p.store_outputs()?;
    p.store_asked()?;
    p.store_search()?;
    Ok(true)
}

/// One parse of a transcript, stored against what the session row held before it.
struct Parse<'a> {
    tx: &'a Connection,
    agent: &'a dyn Agent,
    f: &'a Transcript,
    d: &'a Delta,
    cfg: &'a Config,
    ex: Ex,
    /// The read starts the session over: the file was rewound, or the session came back.
    reset: bool,
}

/// Where the session lives: its folder, and the root of the repo it belongs to.
struct Place {
    cwd: Option<String>,
    root: Option<String>,
}

impl<'a> Parse<'a> {
    fn load(
        tx: &'a Connection,
        agent: &'a dyn Agent,
        f: &'a Transcript,
        d: &'a Delta,
        cfg: &'a Config,
        reset_in: bool,
    ) -> Result<Self> {
        let found: Option<Ex> = tx
            .query_row(
                "SELECT title, title_source, recap_at, prompt_count, reply_count, first_prompt, started_at,
                        last_activity_at, kind, cwd, transcript_state FROM session WHERE id=?1",
                [f.session_id.as_str()],
                |r| {
                    Ok(Ex {
                        title: r.get(0)?,
                        title_source: r.get(1)?,
                        recap_at: r.get(2)?,
                        prompt_count: r.get::<_, Option<i64>>(3)?.unwrap_or(0),
                        reply_count: r.get::<_, Option<i64>>(4)?.unwrap_or(0),
                        first_prompt: r.get(5)?,
                        started_at: r.get(6)?,
                        last_activity_at: r.get(7)?,
                        kind: r.get(8)?,
                        cwd: r.get(9)?,
                        transcript_state: r.get(10)?,
                    })
                },
            )
            .optional()?;
        let ex = found.unwrap_or_default();
        let revived = ex.kind.as_deref() == Some("history_only")
            || ex.transcript_state.as_deref() == Some("deleted");
        Ok(Parse {
            tx,
            agent,
            f,
            d,
            cfg,
            ex,
            reset: reset_in || revived,
        })
    }

    fn sid(&self) -> &str {
        self.f.session_id.as_str()
    }

    /// The folder and repo root of the session; None when it is in an excluded folder.
    fn place(&self, repo_cache: &mut HashMap<String, Option<String>>) -> Option<Place> {
        let (d, ex) = (self.d, &self.ex);
        let cwd = if self.reset {
            d.cwd.clone().or(ex.cwd.clone())
        } else {
            ex.cwd.clone().or(d.cwd.clone())
        };
        let night = night_run_of(self.tx, self.sid());
        let cwd = match night.as_ref().and_then(|n| n.0.as_deref()) {
            Some(wt) => night_cwd(wt, cwd),
            None => cwd,
        };
        if cwd.as_deref().is_some_and(|c| self.cfg.is_excluded(c)) {
            return None;
        }
        let root = match &night {
            // a night run's session belongs to the project it was planned for, not to its worktree or copy
            Some((_, folder)) => super::repo_root(folder, repo_cache).or(Some(folder.clone())),
            None => cwd.as_deref().and_then(|c| super::repo_root(c, repo_cache)),
        };
        Some(Place { cwd, root })
    }

    /// The session row: title, first prompt, counts, times and kind, on top of what was there
    /// (or from nothing after a reset).
    fn store_session(&self, place: &Place) -> Result<()> {
        let (tx, d, ex, f, sid) = (self.tx, self.d, &self.ex, self.f, self.sid());
        let reset = self.reset;
        let (mut title, mut tsrc) = if reset {
            (None, None)
        } else {
            (ex.title.clone(), ex.title_source.clone())
        };
        let cand = d
            .custom_title
            .as_ref()
            .map(|t| (4, "custom", t))
            .or(d.ai_title.as_ref().map(|t| (3, "ai", t)))
            .or(d.agent_title.as_ref().map(|t| (2, "agent", t)));
        if let Some((r, src, t)) = cand {
            if r >= tsrc.as_deref().map_or(0, title_rank) {
                title = Some(t.clone());
                tsrc = Some(src.to_string());
            }
        }
        let first_prompt = if reset {
            d.first_prompt.clone()
        } else {
            ex.first_prompt.clone().or(d.first_prompt.clone())
        };
        if title.is_none() {
            if let Some(p) = &first_prompt {
                title = Some(prompt_title(p));
                tsrc = Some("prompt".into());
            }
        }
        let (p_started, p_last, p_prompts, p_replies, p_recap_at) = if reset {
            (None, None, 0, 0, 0)
        } else {
            (
                ex.started_at,
                ex.last_activity_at,
                ex.prompt_count,
                ex.reply_count,
                ex.recap_at.unwrap_or(0),
            )
        };
        let last = [p_last, d.last_ts]
            .into_iter()
            .flatten()
            .max()
            .or(Some(f.stamp.mtime));
        let started = [p_started, d.first_ts].into_iter().flatten().min().or(last);
        let kind = if d.bg || ex.kind.as_deref() == Some("bg") {
            "bg"
        } else {
            "interactive"
        };
        let recap = d.recap.as_ref().filter(|(t, _)| *t >= p_recap_at);

        tx.execute(
            "INSERT INTO session(id, agent) VALUES(?1, ?2) ON CONFLICT(id) DO NOTHING",
            params![sid, self.agent.id()],
        )?;
        tx.execute(
            "UPDATE session SET project_dir=?2, cwd=?3, repo_root=?4, title=?5, title_source=?6, first_prompt=?7,
                started_at=?8, last_activity_at=?9, kind=?10, transcript_path=?11, transcript_state='present',
                git_branch=COALESCE(?12,git_branch), prompt_count=?13, reply_count=?14,
                last_user_text=COALESCE(?15,last_user_text), last_assistant_text=COALESCE(?16,last_assistant_text),
                recap=COALESCE(?17,recap), recap_at=COALESCE(?18,recap_at)
             WHERE id=?1",
            params![
                sid,
                f.project_dir,
                place.cwd,
                place.root,
                title,
                tsrc,
                first_prompt,
                started,
                last,
                kind,
                f.path.to_string_lossy(),
                d.branch,
                p_prompts + d.prompt_count as i64,
                p_replies + d.reply_count as i64,
                d.last_user_text,
                d.last_assistant_text,
                recap.map(|r| self.agent.clean_recap(&r.1)),
                recap.map(|r| r.0),
            ],
        )?;
        Ok(())
    }

    /// Where the session was started: set by the first read that finds it, kept after that. A night
    /// run is told by its folder, which a read without the entrypoint line can still see.
    fn store_origin(&self) -> Result<()> {
        let (tx, sid) = (self.tx, self.sid());
        let (raw, cwd) = tx.query_row(
            "SELECT origin_raw, cwd FROM session WHERE id=?1",
            [sid],
            |r| {
                Ok((
                    r.get::<_, Option<String>>(0)?,
                    r.get::<_, Option<String>>(1)?,
                ))
            },
        )?;
        let raw = self.d.origin_raw.clone().or(raw.filter(|r| !r.is_empty()));
        let origin = crate::agents::origin::of_session(
            self.agent.id(),
            raw.as_deref(),
            cwd.as_deref(),
            self.cfg.night_dir.as_deref(),
        );
        tx.execute(
            "UPDATE session SET origin=?2, origin_raw=?3 WHERE id=?1",
            params![sid, origin, raw.unwrap_or_default()],
        )?;
        Ok(())
    }

    fn store_signals(&self) -> Result<()> {
        if let Some(signals) = &self.d.signals {
            self.tx.execute(
                "UPDATE session SET signals=?2 WHERE id=?1 AND signals IS NOT ?2",
                params![self.sid(), to_column(signals)],
            )?;
        }
        Ok(())
    }

    /// Token counts: the delta on top of what is stored, from zero after a reset.
    fn store_tokens(&self) -> Result<()> {
        let (tx, d, sid) = (self.tx, self.d, self.sid());
        let b: [i64; 4] = if self.reset {
            [0; 4]
        } else {
            tx.query_row(
                "SELECT tok_in, tok_out, tok_cw, tok_cr FROM session WHERE id=?1",
                [sid],
                |r| {
                    let g = |i| r.get::<_, Option<i64>>(i).map(|v| v.unwrap_or(0));
                    Ok([g(0)?, g(1)?, g(2)?, g(3)?])
                },
            )?
        };
        tx.execute(
            "UPDATE session SET tok_in=?2, tok_out=?3, tok_cw=?4, tok_cr=?5, tok_last_id=?6 WHERE id=?1",
            params![
                sid,
                b[0] + d.usage.input,
                b[1] + d.usage.output,
                b[2] + d.usage.cache_write,
                b[3] + d.usage.cache_read,
                d.last_msg_id
            ],
        )?;
        Ok(())
    }

    /// After a reset the whole file is read again, so what earlier reads stored from it goes.
    fn clear_stored(&self) -> Result<()> {
        if !self.reset {
            return Ok(());
        }
        let (tx, sid) = (self.tx, self.sid());
        tx.execute("DELETE FROM jira_cand WHERE session_id=?1", [sid])?;
        tx.execute("DELETE FROM jira_evidence WHERE session_id=?1", [sid])?;
        tx.execute("DELETE FROM output WHERE session_id=?1", [sid])?;
        tx.execute(
            "DELETE FROM stream WHERE session_id=?1 AND kind='output'",
            [sid],
        )?;
        tx.execute("DELETE FROM meta WHERE key=?1", [format!("folders:{sid}")])?;
        Ok(())
    }

    /// The Jira keys the session mentioned, the evidence for each project prefix and its host.
    fn store_jira(&self) -> Result<()> {
        let (tx, d, sid) = (self.tx, self.d, self.sid());
        for (k, ts) in &d.jira {
            tx.execute(
                "INSERT OR IGNORE INTO jira_cand(session_id,key,ts) VALUES(?1,?2,?3)",
                params![sid, k, ts],
            )?;
        }
        for (kind, set) in [
            ("url", &d.jira_url_prefixes),
            ("branch", &d.jira_branch_prefixes),
            ("prompt", &d.jira_prompt_prefixes),
        ] {
            for p in set {
                tx.execute(
                    "INSERT OR IGNORE INTO jira_evidence(prefix,kind,session_id) VALUES(?1,?2,?3)",
                    params![p, kind, sid],
                )?;
            }
        }
        for (prefix, host) in &d.jira_hosts {
            meta_set(tx, &format!("jira_host:{prefix}"), host)?;
        }
        Ok(())
    }

    /// The outputs found, and the five folders the session wrote in most.
    fn store_outputs(&self) -> Result<()> {
        let (tx, d, sid) = (self.tx, self.d, self.sid());
        for o in &d.outputs {
            add_output(
                tx,
                sid,
                o.kind,
                &o.value,
                o.url.as_deref(),
                o.title.as_deref(),
                o.ts,
            )?;
        }
        if !d.folders.is_empty() {
            let mk = format!("folders:{sid}");
            let mut counts: BTreeMap<String, u32> = tx
                .query_row("SELECT value FROM meta WHERE key=?1", [&mk], |r| {
                    r.get::<_, String>(0)
                })
                .optional()?
                .and_then(|s| serde_json::from_str(&s).ok())
                .unwrap_or_default();
            for (k, v) in &d.folders {
                *counts.entry(k.clone()).or_insert(0) += v;
            }
            meta_set(tx, &mk, &serde_json::to_string(&counts)?)?;
            let mut top: Vec<(&String, &u32)> = counts.iter().collect();
            top.sort_by(|a, b| b.1.cmp(a.1).then(a.0.cmp(b.0)));
            tx.execute(
                "DELETE FROM output WHERE session_id=?1 AND kind='folder'",
                [sid],
            )?;
            tx.execute(
                "DELETE FROM stream WHERE session_id=?1 AND kind='output' AND key LIKE 'folder:%'",
                [sid],
            )?;
            let now = now_ms();
            for (dir, _) in top.into_iter().take(5) {
                add_output(tx, sid, "folder", dir, None, None, d.last_ts.unwrap_or(now))?;
            }
        }
        Ok(())
    }

    /// The multiple-choice questions the agent asked and your picks. Before the search text, which
    /// holds them.
    fn store_asked(&self) -> Result<()> {
        crate::asked::store::record(self.tx, self.sid(), &self.d.asked, self.reset)
    }

    /// The text the search index holds for the session.
    fn store_search(&self) -> Result<()> {
        fts_write(
            self.tx,
            self.sid(),
            &self.d.prompts_text,
            &self.d.replies_text,
            self.reset,
            PROMPTS_CAP,
            REPLIES_CAP,
        )
    }
}

pub(super) fn add_output(
    tx: &Connection,
    sid: &str,
    kind: &str,
    value: &str,
    url: Option<&str>,
    title: Option<&str>,
    ts: i64,
) -> Result<()> {
    tx.execute(
        "INSERT OR IGNORE INTO output(session_id,kind,value,url,first_seen_at) VALUES(?1,?2,?3,?4,?5)",
        params![sid, kind, value, url, ts],
    )?;
    let status = match kind {
        "pr" => "opened",
        "artifact" => "published",
        "commit" => "committed",
        "folder" => "written",
        _ => "mentioned",
    };
    tx.execute(
        "INSERT INTO stream(session_id,kind,key,title,status,detail,link,sort,updated_at)
         VALUES(?1,'output',?2,?3,?4,?5,?6,2,?7) ON CONFLICT(session_id,kind,key) DO NOTHING",
        params![
            sid,
            format!("{kind}:{value}"),
            title.unwrap_or(value),
            status,
            kind,
            url,
            ts
        ],
    )?;
    Ok(())
}
