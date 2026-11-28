use super::*;
use crate::pack::{Counts, Live};
use std::collections::BTreeMap;

fn manifest() -> Manifest {
    Manifest {
        format: 1,
        eye_version: "0".into(),
        schema: 1,
        created_at: 0,
        host: "h".into(),
        home: "/Users/max".into(),
        eye_home: "/tmp/elsewhere/eye".into(),
        user: "max".into(),
        counts: Counts::default(),
        live: Vec::<Live>::new(),
        files: BTreeMap::new(),
    }
}

#[test]
fn archive_files_land_in_this_archive_with_the_project_folder_renamed() {
    let r = Remap::new(
        "/Users/max",
        "/home/max",
        "/tmp/elsewhere/eye",
        "/home/max/.agent-eye",
    );
    let p = |n: &str| archive_rel(n, &r).unwrap().to_string_lossy().into_owned();
    assert_eq!(
        p("archive/-Users-max-code/a.jsonl.zst"),
        "-home-max-code/a.jsonl.zst"
    );
    assert_eq!(p("archive/@codex/2026/11/a.zst"), "@codex/2026/11/a.zst");
    assert_eq!(
        p("live/claude/-Users-max-x/a.jsonl.zst"),
        "-home-max-x/a.jsonl.zst"
    );
    assert_eq!(p("live/codex/2026-11/a.zst"), "@codex/2026-11/a.zst");
    assert!(archive_rel("eye.db", &r).is_none());
    // a stored archive path is found whichever eye home it names, the old `.claude-eye` too
    let root = Path::new("/home/max/.agent-eye");
    for old in [
        "/tmp/elsewhere/eye/archive/-Users-max-code/a.jsonl.zst",
        "/Users/max/.agent-eye/archive/-Users-max-code/a.jsonl.zst",
        "/Users/max/.claude-eye/archive/-Users-max-code/a.jsonl.zst",
    ] {
        assert_eq!(
            archive_path_here(old, &manifest(), root, &r).as_deref(),
            Some("/home/max/.agent-eye/archive/-home-max-code/a.jsonl.zst"),
            "{old}"
        );
    }
    assert_eq!(
        archive_path_here("/elsewhere/a.zst", &manifest(), root, &r),
        None
    );
}

#[test]
fn a_file_is_put_through_a_temp_file_of_this_process_and_not_the_archives() {
    let t = tempfile::tempdir().unwrap();
    let (src, dest) = (t.path().join("src"), t.path().join("archive/a.jsonl.zst"));
    std::fs::write(&src, "from the pack").unwrap();
    // the daemon's copy of the same session, half written
    std::fs::create_dir_all(dest.parent().unwrap()).unwrap();
    let theirs = t.path().join("archive/a.jsonl.zst.tmp");
    std::fs::write(&theirs, "half").unwrap();
    put(&src, &dest, 1_700_000_000).unwrap();
    assert_eq!(std::fs::read_to_string(&dest).unwrap(), "from the pack");
    assert_eq!(std::fs::read_to_string(&theirs).unwrap(), "half");
    let left: Vec<_> = std::fs::read_dir(dest.parent().unwrap())
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(left.len(), 2, "no temp file of ours is left: {left:?}");
}

#[test]
fn a_transcript_s_folder_is_renamed_with_the_project() {
    let r = Remap::new("/Users/max", "/home/max", "", "");
    assert_eq!(
        in_project_dir(
            "/home/max/.claude/projects/-Users-max-code/a.jsonl",
            Some("-Users-max-code"),
            &r
        ),
        "/home/max/.claude/projects/-home-max-code/a.jsonl"
    );
    assert_eq!(in_project_dir("/x/y/a.jsonl", None, &r), "/x/y/a.jsonl");
}
