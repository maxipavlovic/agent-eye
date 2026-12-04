//! Planning a tidy for tonight, making its copy when it starts, and measuring what it left when it
//! ends.

use super::check;
use super::measure;
use super::prompt;
use super::record::{Counts, Outcome, Record};
use super::report::{self, Now};
use super::tree::{self, Tree};
use super::{canonical, copy_dir, label, COPY, KIND, NOTES};
use crate::agents::{AgentRef, Agents, MemoryLimit, MemoryStore};
use crate::config::Config;
use crate::db::Db;
use crate::memory::health::Health;
use crate::memory::{self, folder, similar, Options};
use crate::night::{self, iso, Limit, Mode, Run};
use crate::paths::Paths;
use crate::util::now_ms;
use anyhow::{bail, Context, Result};
use std::collections::BTreeMap;
use std::path::Path;

/// What a plan asks for.
#[derive(Debug, Clone, Default)]
pub struct PlanOpts {
    /// The store, by name, as `memory index` or `claude:memory index`. None takes the only store.
    pub store: Option<String>,
    /// The agent that does the tidying (default: the store's own agent when it may run at night,
    /// else the first that may).
    pub agent: Option<String>,
    pub limit: Option<Limit>,
}

/// Every store of every enabled agent, with its agent.
fn all_stores(agents: &Agents) -> Vec<(AgentRef, MemoryStore)> {
    agents
        .iter()
        .flat_map(|a| a.memory_stores().into_iter().map(move |s| (a.clone(), s)))
        .collect()
}

fn title_of(agent: &AgentRef, s: &MemoryStore) -> String {
    format!("{} · {} ({})", agent.short_name(), s.store, s.from)
}

/// The store a plan names: one store per run.
fn pick<'a>(
    stores: &'a [(AgentRef, MemoryStore)],
    want: Option<&str>,
) -> Result<&'a (AgentRef, MemoryStore)> {
    let list = || {
        stores
            .iter()
            .map(|(a, s)| format!("{}:{}", a.id(), s.store))
            .collect::<Vec<_>>()
            .join(", ")
    };
    match (want.map(str::trim).filter(|w| !w.is_empty()), stores) {
        (_, []) => bail!("eye finds no memory store of any enabled agent (see `eye memory`)"),
        (None, [one]) => Ok(one),
        (None, _) => bail!(
            "there is more than one memory store; a tidy covers one: say which with --store ({})",
            list()
        ),
        (Some(w), _) => {
            let (agent, name) = w.split_once(':').map_or((None, w), |(a, n)| (Some(a), n));
            let hits: Vec<_> = stores
                .iter()
                .filter(|(a, s)| {
                    s.store.eq_ignore_ascii_case(name.trim())
                        && agent.is_none_or(|x| a.id().eq_ignore_ascii_case(x.trim()))
                })
                .collect();
            match hits.as_slice() {
                [one] => Ok(one),
                [] => bail!("no memory store is called '{w}' (the stores: {})", list()),
                _ => bail!(
                    "more than one memory store is called '{w}': name the agent too, as agent:name ({})",
                    list()
                ),
            }
        }
    }
}

/// The agent that tidies: the one asked for, else the store's own, else the first enabled one
/// whose night gate lets it start.
fn runner(cfg: &Config, agents: &Agents, own: &AgentRef, asked: Option<&str>) -> Result<AgentRef> {
    if let Some(id) = asked.map(str::trim).filter(|a| !a.is_empty()) {
        let a = agents
            .get(id)
            .cloned()
            .with_context(|| format!("the agent '{id}' is not enabled"))?;
        night::barrier::gate_for(cfg, a.id())?;
        return Ok(a);
    }
    if night::barrier::gate_for(cfg, own.id()).is_ok() {
        return Ok(own.clone());
    }
    agents
        .iter()
        .find(|a| night::barrier::gate_for(cfg, a.id()).is_ok())
        .cloned()
        .map_or_else(
            // say why the store's own agent cannot run
            || night::barrier::gate_for(cfg, own.id()).map(|_| own.clone()),
            Ok,
        )
}

