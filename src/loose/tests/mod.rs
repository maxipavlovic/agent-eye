use super::find::{find, Input, Sess};
use super::probe::{parse_docker_ps, Docker, Probe, System};
use super::*;
use crate::db::Db;
use crate::platform::procs::{Info, Proc};
use crate::worked;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

mod git_leftovers;
mod owner;
mod results;
mod stop;

const NOW: i64 = 1_800_000_000_000;

/// A machine that answers from tables.
#[derive(Default)]
struct Fake {
    procs: Vec<Proc>,
    boxes: Vec<Docker>,
    git: HashMap<String, String>,
    roots: Vec<PathBuf>,
    infos: HashMap<u32, Info>,
    killed: Mutex<Vec<u32>>,
    acted: Mutex<Vec<String>>,
    act_fails: Option<String>,
}

impl Probe for Fake {
    fn processes(&self, want: &dyn Fn(&str) -> bool) -> Vec<Proc> {
        self.procs
            .iter()
            .filter(|p| want(&p.command))
            .cloned()
            .collect()
    }
    fn proc_info(&self, pid: u32) -> Option<Info> {
        self.infos.get(&pid).cloned()
    }
    fn terminate(&self, pid: u32) -> std::io::Result<()> {
        self.killed.lock().unwrap().push(pid);
        Ok(())
    }
    fn docker(&self) -> Vec<Docker> {
        self.boxes.clone()
    }
    fn docker_stop(&self, id: &str) -> Result<String, String> {
        self.acted.lock().unwrap().push(format!("docker stop {id}"));
        Ok(id.into())
    }
    fn git(&self, dir: &Path, args: &[&str]) -> Option<String> {
        self.git
            .get(&format!("{} {}", dir.display(), args.join(" ")))
            .cloned()
    }
    fn git_act(&self, dir: &Path, args: &[&str]) -> Result<String, String> {
        self.acted
            .lock()
            .unwrap()
            .push(format!("{} git {}", dir.display(), args.join(" ")));
        match &self.act_fails {
            Some(m) => Err(m.clone()),
            None => Ok(String::new()),
        }
    }
    fn scratch_roots(&self) -> Vec<PathBuf> {
        self.roots.clone()
    }
}

fn sess(id: &str, dir: &str, last: i64) -> Sess {
    Sess {
        id: id.into(),
        cwd: Some(dir.into()),
        repo_root: None,
        last,
        live: false,
    }
}

fn proc(pid: u32, start_s: i64, cmd: &str, cwd: &str, ports: &[u16]) -> Proc {
    Proc {
        pid,
        ppid: 1,
        start: start_s,
        command: cmd.into(),
        cwd: Some(cwd.into()),
        ports: ports.to_vec(),
    }
}

fn input(sessions: Vec<Sess>, hours: &[(&str, i64, i64)]) -> Input {
    Input {
        sessions,
        events: hours
            .iter()
            .map(|(s, h, n)| ((s.to_string(), *h), *n))
            .collect(),
        home: Some(PathBuf::from("/Users/zed")),
        ..Input::default()
    }
}

fn open_db() -> (tempfile::TempDir, Db) {
    let tmp = tempfile::tempdir().unwrap();
    let db = Db::open(&tmp.path().join("eye.db")).unwrap();
    (tmp, db)
}

fn item(key: &str, sid: &str, kind: Kind, what: &str) -> LooseEnd {
    LooseEnd {
        key: key.into(),
        session_id: sid.into(),
        kind,
        line: format!("{what} line"),
        detail: what.into(),
        since_ms: 5,
    }
}
