//! The temporary home most integration tests build: eye's own home, a config that follows one
//! agent's folder, and the database.

use agent_eye::agents::{self, Agents};
use agent_eye::config::Config;
use agent_eye::db::Db;
use agent_eye::paths::Paths;
use agent_eye::scan::{scan, ScanStats};
use std::path::{Path, PathBuf};

pub struct World {
    pub _tmp: tempfile::TempDir,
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
        let paths = Paths {
            home: tmp.path().join("home"),
        };
        paths.ensure_home().unwrap();
        let cfg = Config::parse(&format!(
            "[agents]\nenabled = [\"{agent}\"]\n[agents.{agent}]\ndir = \"{}\"\n",
            dir.display()
        ))
        .unwrap();
        let db = Db::open(&paths.db_path()).unwrap();
        World {
            _tmp: tmp,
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
}

/// Let eye index sessions in temp folders, in the config file a CLI run reads (`[exclude] temp`).
pub fn index_temp(config: &Path) {
    let t = std::fs::read_to_string(config).unwrap();
    std::fs::write(config, t.replacen("temp = true", "temp = false", 1)).unwrap();
}
