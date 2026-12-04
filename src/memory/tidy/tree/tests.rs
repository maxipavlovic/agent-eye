use super::*;

fn write(dir: &Path, name: &str, text: &str) {
    let p = dir.join(name);
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(p, text).unwrap();
}

#[test]
fn a_folder_is_read_file_by_file_at_any_depth() {
    let t = tempfile::tempdir().unwrap();
    write(t.path(), "a.md", "one");
    write(t.path(), "sub/deep/b.md", "two");
    let tree = scan(t.path()).unwrap();
    assert_eq!(
        tree.files.keys().collect::<Vec<_>>(),
        ["a.md", "sub/deep/b.md"]
    );
    assert_eq!(tree.files["a.md"].bytes, 3);
}

#[test]
fn hidden_files_and_links_are_outside_the_scope() {
    let t = tempfile::tempdir().unwrap();
    write(t.path(), "a.md", "one");
    write(t.path(), ".git/config", "x");
    write(t.path(), ".DS_Store", "x");
    write(t.path(), "sub/.hidden.md", "x");
    let outside = tempfile::tempdir().unwrap();
    write(outside.path(), "secret.md", "x");
    std::os::unix::fs::symlink(outside.path().join("secret.md"), t.path().join("link.md")).unwrap();
    std::os::unix::fs::symlink(outside.path(), t.path().join("linked-dir")).unwrap();
    assert_eq!(
        scan(t.path()).unwrap().files.keys().collect::<Vec<_>>(),
        ["a.md"]
    );
}

#[test]
fn the_hash_follows_names_and_bytes_and_nothing_else() {
    let t = tempfile::tempdir().unwrap();
    write(t.path(), "a.md", "one");
    let h = scan(t.path()).unwrap().hash();
    assert_eq!(scan(t.path()).unwrap().hash(), h);
    write(t.path(), "a.md", "two");
    let h2 = scan(t.path()).unwrap().hash();
    assert_ne!(h, h2);
    write(t.path(), "a.md", "one");
    // the same bytes under another name are another folder
    std::fs::rename(t.path().join("a.md"), t.path().join("b.md")).unwrap();
    assert_ne!(scan(t.path()).unwrap().hash(), h);
}

#[test]
fn what_differs_is_named_in_both_directions() {
    let (a, b) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    write(a.path(), "same.md", "x");
    write(b.path(), "same.md", "x");
    write(a.path(), "changed.md", "1");
    write(b.path(), "changed.md", "2");
    write(a.path(), "gone.md", "x");
    write(b.path(), "new.md", "x");
    let d = scan(a.path()).unwrap().differs(&scan(b.path()).unwrap());
    assert_eq!(d, ["changed.md", "gone.md", "new.md"]);
}

#[test]
fn a_copy_keeps_the_bytes_the_mode_and_the_time() {
    let (a, b) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    write(a.path(), "x/a.md", "one");
    let src = a.path().join("x/a.md");
    std::fs::set_permissions(&src, std::os::unix::fs::PermissionsExt::from_mode(0o640)).unwrap();
    let old = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_000);
    std::fs::File::options()
        .write(true)
        .open(&src)
        .unwrap()
        .set_modified(old)
        .unwrap();
    let tree = scan(a.path()).unwrap();
    copy_files(a.path(), b.path(), &tree).unwrap();
    let md = std::fs::metadata(b.path().join("x/a.md")).unwrap();
    assert_eq!(std::fs::read(b.path().join("x/a.md")).unwrap(), b"one");
    assert_eq!(
        std::os::unix::fs::PermissionsExt::mode(&md.permissions()) & 0o777,
        0o640
    );
    assert_eq!(md.modified().unwrap(), old);
    assert_eq!(scan(b.path()).unwrap(), tree);
}

#[test]
fn a_file_over_16_mb_is_not_a_memory_store() {
    let t = tempfile::tempdir().unwrap();
    let f = std::fs::File::create(t.path().join("big.md")).unwrap();
    f.set_len(MAX_FILE + 1).unwrap();
    let e = scan(t.path()).unwrap_err().to_string();
    assert!(e.contains("over 16 MB"), "{e}");
}

#[test]
fn a_name_that_climbs_out_is_refused() {
    let t = tempfile::tempdir().unwrap();
    assert!(below(t.path(), "a/b.md").is_ok());
    for bad in ["../x.md", "a/../../x", "/etc/passwd", "a//b", "", "a\\b"] {
        assert!(below(t.path(), bad).is_err(), "{bad}");
    }
}
