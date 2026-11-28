//! The temporary home the integration tests build: eye's own home, a config that follows one
//! agent's folder, and the database. A test adds what is its own as `impl World` in its file.

use agent_eye::agents::{self, Agents};
use agent_eye::config::Config;
use agent_eye::db::Db;
use agent_eye::model::Session;
use agent_eye::paths::Paths;
use agent_eye::scan::{scan, ScanStats};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

pub struct World {
    /// The temporary folder everything of the world is in; it is removed with the world.
    pub tmp: tempfile::TempDir,
    /// The agent's folder, `<tmp>/<agent>`: empty until the test fills it.
    pub dir: PathBuf,
    pub paths: Paths,
    pub cfg: Config,
    pub db: Db,
}

impl World {
    /// A home of its own and an empty folder of `agent`, the only agent that is followed.
    pub fn new(agent: &str) -> World {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join(agent);
        std::fs::create_dir_all(&dir).unwrap();
        World::around(tmp, dir.clone(), |_| {
            Config::parse(&format!(
                "[agents]\nenabled = [\"{agent}\"]\n[agents.{agent}]\ndir = \"{}\"\n",
                dir.display()
            ))
            .unwrap()
        })
    }

    /// A home of its own below `tmp` (`<tmp>/home`) and the config `cfg` makes once that home
    /// exists, for a test whose agents or settings are its own. `dir` is the folder it follows.
    pub fn around(
        tmp: tempfile::TempDir,
        dir: PathBuf,
        cfg: impl FnOnce(&Paths) -> Config,
    ) -> World {
        let paths = Paths {
            home: tmp.path().join("home"),
        };
        paths.ensure_home().unwrap();
        let cfg = cfg(&paths);
        let db = Db::open(&paths.db_path()).unwrap();
        World {
            tmp,
            dir,
            paths,
            cfg,
            db,
        }
    }

    pub fn agents(&self) -> Agents {
        agents::enabled(&self.cfg)
    }

    pub fn scan(&mut self) -> ScanStats {
        scan(&mut self.db, &self.cfg, false).unwrap()
    }

    /// The session the index holds under `id`.
    pub fn session(&self, id: &str) -> Session {
        self.db.session_by_id(id).unwrap().unwrap()
    }
}

/// Let eye index sessions in temp folders, in the config file a CLI run reads (`[exclude] temp`).
pub fn index_temp(config: &Path) {
    let t = std::fs::read_to_string(config).unwrap();
    std::fs::write(config, t.replacen("temp = true", "temp = false", 1)).unwrap();
}

/// Let the binary write its own coverage when the suite runs under `cargo llvm-cov`: a command
/// that starts from an empty environment needs the profile file passed on.
pub fn keep_coverage(cmd: &mut Command) {
    if let Some(v) = std::env::var_os("LLVM_PROFILE_FILE") {
        cmd.env("LLVM_PROFILE_FILE", v);
    }
}

/// The `agent-eye` binary the way the CLI tests run it: no colour, nothing on stdin, the coverage
/// profile of this run passed on. The test sets `HOME`, `EYE_HOME` and what else is its own.
pub fn eye_command() -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_agent-eye"));
    cmd.env("NO_COLOR", "1").stdin(Stdio::null());
    keep_coverage(&mut cmd);
    cmd
}

/// `eye_command` on a home of its own: `HOME` is `home`, eye keeps its files in
/// `<home>/.agent-eye`, no agent folder or program of the caller's reaches it, and `PATH` holds
/// nothing but the system folders, so an agent is there only when the test puts one there.
pub fn eye_at(home: &Path) -> Command {
    let mut cmd = eye_command();
    cmd.env("HOME", home)
        .env("PATH", "/usr/bin:/bin")
        .env_remove("EYE_HOME")
        .env_remove("EYE_CLAUDE_DIR")
        .env_remove("EYE_CLAUDE_BIN")
        .env_remove("EYE_CODEX_BIN")
        .env_remove("CODEX_HOME");
    cmd
}
