use super::*;
use crate::util::iso_to_ms;
use serde_json::json;

const HOME: &str = "/home/me";
const DIR: &str = "/home/me/.claude/memory";

fn store_at(dir: &str, name: &str) -> MemoryStore {
    store(name.into(), "global", PathBuf::from(dir), None)
}

fn stores_of(dirs: &[&str]) -> Vec<MemoryStore> {
    dirs.iter()
        .enumerate()
        .map(|(i, d)| store_at(d, &format!("store {i}")))
        .collect()
}

fn claude_dir(settings: Value) -> tempfile::TempDir {
    let t = tempfile::tempdir().unwrap();
    std::fs::write(t.path().join("settings.json"), settings.to_string()).unwrap();
    t
}

fn project_store(dir: &Path, folder: &str) {
    let m = dir.join("projects").join(folder).join("memory");
    std::fs::create_dir_all(&m).unwrap();
    std::fs::write(m.join("MEMORY.md"), "- [A](a.md)\n").unwrap();
}

// ---- where the memory is

#[test]
fn the_folder_in_the_settings_is_one_store_for_every_project() {
    let mem = tempfile::tempdir().unwrap();
    let t = claude_dir(json!({"autoMemoryDirectory": mem.path()}));
    let s = stores(t.path(), Path::new(HOME));
    assert_eq!(s.len(), 1);
    assert_eq!(
        (s[0].store.as_str(), s[0].from.as_str()),
        ("memory index", "global")
    );
    assert_eq!(s[0].dir, mem.path());
    assert_eq!(s[0].loaded.as_deref(), Some("MEMORY.md"));
    assert_eq!(s[0].limit, Some(LIMIT));
    assert!(s[0].indexed && s[0].opens && s[0].project_dir.is_none());
}

#[test]
fn the_limit_is_200_lines_and_25_000_bytes() {
    assert_eq!((LIMIT.lines, LIMIT.bytes), (200, 25_000));
}

#[test]
fn a_chosen_folder_that_is_not_there_or_not_absolute_is_no_store() {
    let t = claude_dir(json!({"autoMemoryDirectory": "/nonexistent/memory"}));
    assert!(stores(t.path(), Path::new(HOME)).is_empty());
    let t = claude_dir(json!({"autoMemoryDirectory": "relative/memory"}));
    assert!(stores(t.path(), Path::new(HOME)).is_empty());
}

#[test]
fn the_local_settings_win_over_the_shared_ones() {
    let (a, b) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let t = claude_dir(json!({"autoMemoryDirectory": a.path()}));
    std::fs::write(
        t.path().join("settings.local.json"),
        json!({"autoMemoryDirectory": b.path()}).to_string(),
    )
    .unwrap();
    assert_eq!(stores(t.path(), Path::new(HOME))[0].dir, b.path());
}

#[test]
fn without_a_chosen_folder_each_project_has_its_own_store() {
    let t = claude_dir(json!({}));
    project_store(t.path(), "-home-me-code-app");
    project_store(t.path(), "-home-me");
    project_store(t.path(), "-srv-shared");
    std::fs::create_dir_all(t.path().join("projects/-home-me-code-none/memory")).unwrap();
    let s = stores(t.path(), Path::new(HOME));
    let names: Vec<(&str, Option<&str>)> = s
        .iter()
        .map(|s| (s.store.as_str(), s.project_dir.as_deref()))
        .collect();
    assert_eq!(
        names,
        [
            ("memory of code-app", Some("-home-me-code-app")),
            ("memory of home", Some("-home-me")),
            ("memory of srv-shared", Some("-srv-shared")),
        ]
    );
    assert!(s.iter().all(|s| s.from == "project" && s.opens));
}

#[test]
fn a_chosen_folder_replaces_the_projects_own() {
    let mem = tempfile::tempdir().unwrap();
    let t = claude_dir(json!({"autoMemoryDirectory": mem.path()}));
    project_store(t.path(), "-home-me-code-app");
    assert_eq!(stores(t.path(), Path::new(HOME)).len(), 1);
}

#[test]
fn memory_that_is_switched_off_is_no_store() {
    let mem = tempfile::tempdir().unwrap();
    for off in [
        json!({"autoMemoryDirectory": mem.path(), "autoMemoryEnabled": false}),
        json!({"autoMemoryDirectory": mem.path(), "env": {"CLAUDE_CODE_DISABLE_AUTO_MEMORY": "1"}}),
        json!({"autoMemoryDirectory": mem.path(), "env": {"CLAUDE_CODE_DISABLE_AUTO_MEMORY": 1}}),
    ] {
        let t = claude_dir(off);
        assert!(stores(t.path(), Path::new(HOME)).is_empty());
    }
    let t = claude_dir(
        json!({"autoMemoryDirectory": mem.path(), "autoMemoryEnabled": true,
        "env": {"CLAUDE_CODE_DISABLE_AUTO_MEMORY": "0"}}),
    );
    assert_eq!(stores(t.path(), Path::new(HOME)).len(), 1);
}

