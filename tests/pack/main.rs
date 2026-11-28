//! `eye export` and `eye import`: a pack moves everything to another home, merges into an existing
//! one, refuses damaged and newer packs, and writes one session as a page.

#[allow(dead_code)]
#[path = "../support/world.rs"]
mod world;

use agent_eye::backup::{self, Reason};
use agent_eye::config::Config;
use agent_eye::db::{Db, SCHEMA_VERSION};
use agent_eye::install::Opts;
use agent_eye::pack;
use agent_eye::paths::Paths;
use agent_eye::platform::service::{Manager, Timing};
use agent_eye::scan::scan;
use std::path::{Path, PathBuf};
use world::index_temp;

const S1: &str = "aaaaaaaa-0000-4000-8000-000000000001";
const S2: &str = "bbbbbbbb-0000-4000-8000-000000000002";
const S3: &str = "cccccccc-0000-4000-8000-000000000003";
const SECRET: &str = "ghp_AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA";

fn transcript(id: &str, cwd: &str, prompt: &str, hour: u32) -> String {
    format!(
        "{{\"type\":\"user\",\"timestamp\":\"2026-11-01T{hour:02}:01:40.000Z\",\"cwd\":\"{cwd}\",\"sessionId\":\"{id}\",\"message\":{{\"content\":\"{prompt}\"}}}}\n{{\"type\":\"assistant\",\"timestamp\":\"2026-11-01T{hour:02}:02:40.000Z\",\"cwd\":\"{cwd}\",\"sessionId\":\"{id}\",\"message\":{{\"content\":[{{\"type\":\"text\",\"text\":\"Done with {prompt}\"}}]}}}}\n"
    )
}

/// Claude's folder name for a path.
fn enc(p: &Path) -> String {
    p.to_string_lossy()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect()
}

/// A fake user home with Claude Code's folder and eye's home inside, as the binary sees it.
struct Home {
    home: PathBuf,
}

impl Home {
    fn new(root: &Path, rel: &str) -> Home {
        let home = root.join(rel);
        std::fs::create_dir_all(home.join(".claude/projects")).unwrap();
        // the test's sessions live in temp folders, which eye leaves out by default
        std::fs::create_dir_all(home.join(".agent-eye")).unwrap();
        std::fs::write(
            home.join(".agent-eye/config.toml"),
            "[exclude]\ntemp = false\n",
        )
        .unwrap();
        Home { home }
    }
    fn code(&self) -> PathBuf {
        self.home.join("code")
    }
    fn eye_home(&self) -> PathBuf {
        self.home.join(".agent-eye")
    }
    fn write_transcript(&self, id: &str, prompt: &str, hour: u32) -> PathBuf {
        let dir = self.home.join(".claude/projects").join(enc(&self.code()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join(format!("{id}.jsonl"));
        std::fs::write(
            &p,
            transcript(id, &self.code().to_string_lossy(), prompt, hour),
        )
        .unwrap();
        p
    }
    fn eye(&self, args: &[&str]) -> std::process::Output {
        std::process::Command::new(env!("CARGO_BIN_EXE_agent-eye"))
            .env("HOME", &self.home)
            .env_remove("EYE_HOME")
            .env_remove("EYE_CLAUDE_DIR")
            .env("PATH", "/usr/bin:/bin")
            .env("NO_COLOR", "1")
            .args(args)
            .current_dir(&self.home)
            .stdin(std::process::Stdio::null())
            .output()
            .unwrap()
    }
    /// Run eye with `input` on its standard input; standard output comes back as bytes.
    fn piped(&self, args: &[&str], input: &[u8]) -> std::process::Output {
        use std::io::Write;
        let mut child = std::process::Command::new(env!("CARGO_BIN_EXE_agent-eye"))
            .env("HOME", &self.home)
            .env_remove("EYE_HOME")
            .env_remove("EYE_CLAUDE_DIR")
            .env("PATH", "/usr/bin:/bin")
            .env("NO_COLOR", "1")
            .args(args)
            .current_dir(&self.home)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .stderr(std::process::Stdio::piped())
            .spawn()
            .unwrap();
        child.stdin.take().unwrap().write_all(input).unwrap();
        child.wait_with_output().unwrap()
    }
    fn ok(&self, args: &[&str]) -> String {
        let o = self.eye(args);
        let t = text(&o);
        assert!(o.status.success(), "eye {args:?}: {t}");
        t
    }
}

fn text(o: &std::process::Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr)
    )
}

