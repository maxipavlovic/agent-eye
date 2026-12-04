use super::*;

/// In the text of every made-up note and in no output.
const CANARY: &str = "zebracanary";
const NOTES: [(&str, &str); 4] = [
    ("a.md", "user"),
    ("b.md", "feedback"),
    ("c.md", "project"),
    ("d.md", "reference"),
];

/// A memory folder under the test's home, named in Claude Code's settings the way a person writes
/// it (`~/...`), with four made-up notes, and two sessions: an old one that says how far back the
/// transcripts reach, and one that read `a.md` with `Read` and `b.md` with `cat ~/...`.
fn with_memory(w: &World) -> PathBuf {
    let mem = w.root.join("home/notes-memory");
    std::fs::create_dir_all(&mem).unwrap();
    let mut index = String::from("## Notes\n");
    for (file, kind) in NOTES {
        index += &format!("- [Note {file}](./{file}) — {CANARY} hook\n");
        std::fs::write(
            mem.join(file),
            format!("---\nname: n\ndescription: d\nmetadata:\n  type: {kind}\n  node_type: memory\n---\n{CANARY} body of {file} {}\n", file.repeat(30)),
        )
        .unwrap();
    }
    std::fs::write(mem.join("MEMORY.md"), index).unwrap();
    std::fs::write(
        w.root.join("claude/settings.json"),
        r#"{"autoMemoryDirectory": "~/notes-memory"}"#,
    )
    .unwrap();
    let project = w.root.join("claude/projects/-work-app");
    std::fs::create_dir_all(&project).unwrap();
    let at = |ago: i64| {
        jiff::Timestamp::from_millisecond(now_ms() - ago * DAY_MS)
            .unwrap()
            .to_string()
    };
    let line = |ago: i64, name: &str, input: Value| {
        serde_json::json!({"parentUuid": null, "isSidechain": false, "type": "assistant",
            "message": {"role": "assistant", "content": [{"type": "tool_use", "id": "toolu_1",
                "name": name, "input": input}]}, "timestamp": at(ago)})
        .to_string()
    };
    let old = project.join(format!("{}.jsonl", sid(1)));
    std::fs::write(&old, "{}\n").unwrap();
    let recent = project.join(format!("{}.jsonl", sid(2)));
    std::fs::write(
        &recent,
        format!(
            "{}\n{}\n",
            line(
                2,
                "Read",
                serde_json::json!({"file_path": mem.join("a.md")})
            ),
            line(
                1,
                "Bash",
                serde_json::json!({"command": "cat ~/notes-memory/b.md"})
            ),
        ),
    )
    .unwrap();
    let forty_days_ago = std::time::SystemTime::now() - std::time::Duration::from_secs(40 * 86_400);
    std::fs::File::options()
        .write(true)
        .open(&old)
        .unwrap()
        .set_modified(forty_days_ago)
        .unwrap();
    mem
}

fn snapshot(dir: &Path) -> Vec<(String, Vec<u8>)> {
    let mut v: Vec<(String, Vec<u8>)> = std::fs::read_dir(dir)
        .unwrap()
        .flatten()
        .map(|e| {
            (
                e.file_name().to_string_lossy().into_owned(),
                std::fs::read(e.path()).unwrap(),
            )
        })
        .collect();
    v.sort();
    v
}

#[test]
fn memory_says_how_full_it_is_and_which_files_nobody_opened_by_name() {
    let w = World::new();
    with_memory(&w);
    let out = w.ok(&["memory"]);
    assert!(out.starts_with("Claude · memory index (global)\n"), "{out}");
    assert!(out.contains("MEMORY.md loads 5 of 200 lines"), "{out}");
    assert!(out.contains("Nothing is past the cut."), "{out}");
    assert!(
        out.contains("2 of 4 files were opened in the last 30 days"),
        "{out}"
    );
    assert!(
        out.contains("2 files were never opened: c.md, d.md."),
        "{out}"
    );
    assert!(
        out.contains("Growth shows after 7 days of readings; there is 1 so far."),
        "{out}"
    );
}

#[test]
fn memory_prints_no_memory_text_and_no_folder_path_in_text_or_json() {
    let w = World::new();
    let mem = with_memory(&w);
    let text = w.ok(&["memory"]);
    let json = w.ok(&["memory", "--json"]);
    for out in [&text, &json] {
        assert!(!out.contains(CANARY), "{out}");
        assert!(
            !out.contains("notes-memory") && !out.contains(&mem.display().to_string()),
            "{out}"
        );
    }
    let j: Value = serde_json::from_str(&json).unwrap();
    assert_eq!(j["window_days"], 30);
    assert_eq!(
        j["stores"][0]["use"]["never_opened"],
        serde_json::json!(["c.md", "d.md"])
    );
    assert_eq!(j["stores"][0]["index"]["percent"], 3);
    assert_eq!(j["stores"][0]["links"]["missing"], serde_json::json!([]));
}

#[test]
fn memory_reads_the_folder_and_leaves_it_as_it_was_and_keeps_one_reading_a_day() {
    let w = World::new();
    let mem = with_memory(&w);
    let before = snapshot(&mem);
    w.ok(&["memory"]);
    w.ok(&["memory"]);
    assert_eq!(snapshot(&mem), before);
    let n: i64 = w
        .db()
        .conn
        .query_row("SELECT count(*) FROM memory_day WHERE agent='claude' AND store='memory index' AND files=4", [], |r| r.get(0))
        .unwrap();
    assert_eq!(n, 1);
}

#[test]
fn forgetting_a_session_leaves_the_memory_and_its_readings_alone() {
    let w = World::new();
    let mem = with_memory(&w);
    w.ok(&["memory"]);
    let before = snapshot(&mem);
    let id = w.session(7, "Tidy the notes", &w.dir("app"), None, 5);
    w.ok(&["forget", &id, "--yes"]);
    assert_eq!(snapshot(&mem), before);
    let n: i64 = w
        .db()
        .conn
        .query_row("SELECT count(*) FROM memory_day", [], |r| r.get(0))
        .unwrap();
    assert_eq!(n, 1);
    // the open of a session that is forgotten is still an open: memory is global
    let j = w.json(&["memory", "--json"]);
    assert_eq!(j["stores"][0]["use"]["opened"], 2);
}

#[test]
fn memory_with_no_memory_says_which_agents_have_none() {
    let w = World::new();
    let out = w.ok(&["memory"]);
    assert!(out.starts_with("No memory found for Claude"), "{out}");
    assert_eq!(
        w.json(&["memory", "--json"])["stores"],
        serde_json::json!([])
    );
}
