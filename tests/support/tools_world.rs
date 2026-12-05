//! What the tool-call tests share: a Claude Code session in a temp folder with a sub-agent, and the
//! rows its calls come to. Each test file declares `world` (`support/world.rs`) and this module.

use super::world::World;
use agent_eye::config::Config;
use agent_eye::tools::backfill;
use std::io::Write;
use std::path::{Path, PathBuf};

pub const SID: &str = "cccccccc-0000-4000-8000-000000000007";
pub const MAIN: &str = include_str!("../fixtures/claude-tools.jsonl");
pub const SUB: &str = include_str!("../fixtures/claude-tools-sub.jsonl");

/// A Claude Code session whose transcript is `main` and whose sub-agent's is `sub`, in a temp folder
/// eye is told to index.
pub fn env(main: &str, sub: &str) -> World {
    let tmp = tempfile::tempdir().unwrap();
    let claude = tmp.path().join("claude");
    let proj = claude.join("projects/-tmp-demo");
    std::fs::create_dir_all(proj.join(SID).join("subagents")).unwrap();
    std::fs::write(proj.join(format!("{SID}.jsonl")), main).unwrap();
    std::fs::write(proj.join(SID).join("subagents/agent-1.jsonl"), sub).unwrap();
    World::around(tmp, claude.clone(), |paths| {
        let mut cfg = Config::load_or_create(&paths.config_path()).unwrap();
        // the test's sessions live in temp folders, which eye leaves out by default
        cfg.exclude.temp = false;
        cfg.override_agent_dir("claude", claude);
        cfg
    })
}

/// The first `n` lines of `text`, each with its line break.
pub fn head(text: &str, n: usize) -> String {
    text.lines().take(n).map(|l| format!("{l}\n")).collect()
}

pub fn tail(text: &str, n: usize) -> String {
    text.lines().skip(n).map(|l| format!("{l}\n")).collect()
}

impl World {
    pub fn transcript(&self) -> PathBuf {
        self.dir
            .join("projects/-tmp-demo")
            .join(format!("{SID}.jsonl"))
    }

    pub fn sub(&self) -> PathBuf {
        self.dir
            .join("projects/-tmp-demo")
            .join(SID)
            .join("subagents/agent-1.jsonl")
    }

    /// The database as it was before schema 19: sessions read, no tool calls.
    pub fn forget_tools(&self) {
        for t in ["tool_day", "program_day", "tool_state"] {
            self.db
                .conn
                .execute(&format!("DELETE FROM {t}"), [])
                .unwrap();
        }
    }

    pub fn backfill(&mut self) -> backfill::Pass {
        backfill::run_all(&mut self.db, &self.paths, &self.cfg).unwrap()
    }

    /// The session's calls by tool and `sub`, whatever day: `(tool, sub, calls, errors, blocked,
    /// declined, interrupted, unknown, out_bytes)`.
    pub fn calls(&self) -> Vec<(String, i64, [i64; 7])> {
        self.db
            .conn
            .prepare(
                "SELECT tool, sub, sum(calls), sum(errors), sum(blocked), sum(declined), sum(interrupted),
                        sum(unknown), sum(out_bytes) FROM tool_day WHERE session_id=?1
                 GROUP BY tool, sub ORDER BY tool, sub",
            )
            .unwrap()
            .query_map([SID], |r| {
                let mut n = [0; 7];
                for (i, v) in n.iter_mut().enumerate() {
                    *v = r.get(i + 2)?;
                }
                Ok((r.get(0)?, r.get(1)?, n))
            })
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap()
    }

    /// The session's programs, whatever day: `(program, lines, starts)`.
    pub fn programs(&self) -> Vec<(String, i64, i64)> {
        self.db
            .conn
            .prepare(
                "SELECT program, sum(lines), sum(starts) FROM program_day WHERE session_id=?1
                 GROUP BY program ORDER BY program",
            )
            .unwrap()
            .query_map([SID], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
            .unwrap()
            .collect::<rusqlite::Result<_>>()
            .unwrap()
    }

    /// Everything the session's calls came to: its tools and its programs.
    pub fn counted(&self) -> Counted {
        (self.calls(), self.programs())
    }

    pub fn all_rows(&self) -> i64 {
        ["tool_day", "program_day", "tool_state"]
            .iter()
            .map(|t| {
                self.db
                    .conn
                    .query_row(&format!("SELECT count(*) FROM {t}"), [], |r| {
                        r.get::<_, i64>(0)
                    })
                    .unwrap()
            })
            .sum()
    }
}

pub fn append(path: &Path, text: &str) {
    let mut f = std::fs::OpenOptions::new().append(true).open(path).unwrap();
    f.write_all(text.as_bytes()).unwrap();
}

/// The calls and the programs of a session, as `World::calls` and `World::programs` give them.
pub type Counted = (Vec<(String, i64, [i64; 7])>, Vec<(String, i64, i64)>);

/// What a session that was read, lost its tool calls (as before the upgrade) and then grew holds
/// when the whole files are read at once.
pub fn whole_read() -> Counted {
    let mut e = env(MAIN, SUB);
    e.scan();
    e.backfill();
    e.counted()
}

/// The calls refused by you in the session, `(declined, interrupted)`, of every tool.
pub fn refusals(e: &World) -> (i64, i64) {
    e.calls()
        .iter()
        .fold((0, 0), |a, c| (a.0 + c.2[3], a.1 + c.2[4]))
}

/// `MAIN` up to the refusal of its `Bash` call that the interrupt notice follows (line 13), and the
/// notice and the rest after it. Before it, the `Edit` call was declined (line 10, the agent went on).
pub const ENDS_ON_A_REFUSAL: usize = 13;