fn json(h: &Home, args: &[&str]) -> serde_json::Value {
    let o = h.eye(args);
    assert!(o.status.success(), "{}", text(&o));
    serde_json::from_slice(&o.stdout).unwrap()
}

/// The ids in a home's database, read directly (`eye ls` leaves old sessions out).
fn session_ids(h: &Home) -> Vec<String> {
    let db = Db::open(&h.eye_home().join("eye.db")).unwrap();
    let mut v: Vec<String> = db
        .all_sessions()
        .unwrap()
        .into_iter()
        .map(|s| s.id)
        .collect();
    v.sort();
    v
}

fn find_pack(dir: &Path) -> PathBuf {
    std::fs::read_dir(dir)
        .unwrap()
        .flatten()
        .map(|e| e.path())
        .find(|p| p.extension().is_some_and(|e| e == "eyepack"))
        .expect("a pack in the folder")
}

/// Home A: two sessions (one archived, one only with the agent), an idea.
fn home_a(root: &Path) -> Home {
    let a = Home::new(root, "a/Users/max");
    a.write_transcript(S1, "first task", 10);
    let p2 = a.write_transcript(S2, &format!("second task with {SECRET}"), 11);
    a.ok(&["scan"]);
    a.ok(&["archive", S1]);
    assert!(p2.exists());
    a.ok(&[
        "idea",
        "add",
        "Try the pack",
        "--dir",
        &a.code().to_string_lossy(),
    ]);
    a
}

fn opts(paths: &Paths) -> Opts {
    Opts {
        eye_home: paths.home.clone(),
        bin_dir: paths.home.join("bin"),
        package: None,
        old_bin_dir: None,
        manager: Manager::current(),
        service_dir: paths.home.join("agents"),
        exe: std::env::current_exe().unwrap(),
        dry_run: false,
        no_service: true,
        purge: false,
        board: false,
        programs: None,
        timing: Timing::REAL,
    }
}

/// An eye home with its own Claude folder, scanned.
struct Local {
    paths: Paths,
    cfg: Config,
    claude: PathBuf,
}

impl Local {
    fn new(root: &Path, name: &str) -> Local {
        let claude = root.join(name).join("claude");
        std::fs::create_dir_all(claude.join("projects/-tmp-demo")).unwrap();
        let paths = Paths {
            home: root.join(name).join("eye"),
        };
        paths.ensure_home().unwrap();
        let mut cfg = Config::load_or_create(&paths.config_path()).unwrap();
        // the test's sessions live in temp folders, which eye leaves out by default
        index_temp(&paths.config_path());
        cfg.exclude.temp = false;
        cfg.override_agent_dir("claude", claude.clone());
        Local { paths, cfg, claude }
    }
    fn session(&self, id: &str, prompt: &str, hour: u32) {
        std::fs::write(
            self.claude.join(format!("projects/-tmp-demo/{id}.jsonl")),
            transcript(id, "/tmp/demo", prompt, hour),
        )
        .unwrap();
    }
    fn scan(&self) -> Db {
        let mut db = Db::open(&self.paths.db_path()).unwrap();
        scan(&mut db, &self.cfg, false).unwrap();
        db
    }
}

fn export_to(l: &Local, db: &Db, file: &Path) {
    let agents = agent_eye::agents::enabled(&l.cfg);
    pack::export(db, &l.paths, &agents, &l.cfg, file).unwrap();
}

fn import_in(l: &Local, file: &Path) -> pack::Plan {
    pack::plan(&l.paths, &l.cfg, file).unwrap()
}

fn count(db: &Db, sql: &str) -> i64 {
    db.conn.query_row(sql, [], |r| r.get(0)).unwrap()
}

mod home;
mod merge;
mod refuse;
mod snapshot;
mod streams;
