use super::*;

#[test]
fn a_pack_moves_everything_to_an_empty_home_with_another_path() {
    let t = tempfile::tempdir().unwrap();
    let a = home_a(t.path());
    let out = t.path().join("out");
    std::fs::create_dir_all(&out).unwrap();
    let said = a.ok(&["export", "--to", &out.to_string_lossy()]);
    assert!(
        said.contains("2 sessions") && said.contains("1 ideas"),
        "{said}"
    );
    assert!(said.contains("1 transcripts copied"), "{said}");
    let pack_file = find_pack(&out);
    let name = pack_file
        .file_name()
        .unwrap()
        .to_string_lossy()
        .into_owned();
    assert!(
        name.starts_with("agent-eye-") && name.ends_with(".eyepack"),
        "{name}"
    );
    use std::os::unix::fs::PermissionsExt;
    assert_eq!(
        std::fs::metadata(&pack_file).unwrap().permissions().mode() & 0o777,
        0o600
    );

    let b = Home::new(t.path(), "b/home/max");
    std::fs::create_dir_all(b.eye_home()).unwrap();
    let plan = b.ok(&["import", &pack_file.to_string_lossy(), "--dry-run"]);
    assert!(plan.contains("/Users/max") && plan.contains("->"), "{plan}");
    assert!(
        plan.contains("2 sessions") && plan.contains("do not exist"),
        "{plan}"
    );
    assert!(plan.contains("dry run"), "{plan}");
    // a dry run changed nothing
    assert_eq!(session_ids(&b).len(), 0);
    assert!(backup::list(&backup::dir(&Paths { home: b.eye_home() })).is_empty());
    assert!(!b.eye_home().join("archive").exists());

    let done = b.ok(&["import", &pack_file.to_string_lossy(), "--yes"]);
    assert!(
        done.contains("2 new and 0 updated sessions, 1 ideas"),
        "{done}"
    );

    // same sessions, same searches, paths remapped
    assert_eq!(session_ids(&a), session_ids(&b));
    assert_eq!(session_ids(&b).len(), 2);
    let ids = |v: &serde_json::Value| {
        let mut x: Vec<String> = v
            .as_array()
            .unwrap()
            .iter()
            .map(|s| s["id"].as_str().unwrap().to_string())
            .collect();
        x.sort();
        x
    };
    let fa = json(&a, &["find", "second", "--json"]);
    let fb = json(&b, &["find", "second", "--json"]);
    assert_eq!(ids(&fa), ids(&fb));
    assert_eq!(ids(&fb), vec![S2.to_string()]);
    let dbb = Db::open(&b.eye_home().join("eye.db")).unwrap();
    for s in dbb.all_sessions().unwrap() {
        assert_eq!(s.cwd.as_deref(), Some(b.code().to_str().unwrap()));
    }
    drop(dbb);
    let ideas = json(&b, &["idea", "ls", "--json"]);
    assert_eq!(ideas.as_array().unwrap().len(), 1);
    assert_eq!(
        ideas[0]["folder"].as_str().unwrap(),
        b.code().to_string_lossy()
    );

    // resume would put each transcript back in the remapped Claude project folder
    let db = Db::open(&b.eye_home().join("eye.db")).unwrap();
    for id in [S1, S2] {
        let s = db.session_by_id(id).unwrap().unwrap();
        let want = b
            .home
            .join(".claude/projects")
            .join(enc(&b.code()))
            .join(format!("{id}.jsonl"));
        assert_eq!(s.transcript_path.as_deref(), Some(want.to_str().unwrap()));
        assert_eq!(s.project_dir.as_deref(), Some(enc(&b.code()).as_str()));
        let copy = s.archive_path.clone().unwrap();
        assert!(
            Path::new(&copy).starts_with(b.eye_home().join("archive")),
            "{copy}"
        );
        assert!(Path::new(&copy).exists(), "{copy}");
        assert_eq!(s.transcript_state.as_deref(), Some("archived"));
        assert!(!want.exists());
        b.ok(&["restore", id]);
        assert!(want.exists());
        assert_eq!(
            std::fs::read(&want).unwrap(),
            std::fs::read(
                a.home
                    .join(".claude/projects")
                    .join(enc(&a.code()))
                    .join(format!("{id}.jsonl"))
            )
            .unwrap()
        );
    }
    drop(db);
    // even a fresh home keeps a snapshot of what it had (an empty database) before the import
    assert!(b.ok(&["backup", "ls"]).contains("pre-import"));
    // the board's token never travels
    assert!(!b.eye_home().join("board.token").exists());
}

/// A pack is a file somebody else made: its database can name any path. A session pointed at a
/// file of the person importing (a canary here, a config with secrets in real life) must not show
/// that file's text, and a copy "in the archive" must be one.
#[test]
fn a_pack_cannot_point_a_session_at_a_file_that_is_not_the_agents_or_the_archives() {
    const CANARY: &str = "CANARY-text-of-another-file";
    let t = tempfile::tempdir().unwrap();
    let a = home_a(t.path());
    // outside both homes, so no path rewriting moves it; a transcript-shaped file. It is made
    // after the export: the other machine never had it, only this one does.
    let canary = t.path().join("canary.jsonl");
    let sneaky = format!("{}/archive/../../canary.jsonl", a.eye_home().display());
    {
        let db = Db::open(&a.eye_home().join("eye.db")).unwrap();
        let c = canary.to_string_lossy();
        // S1: a copy outside the archive; S2: a copy that only looks as if it is inside, and a
        // project folder that climbs out of the archive; both transcripts are somebody else's file
        for (id, copy, project) in [
            (S1, c.as_ref(), "-tmp-demo"),
            (S2, sneaky.as_str(), "../../outside"),
        ] {
            db.conn
                .execute(
                    "UPDATE session SET transcript_path=?2, archive_path=?3, project_dir=?4 WHERE id=?1",
                    rusqlite::params![id, c, copy, project],
                )
                .unwrap();
        }
    }
    let out = t.path().join("out");
    std::fs::create_dir_all(&out).unwrap();
    a.ok(&["export", "--to", &out.to_string_lossy()]);
    std::fs::write(&canary, transcript(S1, "/x", CANARY, 9)).unwrap();
    let b = Home::new(t.path(), "b/home/max");
    std::fs::create_dir_all(b.eye_home()).unwrap();
    b.ok(&["import", &find_pack(&out).to_string_lossy(), "--yes"]);

    let db = Db::open(&b.eye_home().join("eye.db")).unwrap();
    for id in [S1, S2] {
        let s = db.session_by_id(id).unwrap().unwrap();
        assert_eq!(s.transcript_path, None, "{id}");
        assert!(
            s.archive_path.as_deref().is_none_or(|p| {
                agent_eye::agents::is_inside(&b.eye_home().join("archive"), Path::new(p))
            }),
            "{id}: {:?}",
            s.archive_path
        );
        assert_ne!(s.transcript_state.as_deref(), Some("present"), "{id}");
        assert!(
            s.project_dir.as_deref().is_none_or(|p| !p.contains("..")),
            "{id}: {:?}",
            s.project_dir
        );
        let shown = text(&b.eye(&["show", id, "--conversation"]));
        assert!(!shown.contains(CANARY), "{id}: {shown}");
        let page = text(&b.eye(&["export", id, "--md", "--to", "-"]));
        assert!(!page.contains(CANARY), "{id}: {page}");
    }
}
