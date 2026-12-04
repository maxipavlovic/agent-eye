use super::*;
use crate::memory::folder::File;

/// A file whose words are the `words` numbers starting at `from`.
fn file(name: &str, from: u64, words: u64) -> File {
    File {
        name: name.into(),
        bytes: 0,
        changed_at: 0,
        kind: None,
        words: (from..from + words).collect(),
    }
}

/// A xorshift, so the noise is the same on every run.
struct Noise(u64);

impl Noise {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
}

#[test]
fn a_copy_with_a_few_words_changed_is_a_pair() {
    let a = file("a.md", 0, 100);
    let mut b = file("b.md", 0, 100);
    // five of 100 words replaced: 95% shared
    b.words.splice(0..5, 1000..1005);
    b.words.sort_unstable();
    let pairs = pairs(&[a, b, file("c.md", 5000, 100)]).unwrap();
    assert_eq!(pairs, [("a.md".to_string(), "b.md".to_string())]);
}

#[test]
fn files_that_share_less_than_four_fifths_are_no_pair() {
    // 70 of 100 words shared
    let pairs = pairs(&[file("a.md", 0, 100), file("b.md", 30, 100)]).unwrap();
    assert!(pairs.is_empty());
}

#[test]
fn a_short_note_inside_a_long_file_is_no_pair() {
    let pairs = pairs(&[file("long.md", 0, 400), file("short.md", 0, 100)]).unwrap();
    assert!(pairs.is_empty());
}

#[test]
fn files_with_too_few_words_are_not_compared() {
    let pairs = pairs(&[file("a.md", 0, 20), file("b.md", 0, 20)]).unwrap();
    assert!(pairs.is_empty());
}

#[test]
fn the_most_alike_pair_comes_first() {
    let mut loose = file("loose.md", 0, 100);
    loose.words.splice(0..15, 2000..2015);
    loose.words.sort_unstable();
    let pairs = pairs(&[file("a.md", 0, 100), loose, file("same.md", 0, 100)]).unwrap();
    assert_eq!(pairs[0], ("a.md".to_string(), "same.md".to_string()));
    assert_eq!(pairs.len(), 3);
}

#[test]
fn random_notes_that_share_a_vocabulary_are_never_pairs() {
    // 60 notes of 80 words each, drawn from the same 600 words: two share about 13%
    let mut noise = Noise(0x9E37_79B9_7F4A_7C15);
    let files: Vec<File> = (0..60)
        .map(|i| {
            let mut words: Vec<u64> = (0..80).map(|_| noise.next() % 600).collect();
            words.sort_unstable();
            words.dedup();
            File {
                words,
                ..file(&format!("n{i}.md"), 0, 0)
            }
        })
        .collect();
    assert!(pairs(&files).unwrap().is_empty());
}

#[test]
fn a_planted_copy_among_random_notes_is_the_only_pair() {
    let mut noise = Noise(0x2545_F491_4F6C_DD1D);
    let mut files: Vec<File> = (0..60)
        .map(|i| {
            let mut words: Vec<u64> = (0..80).map(|_| noise.next() % 600).collect();
            words.sort_unstable();
            words.dedup();
            File {
                words,
                ..file(&format!("n{i}.md"), 0, 0)
            }
        })
        .collect();
    let mut copy = files[7].clone();
    copy.name = "copy.md".into();
    copy.words.truncate(copy.words.len() - 3);
    files.push(copy);
    assert_eq!(
        pairs(&files).unwrap(),
        [("n7.md".to_string(), "copy.md".to_string())]
    );
}

#[test]
fn too_many_files_are_not_compared() {
    let many: Vec<File> = (0..=MAX_FILES)
        .map(|i| file(&format!("{i}.md"), 0, 40))
        .collect();
    assert!(pairs(&many).is_none());
}
