use super::*;
use crate::memory::testing::{topic, touch, CANARY};

fn write(dir: &Path, name: &str, text: &str) {
    let p = dir.join(name);
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, text).unwrap();
}

#[test]
fn the_type_and_modified_under_metadata_are_read() {
    let text = topic("feedback", Some("2026-11-20T10:00:00Z"), "w", 3);
    let (kind, modified, body) = front_matter(&text);
    assert_eq!(kind.as_deref(), Some("feedback"));
    assert_eq!(modified, iso_to_ms("2026-11-20T10:00:00Z"));
    assert!(body.contains(CANARY) && !body.contains("node_type"));
}

#[test]
fn a_type_at_the_top_of_the_front_matter_is_read_too() {
    let text = "---\nname: a\ntype: reference\nmodified: 2026-11-02\n---\nbody words here\n";
    let (kind, modified, body) = front_matter(text);
    assert_eq!(kind.as_deref(), Some("reference"));
    assert_eq!(modified, iso_to_ms("2026-11-02T00:00:00Z"));
    assert_eq!(body, "body words here\n");
}

#[test]
fn node_type_is_not_the_type() {
    let (kind, _, _) = front_matter("---\nmetadata:\n  node_type: memory\n---\n");
    assert_eq!(kind, None);
}

#[test]
fn a_file_with_no_front_matter_is_all_body() {
    let (kind, modified, body) = front_matter("just words\n");
    assert_eq!((kind, modified, body), (None, None, "just words\n"));
}

#[test]
fn a_file_changes_when_the_front_matter_says_so_later_than_the_file_system() {
    let t = tempfile::tempdir().unwrap();
    write(
        t.path(),
        "a.md",
        &topic("project", Some("2026-11-20T10:00:00Z"), "a", 5),
    );
    write(
        t.path(),
        "b.md",
        &topic("project", Some("2026-11-20T10:00:00Z"), "b", 5),
    );
    write(t.path(), "c.md", &topic("project", None, "c", 5));
    let old = iso_to_ms("2026-01-01T00:00:00Z").unwrap();
    for f in ["a.md", "b.md", "c.md"] {
        touch(&t.path().join(f), old);
    }
    // b was copied later: the file system says so, and wins
    let later = iso_to_ms("2026-12-01T00:00:00Z").unwrap();
    touch(&t.path().join("b.md"), later);
    let (files, complete) = read(t.path(), None);
    assert!(complete);
    let at = |n: &str| files.iter().find(|f| f.name == n).unwrap().changed_at;
    assert_eq!(at("a.md"), iso_to_ms("2026-11-20T10:00:00Z").unwrap());
    assert_eq!(at("b.md"), later);
    assert_eq!(at("c.md"), old);
}

#[test]
fn only_markdown_files_of_the_folder_are_read_and_the_loaded_file_is_left_out() {
    let t = tempfile::tempdir().unwrap();
    write(t.path(), "MEMORY.md", "- [A](a.md)\n");
    write(t.path(), "a.md", &topic("user", None, "a", 5));
    write(t.path(), "notes.txt", "not markdown");
    write(t.path(), ".hidden.md", "hidden");
    write(t.path(), "sub/deep.md", &topic("project", None, "d", 5));
    write(t.path(), ".git/x.md", "inside a hidden folder");
    let (files, _) = read(t.path(), Some("MEMORY.md"));
    let names: Vec<&str> = files.iter().map(|f| f.name.as_str()).collect();
    assert_eq!(names, ["a.md", "sub/deep.md"]);
}

#[test]
fn a_link_is_not_followed() {
    let t = tempfile::tempdir().unwrap();
    let outside = tempfile::tempdir().unwrap();
    write(outside.path(), "secret.md", "outside the store");
    write(t.path(), "a.md", &topic("user", None, "a", 5));
    std::os::unix::fs::symlink(outside.path().join("secret.md"), t.path().join("link.md")).unwrap();
    std::os::unix::fs::symlink(outside.path(), t.path().join("dir")).unwrap();
    let (files, _) = read(t.path(), None);
    assert_eq!(files.len(), 1);
}

#[test]
fn the_words_are_the_distinct_words_of_the_body_and_not_of_the_front_matter() {
    let t = tempfile::tempdir().unwrap();
    write(
        t.path(),
        "a.md",
        "---\nname: onlyfront\n---\nAlpha alpha BETA go to\n",
    );
    let (files, _) = read(t.path(), None);
    // `alpha` and `beta`: lower-cased, once each; `go` and `to` are too short
    assert_eq!(files[0].words.len(), 2);
}

#[test]
fn a_missing_folder_has_no_files() {
    let (files, complete) = read(Path::new("/nonexistent-memory-folder"), None);
    assert!(files.is_empty() && complete);
}

#[test]
fn a_file_far_larger_than_a_note_is_read_only_up_to_a_limit_and_its_size_is_still_its_own() {
    let t = tempfile::tempdir().unwrap();
    let big = (MAX_READ + 1_000_000) as usize;
    write(t.path(), "big.md", &"word ".repeat(big / 5));
    let text = read_text(&t.path().join("big.md")).unwrap();
    assert_eq!(text.len() as u64, MAX_READ);
    let (files, _) = read(t.path(), None);
    assert!(files[0].bytes as u64 > MAX_READ);
}
