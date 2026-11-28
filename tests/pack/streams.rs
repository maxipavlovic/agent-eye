use super::*;

#[test]
fn one_session_exports_as_a_page_with_secrets_masked() {
    let t = tempfile::tempdir().unwrap();
    let a = home_a(t.path());
    let out = t.path().join("page");
    std::fs::create_dir_all(&out).unwrap();
    let said = a.ok(&["export", S2, "--html", "--to", &out.to_string_lossy()]);
    assert!(said.contains(".html"), "{said}");
    let file = std::fs::read_dir(&out)
        .unwrap()
        .flatten()
        .next()
        .unwrap()
        .path();
    let html = std::fs::read_to_string(&file).unwrap();
    assert!(
        html.contains("second task") && html.contains("Done with"),
        "{html}"
    );
    assert!(!html.contains(SECRET), "the secret must be masked");
    assert!(html.contains("[masked]"));
    for bad in ["<link", "<script", "<img", "src=\"http", "@import"] {
        assert!(!html.contains(bad), "{bad}");
    }
    // the agent deleted the transcript: the page is made from the archive
    a.ok(&["archive", S2]);
    std::fs::remove_file(
        a.home
            .join(".claude/projects")
            .join(enc(&a.code()))
            .join(format!("{S2}.jsonl")),
    )
    .unwrap();
    let md = t.path().join("s2.md");
    a.ok(&["export", S2, "--md", "--to", &md.to_string_lossy()]);
    let md = std::fs::read_to_string(&md).unwrap();
    assert!(md.contains("### You") && md.contains("second task"), "{md}");
    // flags without a session are an error
    assert!(!a.eye(&["export", "--html"]).status.success());
}

#[test]
fn a_pack_goes_through_a_pipe_both_ways() {
    let t = tempfile::tempdir().unwrap();
    let a = home_a(t.path());
    // `eye export --to -`: the pack on standard output, the summary on standard error
    let out = a.eye(&["export", "--to", "-"]);
    assert!(out.status.success(), "{}", text(&out));
    assert!(out.stdout.len() > 1000);
    assert!(String::from_utf8_lossy(&out.stderr).contains("to standard output"));
    assert!(
        std::fs::read_dir(&a.home).unwrap().all(|e| !e
            .unwrap()
            .file_name()
            .to_string_lossy()
            .ends_with(".eyepack")),
        "no pack file is left behind"
    );
    // `eye import -`: the same bytes into another home
    let b = Home::new(t.path(), "b/home/max");
    let done = b.piped(&["import", "-", "--yes"], &out.stdout);
    assert!(done.status.success(), "{}", text(&done));
    assert!(
        text(&done).contains("2 new and 0 updated"),
        "{}",
        text(&done)
    );
    assert_eq!(session_ids(&b).len(), 2);
    // a damaged stream is refused before anything changes
    let c = Home::new(t.path(), "c/home/max");
    let bad = c.piped(
        &["import", "-", "--yes"],
        &out.stdout[..out.stdout.len() / 2],
    );
    assert!(!bad.status.success());
    // one session as a page on standard output
    let page = a.eye(&["export", S1, "--to", "-"]);
    assert!(page.status.success());
    assert!(String::from_utf8_lossy(&page.stdout).contains("<html"));
}
