use super::*;

#[test]
fn night_plans_lists_cancels_and_refuses_what_cannot_be_done() {
    let w = World::new();
    let dir = w.dir("notes-app");
    w.ok(&[
        "idea",
        "add",
        "Lint it",
        "--prompt",
        "Run the linter",
        "--dir",
        dir.to_str().unwrap(),
    ]);
    let planned = w.ok(&["night", "add", "idea:1", "--limit", "90m"]);
    assert!(
        planned.contains("planned run 1") && planned.contains("night shift is off"),
        "{planned}"
    );
    let ls = w.ok(&["night", "ls"]);
    assert!(
        ls.contains("planned") && ls.contains("idea:1") && ls.contains("limit"),
        "{ls}"
    );
    let j = w.json(&["night", "ls", "--json"]);
    assert_eq!(j[0]["status"], "planned");
    assert_eq!(j[0]["limit"]["text"], "90 minutes");

    // a session needs a prompt of its own
    let id = w.session(1, "Failing tests", &dir, None, 10);
    assert!(!w.err(&["night", "add", &id[..8]]).is_empty());
    assert!(w
        .ok(&["night", "add", &id[..8], "--prompt", "Fix the tests"])
        .contains("planned run 2"));

    // bring and discard only act on a run that made a worktree or a copy
    assert!(!w.err(&["night", "bring", "1", "--yes"]).is_empty());
    assert!(!w.err(&["night", "discard", "1", "--yes"]).is_empty());
    assert!(!w.err(&["night", "log", "99"]).is_empty());

    w.ok(&["night", "cancel", "1"]);
    assert!(
        !w.err(&["night", "cancel", "1"]).is_empty(),
        "a run cancelled twice"
    );
    assert_eq!(
        w.json(&["night", "ls", "--json"])
            .as_array()
            .unwrap()
            .iter()
            .filter(|r| r["status"] == "planned")
            .count(),
        1
    );
}

#[test]
fn night_switches_and_settings_are_written_to_the_config_and_checked() {
    let w = World::new();
    assert!(w.ok(&["night", "on"]).to_lowercase().contains("on"));
    assert!(w.ok(&["night", "ls"]).contains("night shift on"));
    w.ok(&["night", "window", "22:30-06:00"]);
    w.ok(&["night", "parallel", "4"]);
    let ls = w.ok(&["night", "ls"]);
    assert!(ls.contains("22:30-06:00") && ls.contains("up to 4"), "{ls}");
    assert!(!w.err(&["night", "window", "22:30-22:30"]).is_empty());
    assert!(!w.err(&["night", "parallel", "9"]).is_empty());
    w.ok(&["night", "off"]);
    assert!(w.ok(&["night", "ls"]).contains("night shift off"));
    let config = std::fs::read_to_string(w.paths().config_path()).unwrap();
    assert!(config.contains("22:30-06:00"), "{config}");
}
