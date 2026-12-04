//! How big a store is: the index against its limit, the entries it lists, the files, and what a
//! tidy is for (topic files over 10 KB, index lines over 200 characters). Worked out the way the
//! health report works it out, on a folder given by path, so the folder and the copy are measured
//! alike.

use super::record::Counts;
use crate::agents::MemoryStore;
use crate::memory::{folder, index, OVERSIZED_BYTES};
use std::path::Path;

/// An index line longer than this is cut short.
pub const LONG_LINE: usize = 200;

/// Measure the store's folder as it is at `dir` (the store's own, or a copy of it).
pub fn counts(dir: &Path, store: &MemoryStore) -> Counts {
    let (files, _) = folder::read(dir, store.loaded.as_deref());
    let raw = store
        .loaded
        .as_deref()
        .and_then(|f| folder::read_text(&dir.join(f)));
    let idx = raw.as_deref().map(|t| index::parse(t, store.limit));
    let (lines, bytes) = idx.as_ref().map_or((0, 0), |i| (i.lines, i.bytes));
    let percent = store.limit.map(|l| {
        let of = |n: i64, max: i64| (n as f64 * 100.0 / max.max(1) as f64).round() as i64;
        of(lines, l.lines).max(of(bytes, l.bytes))
    });
    Counts {
        lines,
        bytes,
        line_limit: store.limit.map(|l| l.lines),
        byte_limit: store.limit.map(|l| l.bytes),
        percent,
        entries: idx.as_ref().map_or(0, |i| i.entries.len() as i64),
        files: files.len() as i64,
        oversized: if store.indexed {
            files.iter().filter(|f| f.bytes > OVERSIZED_BYTES).count() as i64
        } else {
            0
        },
        long_lines: raw.as_deref().filter(|_| store.indexed).map_or(0, |t| {
            t.lines().filter(|l| l.chars().count() > LONG_LINE).count() as i64
        }),
    }
}
