//! One pass at a time on a home. Two passes at once (the night's and `eye decisions --read`, or two
//! of the latter) would read the same session twice, and each would store items found from what was
//! kept before the other's read.

use crate::paths::Paths;
use anyhow::{bail, Context, Result};
use std::fs::{File, OpenOptions, TryLockError};
use std::os::unix::fs::OpenOptionsExt;
use std::time::{Duration, Instant};

/// The file in eye's home that a running pass holds a lock on (`flock`). The system lets go of it
/// when the pass ends, however it ends.
const FILE: &str = "decisions.lock";

/// How long a pass waits for the lock before it says another pass has it. A program eye started
/// while a pass held the lock shares it until the program begins (between fork and exec), so a
/// lock a pass let go of a moment ago can still look held.
const WAIT: Duration = Duration::from_secs(2);

/// Take the turn to run a pass, and keep it until the returned file is dropped. Fails within
/// [`WAIT`], with what to do, when another pass has it.
pub(super) fn take(paths: &Paths) -> Result<File> {
    take_within(paths, WAIT)
}

fn take_within(paths: &Paths, wait: Duration) -> Result<File> {
    let path = paths.home.join(FILE);
    let file = OpenOptions::new()
        .create(true)
        .append(true)
        .mode(0o600)
        .open(&path)
        .with_context(|| format!("opening {}", path.display()))?;
    let since = Instant::now();
    loop {
        match file.try_lock() {
            Ok(()) => return Ok(file),
            Err(TryLockError::WouldBlock) if since.elapsed() < wait => {
                std::thread::sleep(Duration::from_millis(25));
            }
            Err(TryLockError::WouldBlock) => bail!(
                "another read of sessions for decisions is running (the night's, or `eye decisions --read`): it would read the same sessions, so this one did not start; try again when it ends"
            ),
            Err(TryLockError::Error(e)) => {
                return Err(e).with_context(|| format!("locking {}", path.display()))
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_lock_let_go_of_within_the_wait_is_taken_and_one_held_longer_is_refused() {
        let tmp = tempfile::tempdir().unwrap();
        let paths = Paths {
            home: tmp.path().to_path_buf(),
        };
        // what a program being started holds for a moment, a copy of the lock
        let held = take_within(&paths, Duration::ZERO).unwrap();
        let since = Instant::now();
        std::thread::scope(|scope| {
            scope.spawn(move || {
                std::thread::sleep(Duration::from_millis(200));
                drop(held);
            });
            take_within(&paths, Duration::from_secs(5)).expect("taken once it was let go");
        });
        assert!(since.elapsed() >= Duration::from_millis(200));
        let _held = take_within(&paths, Duration::ZERO).unwrap();
        let since = Instant::now();
        let refused = take_within(&paths, Duration::from_millis(100)).unwrap_err();
        assert!(since.elapsed() >= Duration::from_millis(100));
        assert!(format!("{refused:#}").contains("another read of sessions"));
    }
}