#[test]
fn no_settings_and_no_projects_is_no_store() {
    let t = tempfile::tempdir().unwrap();
    assert!(stores(t.path(), Path::new(HOME)).is_empty());
}

// ---- which files a shell line reads

fn read_by(command: &str) -> Vec<String> {
    shell_reads(command, &stores_of(&[DIR]), HOME)
        .into_iter()
        .map(|(_, f)| f)
        .collect()
}

#[test]
fn a_program_that_reads_its_arguments_opens_the_files_it_is_given() {
    for (cmd, files) in [
        ("cat ~/.claude/memory/a.md", vec!["a.md"]),
        ("head -n 20 /home/me/.claude/memory/a.md", vec!["a.md"]),
        ("sed -n '1,40p' \"$HOME/.claude/memory/a.md\"", vec!["a.md"]),
        ("grep -n foo ${HOME}/.claude/memory/a.md", vec!["a.md"]),
        ("rg foo /home/me/.claude/memory/a.md | head", vec!["a.md"]),
        (
            "wc -l ~/.claude/memory/a.md ~/.claude/memory/b.md",
            vec!["a.md", "b.md"],
        ),
        ("cat ~/.claude/memory/a.md > /tmp/copy", vec!["a.md"]),
        (
            "cd /tmp && tail -5 /home/me/.claude/memory/sub/c.md",
            vec!["sub/c.md"],
        ),
        ("grep -i foo ~/.claude/memory/a.md", vec!["a.md"]),
        ("sed -n 1p ~/.claude/memory/a.md | grep -i x", vec!["a.md"]),
    ] {
        assert_eq!(read_by(cmd), files, "{cmd}");
    }
}

/// What a shell line can mention a memory file in and not read it. Every one of these is a line
/// seen on real transcripts or the plain opposite of a read.
#[test]
fn writes_listings_and_lookalike_names_are_not_opens() {
    for cmd in [
        "ls ~/.claude/memory/",
        "ls -la ~/.claude/memory/a.md",
        "find ~/.claude/memory -name a.md",
        "cat > ~/.claude/memory/a.md <<'EOF'\nbody\nEOF",
        "cat >> ~/.claude/memory/a.md",
        "echo hi >> ~/.claude/memory/a.md",
        "cat notes.md > ~/.claude/memory/a.md",
        "cat notes.md >~/.claude/memory/a.md",
        "cp /tmp/x ~/.claude/memory/a.md",
        "mv ~/.claude/memory/a.md ~/.claude/memory/b.md",
        "rm ~/.claude/memory/a.md",
        "touch ~/.claude/memory/a.md",
        "sed -i 's/a/b/' ~/.claude/memory/a.md",
        "sed -i.bak 's/a/b/' ~/.claude/memory/a.md",
        "sed --in-place s/a/b/ ~/.claude/memory/a.md",
        "echo ~/.claude/memory/a.md",
        "grep -r foo ~/.claude/memory/",
        "cat ~/.claude/memory/*.md",
        "cat ~/.claude/memory/a?.md",
        "cat $DIR/a.md",
        "cat ~/.claude/other/a.md",
        "cat ~/.claude/memory-backup-20260907/a.md",
        "cat ~/.claude/memory/../a.md",
        "cat notes.md <<EOF\n~/.claude/memory/a.md\nEOF",
        "python3 -c \"open('/home/me/.claude/memory/a.md').read()\"",
    ] {
        assert!(read_by(cmd).is_empty(), "{cmd}");
    }
}

#[test]
fn a_file_named_twice_in_a_line_is_opened_once() {
    assert_eq!(
        read_by("cat ~/.claude/memory/a.md && head ~/.claude/memory/a.md"),
        ["a.md"]
    );
}

// ---- which files a transcript line opens

const TS: &str = "2026-12-01T10:00:00.000Z";

fn assistant(blocks: Value) -> Vec<u8> {
    json!({"parentUuid": null, "isSidechain": false, "type": "assistant",
        "message": {"role": "assistant", "content": blocks}, "timestamp": TS})
    .to_string()
    .into_bytes()
}

fn tool_use(name: &str, input: Value) -> Value {
    json!([{"type": "tool_use", "id": "toolu_1", "name": name, "input": input}])
}

fn opened(line: &[u8]) -> Vec<(i64, usize, String)> {
    line_opens(line, &stores_of(&["/other/memory", DIR]), HOME)
        .into_iter()
        .map(|o| (o.ts, o.store, o.file))
        .collect()
}

#[test]
fn a_read_opens_the_file_with_the_time_of_the_line() {
    let line = assistant(tool_use(
        "Read",
        json!({"file_path": format!("{DIR}/a.md")}),
    ));
    assert_eq!(
        opened(&line),
        [(iso_to_ms(TS).unwrap(), 1, "a.md".to_string())]
    );
}

#[test]
fn a_shell_read_opens_the_file() {
    let line = assistant(tool_use(
        "Bash",
        json!({"command": "cat ~/.claude/memory/a.md"}),
    ));
    assert_eq!(opened(&line).len(), 1);
}

