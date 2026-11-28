use super::*;

#[test]
fn the_snapshot_is_taken_before_any_file_is_copied_and_equal_files_are_not_copied() {
    let t = tempfile::tempdir().unwrap();
    let (a, b) = (Local::new(t.path(), "a"), Local::new(t.path(), "b"));
    a.session(S1, "alpha", 10);
    b.session(S2, "beta", 11);
    let (da, _db) = (a.scan(), b.scan());
    let pack_file = t.path().join("p.eyepack");
    export_to(&a, &da, &pack_file);

    // the archive folder cannot be made (a file is in the way): the copy fails, the snapshot exists
    std::fs::write(b.paths.home.join("archive"), "in the way").unwrap();
    let plan = import_in(&b, &pack_file);
    assert!(plan.files_copy > 0);
    assert!(pack::apply(&opts(&b.paths), &b.cfg, plan).is_err());
    let snaps = backup::list(&backup::dir(&b.paths));
    assert!(
        snaps.iter().any(|s| s.reason == Reason::PreImport),
        "no pre-import snapshot after a failed copy"
    );
    std::fs::remove_file(b.paths.home.join("archive")).unwrap();

    // a copy that is older but holds the same bytes is not copied again
    let c = Local::new(t.path(), "c");
    c.session(S3, "gamma", 12);
    let _dc = c.scan();
    let plan = import_in(&c, &pack_file);
    let n = plan.files_copy;
    assert!(n > 0);
    pack::apply(&opts(&c.paths), &c.cfg, plan).unwrap();
    for e in walk(&c.paths.home.join("archive")) {
        let old = std::time::UNIX_EPOCH + std::time::Duration::from_secs(1000);
        std::fs::File::options()
            .write(true)
            .open(&e)
            .unwrap()
            .set_modified(old)
            .unwrap();
    }
    let again = import_in(&c, &pack_file);
    assert_eq!(again.files_copy, 0, "equal bytes need no copy");
    assert_eq!(again.files_have, n);
}

fn walk(dir: &Path) -> Vec<PathBuf> {
    let mut v = vec![];
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let p = e.path();
        if p.is_dir() {
            v.extend(walk(&p));
        } else {
            v.push(p);
        }
    }
    v
}
