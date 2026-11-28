use super::*;

#[test]
fn idea_add_edit_and_ls_keep_what_was_typed_and_clear_what_is_emptied() {
    let w = World::new();
    let dir = w.dir("notes-app");
    let out = w.ok(&[
        "idea",
        "add",
        "Try the new linter",
        "--notes",
        "ask Ana first",
        "--prompt",
        "Run it on the repo",
        "--dir",
        dir.to_str().unwrap(),
    ]);
    assert!(
        out.contains("Try the new linter") || out.contains('1'),
        "{out}"
    );
    w.ok(&["idea", "add", "A second one"]);
    let j = w.json(&["idea", "ls", "--json"]);
    assert_eq!(j.as_array().unwrap().len(), 2);
    let first = j
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["title"] == "Try the new linter")
        .unwrap()
        .clone();
    assert_eq!(first["notes"], "ask Ana first");
    assert_eq!(first["prompt"], "Run it on the repo");
    assert_eq!(first["folder"], dir.display().to_string());
    let id = first["id"].as_i64().unwrap().to_string();

    w.ok(&[
        "idea",
        "edit",
        &id,
        "--title",
        "Try the linter",
        "--notes",
        "",
    ]);
    let after = w.json(&["idea", "ls", "--json"]);
    let edited = after
        .as_array()
        .unwrap()
        .iter()
        .find(|i| i["id"].as_i64().unwrap().to_string() == id)
        .unwrap();
    assert_eq!(edited["title"], "Try the linter");
    assert!(
        edited["notes"].is_null() || edited["notes"] == "",
        "{edited}"
    );
    assert_eq!(edited["prompt"], "Run it on the repo");

    let text = w.ok(&["idea", "ls"]);
    assert!(
        text.contains("Try the linter") && text.contains("A second one"),
        "{text}"
    );
}

#[test]
fn idea_commands_refuse_an_empty_title_an_unknown_idea_and_an_unknown_agent() {
    let w = World::new();
    assert!(w.err(&["idea", "add", "  "]).contains("needs a title"));
    assert!(w
        .err(&["idea", "edit", "99", "--title", "x"])
        .contains("no such idea"));
    assert!(!w
        .err(&["idea", "add", "x", "--agent", "nosuchagent"])
        .is_empty());
    assert!(!w
        .err(&["idea", "add", "x", "--from-session", "ffffffff"])
        .is_empty());
}
