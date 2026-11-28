use super::*;
use crate::agents::claude::Claude;
use std::sync::Arc;

mod binary;
mod doctor;
mod service;
mod settings;

const MANAGERS: [Manager; 2] = [Manager::Launchd, Manager::Systemd];

/// The text of the daemon's row.
fn daemon(r: &Report) -> &str {
    &r.row("daemon").expect("a daemon row").text
}

fn opts_for(t: &Path, manager: Manager) -> Opts {
    Opts {
        eye_home: t.join("home"),
        bin_dir: t.join("bin"),
        package: None,
        old_bin_dir: None,
        manager,
        service_dir: t.join("agents"),
        exe: std::env::current_exe().unwrap(),
        dry_run: false,
        no_service: true,
        purge: false,
        board: false,
        programs: None,
        timing: Timing::REAL,
    }
}

/// Options for the service manager of this OS.
fn opts(t: &Path) -> Opts {
    opts_for(t, Manager::current())
}

/// Claude Code under `t/claude`, which exists.
fn claude(t: &Path) -> (Agents, PathBuf) {
    let dir = t.join("claude");
    std::fs::create_dir_all(&dir).unwrap();
    (
        Agents::from_vec(vec![Arc::new(Claude::new(dir.clone()))]),
        dir.join("settings.json"),
    )
}
