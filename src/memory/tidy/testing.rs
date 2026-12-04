//! A made-up memory store with a run that tidies it, for the tests of this module: Claude Code's
//! folder in a temporary home whose settings name the memory folder, the run's row, and the copy
//! `prepare` makes. The text is made up and holds [`CANARY`].

use super::{prepare, Record, KIND};
use crate::agents::{Agents, MemoryStore};
use crate::memory::testing::{write_store, World, CANARY, NOW};
use crate::night::Run;
use crate::paths::Paths;
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub struct Fx {
    pub w: World,
    pub paths: Paths,
    pub agents: Agents,
    pub run: Run,
    /// The run's copy of the memory.
    pub copy: PathBuf,
}

/// The index and files of a store of `n` project notes named `p01.md` and so on, in one section,
/// and a "who" note and a "how" note first.
pub fn notes(n: usize) -> Vec<(String, &'static str)> {
    let mut v = vec![
        ("who.md".to_string(), "user"),
        ("how.md".to_string(), "feedback"),
    ];
    v.extend((1..=n).map(|i| (format!("p{i:02}.md"), "project")));
    v
}

impl Fx {
    /// A store of `notes(n)`, prepared for a run: the copy is made, the record written.
    pub fn new(n: usize) -> Fx {
        let w = World::new();
        let list = notes(n);
        let refs: Vec<(&str, &str)> = list.iter().map(|(f, k)| (f.as_str(), *k)).collect();
        write_store(&w.mem, &[("Notes", &refs)]);
        Fx::over(w)
    }

    /// Prepare a run over the store already in `w`.
    pub fn over(w: World) -> Fx {
        let paths = Paths {
            home: w.tmp.path().join("eye"),
        };
        std::fs::create_dir_all(&paths.home).unwrap();
        let agents = Agents::from_vec(vec![Arc::new(w.agent())]);
        let mut run = Run {
            id: 1,
            kind: KIND.into(),
            agent: "claude".into(),
            folder: w.mem.to_string_lossy().into_owned(),
            prompt: "Tidy memory: Claude · memory index (global)".into(),
            status: "done".into(),
            isolation: Some("copy".into()),
            ..Run::default()
        };
        let p = prepare(&w.db, &paths, &agents, &run, NOW).unwrap();
        run.worktree = Some(p.iso.root.to_string_lossy().into_owned());
        run.base_ref = p.iso.base_ref;
        let copy = p.iso.root.join(super::COPY);
        Fx {
            w,
            paths,
            agents,
            run,
            copy,
        }
    }

    pub fn record(&self) -> Record {
        Record::load(&self.paths, self.run.id).unwrap().unwrap()
    }

    /// The store, as the agent lists it.
    pub fn store(&self) -> MemoryStore {
        self.agents[0].memory_stores().remove(0)
    }

    /// What the agent in the copy wrote, replacing a file of the copy.
    pub fn write(&self, name: &str, text: &str) {
        let p = self.copy.join(name);
        std::fs::create_dir_all(p.parent().unwrap()).unwrap();
        std::fs::write(p, text).unwrap();
    }

    pub fn read_copy(&self, name: &str) -> String {
        std::fs::read_to_string(self.copy.join(name)).unwrap()
    }

    pub fn read_live(&self, name: &str) -> String {
        std::fs::read_to_string(self.w.mem.join(name)).unwrap()
    }

    pub fn remove(&self, name: &str) {
        std::fs::remove_file(self.copy.join(name)).unwrap();
    }

    /// The folder's files and their bytes, for "identical bytes" tests.
    pub fn snapshot(dir: &Path) -> Vec<(String, Vec<u8>)> {
        let mut out = vec![];
        fn walk(d: &Path, prefix: &str, out: &mut Vec<(String, Vec<u8>)>) {
            for e in std::fs::read_dir(d).unwrap().flatten() {
                let name = format!("{prefix}{}", e.file_name().to_string_lossy());
                if e.file_type().unwrap().is_dir() {
                    walk(&e.path(), &format!("{name}/"), out);
                } else {
                    out.push((name, std::fs::read(e.path()).unwrap()));
                }
            }
        }
        walk(dir, "", &mut out);
        out.sort();
        out
    }
}

/// `text` is made-up memory text: it holds the canary.
pub fn canary(s: &str) -> bool {
    s.contains(CANARY)
}