#[test]
fn writes_and_edits_are_not_opens() {
    for tool in ["Write", "Edit", "MultiEdit"] {
        let line = assistant(tool_use(tool, json!({"file_path": format!("{DIR}/a.md")})));
        assert!(opened(&line).is_empty(), "{tool}");
    }
}

#[test]
fn a_file_the_agent_attached_is_an_open() {
    let line = json!({"type": "attachment", "attachment": {"type": "file",
        "filename": format!("{DIR}/a.md"), "displayPath": "a.md", "content": {"type": "text"}},
        "timestamp": TS})
    .to_string();
    assert_eq!(opened(line.as_bytes()).len(), 1);
}

#[test]
fn other_attachments_and_other_records_are_not_opens() {
    let edited = json!({"type": "attachment", "attachment": {"type": "edited_text_file",
        "filename": format!("{DIR}/a.md"), "snippet": "x"}, "timestamp": TS});
    let instructions = json!({"type": "attachment", "attachment": {"type": "instructions",
        "filename": format!("{DIR}/MEMORY.md")}, "timestamp": TS});
    let blob = json!({"type": "api-request-blob", "blob": [{"type": "tool_use", "name": "Read",
        "input": {"file_path": format!("{DIR}/a.md")}}], "timestamp": TS});
    let result = json!({"parentUuid": null, "type": "user", "message": {"role": "user",
        "content": [{"type": "tool_result", "tool_use_id": "t", "content": format!("{DIR}/a.md")}]},
        "timestamp": TS});
    let text = assistant(json!([{"type": "text", "text": format!("I read {DIR}/a.md")}]));
    for line in [
        edited.to_string().into_bytes(),
        instructions.to_string().into_bytes(),
        blob.to_string().into_bytes(),
        result.to_string().into_bytes(),
        text,
    ] {
        assert!(
            opened(&line).is_empty(),
            "{}",
            String::from_utf8_lossy(&line)
        );
    }
}

#[test]
fn a_read_outside_every_store_or_without_a_time_is_not_an_open() {
    let outside = assistant(tool_use("Read", json!({"file_path": "/home/me/code/a.md"})));
    assert!(opened(&outside).is_empty());
    let no_time = json!({"parentUuid": null, "type": "assistant", "message": {"content":
        tool_use("Read", json!({"file_path": format!("{DIR}/a.md")}))}})
    .to_string();
    assert!(opened(no_time.as_bytes()).is_empty());
    assert!(opened(b"not json {").is_empty());
}

#[test]
fn a_transcript_is_read_for_the_lines_that_mention_a_store() {
    let t = tempfile::tempdir().unwrap();
    let p = t.path().join("s.jsonl");
    let mut text = String::new();
    for line in [
        assistant(tool_use(
            "Read",
            json!({"file_path": format!("{DIR}/a.md")}),
        )),
        assistant(tool_use("Read", json!({"file_path": "/home/me/code/b.md"}))),
        assistant(tool_use(
            "Bash",
            json!({"command": "cat ~/.claude/memory/c.md"}),
        )),
    ] {
        text += &String::from_utf8(line).unwrap();
        text.push('\n');
    }
    // a line that is still being written has no end yet
    text += &String::from_utf8(assistant(tool_use(
        "Read",
        json!({"file_path": format!("{DIR}/d.md")}),
    )))
    .unwrap();
    std::fs::write(&p, text).unwrap();
    let got = opens(&p, &stores_of(&[DIR]), Path::new(HOME)).unwrap();
    let files: Vec<&str> = got.iter().map(|o| o.file.as_str()).collect();
    assert_eq!(files, ["a.md", "c.md"]);
}

#[test]
fn no_store_to_look_for_is_no_opens() {
    let t = tempfile::tempdir().unwrap();
    let p = t.path().join("s.jsonl");
    std::fs::write(&p, "{}\n").unwrap();
    assert!(opens(&p, &[], Path::new(HOME)).unwrap().is_empty());
}

#[test]
fn a_folder_in_the_home_is_looked_for_by_the_part_after_it() {
    let home = Path::new(HOME);
    // however the path is written: `~/notes/x.md`, `$HOME/notes/x.md` or the whole path
    assert_eq!(needle(Path::new("/home/me/notes"), home), "notes/");
    assert_eq!(
        needle(Path::new("/home/me/.claude/memory"), home),
        ".claude/memory/"
    );
    // outside the home it can only be written one way
    assert_eq!(
        needle(Path::new("/srv/shared/memory"), home),
        "/srv/shared/memory/"
    );
}

#[test]
fn a_file_of_a_folder_directly_under_the_home_is_opened_by_cat_with_a_tilde() {
    let t = tempfile::tempdir().unwrap();
    let p = t.path().join("s.jsonl");
    let store = store_at("/home/me/notes", "notes");
    let line = assistant(tool_use("Bash", json!({"command": "cat ~/notes/a.md"})));
    std::fs::write(&p, [line, b"\n".to_vec()].concat()).unwrap();
    let got = opens(&p, &[store], Path::new(HOME)).unwrap();
    assert_eq!(got.len(), 1);
}
