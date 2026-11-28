//! Which ports an eye really serves the board on. A loopback port is not per user: another account
//! can hold 7420 before the daemon starts, and a link printed for it would hand that program the
//! request line. So the process that bound a port writes it down (with its pid) and `eye board`
//! prints a link only for a port that has such a note from a process that still runs.

use crate::db::Db;
use crate::paths::Paths;
use crate::util::pid_alive;
use anyhow::Result;
use rusqlite::{Transaction, TransactionBehavior};

const PREFIX: &str = "board_serving:";

fn key(port: u16) -> String {
    format!("{PREFIX}{port}")
}

/// What a process that serves the board holds: its note goes when it does, even on a panic. A process
/// that is killed leaves the note behind; the pid check in `is_served` and the next `note` deal with it.
pub(super) struct Noted {
    paths: Paths,
    port: u16,
}

impl Noted {
    /// Write that this process serves the board on `port`, and forget the notes of processes that are gone.
    /// A failure is logged, not fatal: the board works, but `eye board` will not print a link for it.
    pub(super) fn new(paths: &Paths, port: u16) -> Noted {
        if let Err(e) = write(paths, port) {
            crate::daemon::log(paths, &format!("cannot note the board's port: {e:#}"));
        }
        Noted {
            paths: paths.clone(),
            port,
        }
    }
}

impl Drop for Noted {
    fn drop(&mut self) {
        let _ = forget(&self.paths, self.port);
    }
}

fn write(paths: &Paths, port: u16) -> Result<()> {
    let db = Db::open(&paths.db_path())?;
    let tx = Transaction::new_unchecked(&db.conn, TransactionBehavior::Immediate)?;
    let mut stale = Vec::new();
    {
        let mut q = db
            .conn
            .prepare("SELECT key, value FROM meta WHERE key GLOB 'board_serving:*'")?;
        let rows = q.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
        for row in rows {
            let (k, v) = row?;
            if !v.parse::<i64>().is_ok_and(pid_alive) {
                stale.push(k);
            }
        }
    }
    for k in stale {
        db.conn.execute("DELETE FROM meta WHERE key=?1", [k])?;
    }
    db.meta_set(&key(port), &std::process::id().to_string())?;
    tx.commit()?;
    Ok(())
}

/// Take the note away, if it is still this process's.
fn forget(paths: &Paths, port: u16) -> Result<()> {
    let db = Db::open(&paths.db_path())?;
    db.conn.execute(
        "DELETE FROM meta WHERE key=?1 AND value=?2",
        rusqlite::params![key(port), std::process::id().to_string()],
    )?;
    Ok(())
}

/// Does an eye that still runs serve the board on `port`?
pub fn is_served(paths: &Paths, port: u16) -> bool {
    Db::open(&paths.db_path())
        .and_then(|db| db.meta_get(&key(port)))
        .ok()
        .flatten()
        .and_then(|pid| pid.parse::<i64>().ok())
        .is_some_and(pid_alive)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn home() -> (tempfile::TempDir, Paths) {
        let tmp = tempfile::tempdir().unwrap();
        let paths = Paths {
            home: tmp.path().join("h"),
        };
        paths.ensure_home().unwrap();
        (tmp, paths)
    }

    #[test]
    fn a_port_is_served_from_the_note_until_the_process_lets_go() {
        let (_t, paths) = home();
        assert!(!is_served(&paths, 7420));
        let noted = Noted::new(&paths, 7420);
        assert!(is_served(&paths, 7420));
        assert!(!is_served(&paths, 7421), "another port is not served");
        drop(noted);
        assert!(!is_served(&paths, 7420));
    }

    #[test]
    fn a_note_of_a_process_that_is_gone_serves_nothing_and_is_dropped_by_the_next() {
        let (_t, paths) = home();
        let db = Db::open(&paths.db_path()).unwrap();
        // the pid of a child that has ended
        let mut child = std::process::Command::new("true").spawn().unwrap();
        let gone = i64::from(child.id());
        child.wait().unwrap();
        db.meta_set(&key(7420), &gone.to_string()).unwrap();
        db.meta_set(&key(7421), "not a pid").unwrap();
        assert!(!is_served(&paths, 7420));
        let _noted = Noted::new(&paths, 7422);
        assert_eq!(db.meta_get(&key(7420)).unwrap(), None);
        assert_eq!(db.meta_get(&key(7421)).unwrap(), None);
        assert!(is_served(&paths, 7422));
    }

    #[test]
    fn two_servers_on_two_ports_are_both_served() {
        let (_t, paths) = home();
        let _a = Noted::new(&paths, 7420);
        let _b = Noted::new(&paths, 7499);
        assert!(is_served(&paths, 7420) && is_served(&paths, 7499));
    }

    #[test]
    fn a_process_does_not_take_away_a_note_that_is_another_ones() {
        let (_t, paths) = home();
        let db = Db::open(&paths.db_path()).unwrap();
        // this process noted the port, then a newer server (here: pid 1) took the port over
        let noted = Noted::new(&paths, 7420);
        db.meta_set(&key(7420), "1").unwrap();
        drop(noted);
        assert_eq!(db.meta_get(&key(7420)).unwrap().as_deref(), Some("1"));
    }
}
