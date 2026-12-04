//! Memory health: how full an agent's memory is against what it reads, which entries a cut would
//! drop, which files nobody opens, which have gone stale, which are too big and which say the same.
//!
//! Adapters say where an agent keeps its memory and what it loads of it (`Agent::memory_stores`),
//! and which files a transcript opened (`Agent::memory_opens`). Everything else is worked out
//! here, from the folder and the transcripts as they are now.
//!
//! **No memory text leaves this module.** Files are read to measure them (lines, bytes, the
//! links of the index, the `type` and `modified` of the frontmatter, the words for the duplicate
//! check) and what they say is never kept, logged, stored or sent: reports hold names, counts and
//! sentences the server writes. A folder's path is never stored either.
//!
//! The numbers that are fixed, and why:
//! - the window of use and of staleness is 30 days, the same as every other window in the CARRIED
//!   table;
//! - a topic file is oversized past 10 KB (about 2,500 tokens each time an agent opens it);
//! - a store is near its limit from 80% of either limit (the agent's own reminder to compact was
//!   seen from 81%);
//! - two files are duplicates when they share at least 80% of their distinct words.

pub mod carried;
mod folder;
mod health;
mod index;
pub mod opens;
mod report;
mod similar;
mod text;
pub mod tidy;
mod trend;

pub use health::{Health, Loaded};
pub use report::{build, refresh_all, Options, Report};

/// Days of transcripts a "never opened" and a "stale" stand on.
pub const WINDOW_DAYS: i64 = 30;
/// A topic file larger than this is oversized.
pub const OVERSIZED_BYTES: i64 = 10 * 1024;
/// How full a store is when the report calls it near its limit, in percent.
pub const NEAR_PERCENT: i64 = 80;
/// Days of readings the growth is worked out from, and the least that must be there.
pub const TREND_DAYS: i64 = 14;
pub const TREND_MIN_DAYS: usize = 7;

#[cfg(test)]
pub(crate) mod testing;