/// Plan a tidy of one store for tonight. Returns the run and, when the store needs little, a line
/// that says so (the run is planned anyway).
pub fn plan(db: &Db, cfg: &Config, agents: &Agents, o: &PlanOpts) -> Result<(Run, Option<String>)> {
    let stores = all_stores(agents);
    let (own, store) = pick(&stores, o.store.as_deref())?;
    let dir = store.dir.to_string_lossy().into_owned();
    anyhow::ensure!(
        store.dir.is_dir(),
        "the memory folder of that store is not there"
    );
    // the folder is read now, so that one too big to copy is refused when it is planned
    tree::scan(&store.dir)?;
    let title = title_of(own, store);
    let open = night::list(db, false)?
        .into_iter()
        .find(|r| r.kind == KIND && r.is_open() && canonical(&r.folder) == canonical(&dir));
    if let Some(r) = open {
        bail!("a tidy of {title} is already {} (run {})", r.status, r.id);
    }
    let agent = runner(cfg, agents, own, o.agent.as_deref())?;
    if let Some(l) = o.limit {
        night::check_limit(db, &agent, l)?;
    }
    let run = night::insert(
        db,
        &Run {
            kind: KIND.into(),
            agent: agent.id().into(),
            folder: dir,
            prompt: label(&title),
            night: night::tonight(cfg, now_ms())?,
            limit_kind: o.limit.map(|l| l.kind().into()),
            limit_value: o.limit.map(|l| l.value()),
            created_at: now_ms(),
            isolation: Some(Mode::Copy.text().into()),
            ..Run::default()
        },
    )?;
    let note = match memory::build(db, agents, now_ms(), Options::default()) {
        Ok(r) => r
            .stores
            .iter()
            .find(|h| h.agent == own.id() && h.store == store.store)
            .and_then(|h| advice(h, &measure::counts(&store.dir, store))),
        Err(_) => None,
    };
    Ok((run, note))
}

/// A line that says a store needs little, when it does: under 70% of its limit, nothing cut, no
/// stale, oversized or repeated memory and no long index line.
pub fn advice(h: &Health, c: &Counts) -> Option<String> {
    let full = c.percent.is_some_and(|p| p >= 70);
    let cut = h.loaded.as_ref().is_some_and(|l| !l.cut.is_empty());
    let stale = h.stale.as_ref().is_some_and(|s| !s.is_empty());
    let repeated = h.similar.as_ref().is_some_and(|s| !s.is_empty());
    (!(full || cut || stale || repeated || c.oversized > 0 || c.long_lines > 0)).then(|| {
        format!(
            "{} needs little: {}nothing cut, stale, oversized or repeated. The run would have little to do.",
            h.title(),
            c.percent.map_or(String::new(), |p| format!("{p}% of its limit, "))
        )
    })
}

/// What starting a tidy made.
#[derive(Debug, Clone)]
pub struct Prepared {
    pub iso: iso::Isolation,
    /// The prompt of the run, for its agent.
    pub prompt: String,
}

/// Make the run's copy and write down where the memory stands. Nothing in the real folder is
/// touched: it is read.
pub fn prepare(db: &Db, paths: &Paths, agents: &Agents, run: &Run, now: i64) -> Result<Prepared> {
    let here = canonical(&run.folder);
    let (own, store) = all_stores(agents)
        .into_iter()
        .find(|(_, s)| canonical(&s.dir.to_string_lossy()) == here)
        .context("eye does not find that memory store any more")?;
    let work = night::run_dir(paths, run.id).join("work");
    let mem = work.join(COPY);
    if work.exists() {
        std::fs::remove_dir_all(&work).context("clearing an earlier start of this run")?;
    }
    std::fs::create_dir_all(&mem)?;
    let live = tree::scan(&store.dir)?;
    tree::copy_files(&store.dir, &mem, &live)?;
    let copy = tree::scan(&mem)?;
    let (files, _) = folder::read(&mem, store.loaded.as_deref());
    let info: BTreeMap<String, (Option<String>, i64)> = files
        .iter()
        .map(|f| (f.name.clone(), (f.kind.clone(), f.bytes)))
        .collect();
    let refresh = !db.is_read_only();
    let health = memory::build(db, agents, now, Options { refresh })?
        .stores
        .into_iter()
        .find(|h| h.agent == own.id() && h.store == store.store)
        .context("the store has no health reading")?;
    let counts = measure::counts(&mem, &store);
    let day = crate::usage::day_of(now, &crate::worked::summary::local_offset_ms);
    let index_file = store.loaded.clone().filter(|_| store.indexed);
    let stale: Vec<String> = health
        .stale
        .clone()
        .unwrap_or_default()
        .into_iter()
        .filter(|n| info.get(n).and_then(|f| f.0.as_deref()) == Some("project"))
        .collect();
    let rec = Record {
        agent: own.id().into(),
        store: store.store.clone(),
        title: title_of(&own, &store),
        loaded: store.loaded.clone(),
        index_file: index_file.clone(),
        started_at: now,
        day: day.clone(),
        before: counts.clone(),
        files: copy.manifest(),
        stale,
        outcome: None,
        applied: None,
    };
    rec.save(paths, run.id)?;
    let prompt = prompt::render(&prompt::Input {
        health: &health,
        counts: &counts,
        files: &info,
        index_file: index_file.as_deref(),
        day: &day,
    });
    Ok(Prepared {
        iso: iso::Isolation {
            cwd: work.clone(),
            root: work,
            branch: None,
            base_ref: Some(copy.hash()),
        },
        prompt,
    })
}

