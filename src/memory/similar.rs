//! Files that say nearly the same, found by the words they share and nothing else: no model is
//! asked, and nothing leaves the machine. Two files are a pair when at least 80% of the distinct
//! words of the one that has more are in the other too, which is what a copied file with a few
//! lines changed looks like and what two notes on one subject do not. A short note that sits inside
//! a long file is no pair.

use super::folder::File;

/// The part of its words two files must share to be a pair.
pub const SHARED: f64 = 0.8;
/// A file with fewer distinct words than this is too short to compare.
const MIN_WORDS: usize = 30;
/// The most files compared, so the work stays small (pairs grow with the square).
const MAX_FILES: usize = 600;

/// How many words two sorted lists have in common.
fn common(a: &[u64], b: &[u64]) -> usize {
    let (mut i, mut j, mut n) = (0, 0, 0);
    while i < a.len() && j < b.len() {
        match a[i].cmp(&b[j]) {
            std::cmp::Ordering::Less => i += 1,
            std::cmp::Ordering::Greater => j += 1,
            std::cmp::Ordering::Equal => {
                n += 1;
                i += 1;
                j += 1;
            }
        }
    }
    n
}

/// The pairs of files that share their words, most alike first. Each pair is in file order.
/// None when there are too many files to compare.
pub fn pairs(files: &[File]) -> Option<Vec<(String, String)>> {
    if files.len() > MAX_FILES {
        return None;
    }
    let mut found: Vec<(f64, usize, usize)> = vec![];
    for (i, a) in files.iter().enumerate() {
        if a.words.len() < MIN_WORDS {
            continue;
        }
        for (j, b) in files.iter().enumerate().skip(i + 1) {
            if b.words.len() < MIN_WORDS {
                continue;
            }
            let shared = common(&a.words, &b.words) as f64;
            let alike = shared / a.words.len().max(b.words.len()) as f64;
            if alike >= SHARED {
                found.push((alike, i, j));
            }
        }
    }
    found.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)).then(a.2.cmp(&b.2)));
    Some(
        found
            .into_iter()
            .map(|(_, i, j)| (files[i].name.clone(), files[j].name.clone()))
            .collect(),
    )
}

#[cfg(test)]
mod tests;
