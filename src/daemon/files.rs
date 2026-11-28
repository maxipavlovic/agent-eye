//! The daemon's two files in the eye home: the process lock and the log.

use crate::paths::Paths;
use anyhow::{Context, Result};
use std::io::{Read, Seek, SeekFrom, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::os::unix::io::AsRawFd;

const LOG_MAX: u64 = 10 << 20;

/// Holds `daemon.lock` (flock) for the life of the process.
pub struct Lock {
    _file: std::fs::File,
}

impl Lock {
    /// Take the lock, or fail when another daemon holds it.
    pub fn acquire(paths: &Paths) -> Result<Lock> {
        let p = paths.home.join("daemon.lock");
        let mut f = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .mode(0o600)
            .open(&p)
            .with_context(|| format!("opening {}", p.display()))?;
        // SAFETY: flock on a file descriptor we own.
        let r = unsafe { libc::flock(f.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) };
        if r != 0 {
            let mut other = String::new();
            let _ = f.read_to_string(&mut other);
            anyhow::bail!("the daemon is already running (pid {})", other.trim());
        }
        f.set_len(0)?;
        f.seek(SeekFrom::Start(0))?;
        write!(f, "{}", std::process::id())?;
        Ok(Lock { _file: f })
    }
}

/// Is a daemon holding the lock? Reads the pid and checks it is alive.
pub fn running_pid(paths: &Paths) -> Option<i64> {
    let txt = std::fs::read_to_string(paths.home.join("daemon.lock")).ok()?;
    let pid: i64 = txt.trim().parse().ok()?;
    crate::util::pid_alive(pid).then_some(pid)
}

/// Append a line to `logs/daemon.log` (rotated at 10 MB).
pub fn log(paths: &Paths, msg: &str) {
    let dir = paths.home.join("logs");
    let _ = std::fs::create_dir_all(&dir);
    let p = dir.join("daemon.log");
    if std::fs::metadata(&p).is_ok_and(|m| m.len() > LOG_MAX) {
        let _ = std::fs::rename(&p, dir.join("daemon.log.1"));
    }
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .mode(0o600)
        .open(&p)
    {
        let _ = writeln!(
            f,
            "{} {}",
            jiff::ZonedDateTime::now().strftime("%Y-%m-%d %H:%M:%S"),
            msg
        );
    }
}