/// The pairs of file names a run wrote in its notes: both must be files of the copy, and the two
/// different. Anything else in the notes is ignored: no text of the notes is ever kept.
fn notes_pairs(work: &Path, kind: &str, copy: &Tree) -> Vec<[String; 2]> {
    const MAX_NOTES: u64 = 64 << 10;
    const MAX_PAIRS: usize = 100;
    let path = work.join(NOTES);
    let ok = std::fs::metadata(&path).is_ok_and(|m| m.is_file() && m.len() <= MAX_NOTES);
    let Some(v) = ok
        .then(|| std::fs::read_to_string(&path).ok())
        .flatten()
        .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
    else {
        return vec![];
    };
    let mut out: Vec<[String; 2]> = vec![];
    for p in v.get(kind).and_then(|a| a.as_array()).into_iter().flatten() {
        let pair = p.as_array().filter(|a| a.len() == 2);
        let names = pair.and_then(|a| Some((a[0].as_str()?, a[1].as_str()?)));
        if let Some((a, b)) = names {
            let (a, b) = if a <= b { (a, b) } else { (b, a) };
            if a != b && copy.files.contains_key(a) && copy.files.contains_key(b) {
                let p = [a.to_string(), b.to_string()];
                if !out.contains(&p) {
                    out.push(p);
                }
            }
        }
        if out.len() >= MAX_PAIRS {
            break;
        }
    }
    out
}

/// What a tidy run left, worked out when its process has ended: the sentences for the card and
/// the diff stat. The record is updated. Never holds memory text.
pub fn finish(paths: &Paths, agents: &Agents, run: &Run) -> (Option<String>, String) {
    let Ok(Some(mut rec)) = Record::load(paths, run.id) else {
        return (
            Some(
                "This tidy has no record of where the memory stood, so there is nothing to check."
                    .into(),
            ),
            String::new(),
        );
    };
    let outcome = measure_outcome(agents, run, &rec);
    let (stat, text) = match &outcome {
        Some((o, stat)) => {
            rec.outcome = Some(o.clone());
            let st = report::status(
                run,
                &rec,
                &Now {
                    live_unchanged: Some(!o.live_changed),
                    copy_there: true,
                },
            );
            (stat.clone(), report::lines(run, &rec, &st).join("\n"))
        }
        None => (
            String::new(),
            "The run left no copy to check, so there is nothing to apply.".to_string(),
        ),
    };
    let _ = rec.save(paths, run.id);
    (Some(text), stat)
}

/// The outcome and the diff stat, or None when the copy is not there.
fn measure_outcome(agents: &Agents, run: &Run, rec: &Record) -> Option<(Outcome, String)> {
    let copy_dir = copy_dir(run).filter(|d| d.is_dir())?;
    let work = copy_dir.parent()?.to_path_buf();
    let copy = tree::scan(&copy_dir).ok()?;
    let synth = MemoryStore {
        store: rec.store.clone(),
        from: String::new(),
        dir: copy_dir.clone(),
        project_dir: None,
        loaded: rec.loaded.clone(),
        indexed: rec.index_file.is_some(),
        limit: rec
            .before
            .line_limit
            .zip(rec.before.byte_limit)
            .map(|(lines, bytes)| MemoryLimit { lines, bytes }),
        opens: false,
        recorded: None,
    };
    let after = measure::counts(&copy_dir, &synth);
    let live_dir = super::find_store(agents, run, rec).map(|s| s.dir);
    let unchanged = live_dir
        .as_deref()
        .and_then(|d| tree::scan(d).ok())
        .map(|t| (t.hash(), t));
    let live_changed = unchanged
        .as_ref()
        .is_none_or(|(h, _)| Some(h.as_str()) != run.base_ref.as_deref());
    let mut o = Outcome {
        after,
        live_changed,
        ..Outcome::default()
    };
    let mut stat = String::new();
    if let (Some(dir), Some((_, live))) = (live_dir.as_deref(), unchanged.as_ref()) {
        if !live_changed {
            let v = check::compare(dir, &copy_dir, live, &copy, rec);
            o.checked = true;
            o.problems = v.problems;
            o.moved = v.moved;
            o.reordered = v.reordered;
            o.shortened = v.shortened;
            o.split = v.split;
            o.merged = v.merged;
            o.archive = v.archive;
            stat = super::diff::stat(dir, &copy_dir, live, &copy);
        }
    }
    // pairs for the person: those eye finds in the copy and those the run named
    let (files, _) = folder::read(&copy_dir, rec.loaded.as_deref());
    let mut dupes: Vec<[String; 2]> = similar::pairs(&files)
        .unwrap_or_default()
        .into_iter()
        .map(|(a, b)| if a <= b { [a, b] } else { [b, a] })
        .collect();
    for p in notes_pairs(&work, "near_duplicates", &copy) {
        if !dupes.contains(&p) {
            dupes.push(p);
        }
    }
    o.near_duplicates = dupes;
    o.contradictions = notes_pairs(&work, "contradictions", &copy);
    Some((o, stat))
}
