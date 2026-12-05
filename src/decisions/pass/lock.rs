//! One pass at a time on a home. Two passes at once (the night's and `eye decisions --read`, or two
//! of the latter) would read the same session twice, and each would store items found from what was
//! kept before the other's read.

use crate::paths::Paths;
use anyhow::{bail, Context, Result};
use std::fs::{File, OpenOptions, TryLockError};
use std::os::unix::fs::OpenOptionsExt;

/// The file in eye's home that a running pass holds a lock on (`flock`). The system lets go of it
/// when the pass ends, however it ends.
const FILE: &str = "decisions.lock";

/// Take the turn to run a pass, and keep it until the returned file is dropped. Fails at once,
/// with what to do, when another pass has it.
pub(super) fn take(paths: &Paths) -> Result<File> {
    let path = paths.home.join(FILE);
    let file = OpenOptions::new()
        .create(true)
        .append(true)
        .mode(0o600)
        .open(&path)
        .with_context(|| format!("opening {}", path.display()))?;
    match file.try_lock() {
        Ok(()) => Ok(file),
        Err(TryLockError::WouldBlock) => bail!(
            "another read of sessions for decisions is running (the night's, or `eye decisions --read`): it would read the same sessions, so this one did not start; try again when it ends"
        ),
        Err(TryLockError::Error(e)) => {
            Err(e).with_context(|| format!("locking {}", path.display()))
        }
    }
}
