use super::*;
use std::fs;

fn write(dir: &Path, name: &str, text: &str) -> PathBuf {
    let p = dir.join(name);
    fs::create_dir_all(p.parent().unwrap()).unwrap();
    fs::write(&p, text).unwrap();
    p
}

fn names(rows: &[Carried]) -> Vec<&str> {
    rows.iter().map(|c| c.name.as_str()).collect()
}

#[test]
fn an_instructions_file_is_its_name_and_the_characters_in_it() {
    let t = tempfile::tempdir().unwrap();
    let p = write(t.path(), "AGENTS.md", "Use tabs.\nNo emoji ✓\n");
    let row = instructions(&p, "global").unwrap();
    assert_eq!(
        (row.name.as_str(), row.from.as_str(), row.chars),
        ("AGENTS.md", "global", Some(21))
    );
    assert_eq!(row.kind, CarriedKind::Instructions);
}

#[test]
fn a_file_that_is_missing_or_empty_carries_nothing() {
    let t = tempfile::tempdir().unwrap();
    assert!(instructions(&t.path().join("AGENTS.md"), "global").is_none());
    let empty = write(t.path(), "GEMINI.md", "");
    assert!(instructions(&empty, "global").is_none());
    assert!(instructions_with_imports(&t.path().join("none.md"), "global").is_empty());
}

#[test]
fn a_file_over_a_mebibyte_or_not_text_carries_nothing() {
    let t = tempfile::tempdir().unwrap();
    let big = write(t.path(), "big.md", &"a".repeat(MAX_FILE as usize + 1));
    assert!(instructions(&big, "global").is_none());
    let edge = write(t.path(), "edge.md", &"a".repeat(MAX_FILE as usize));
    assert_eq!(
        instructions(&edge, "global").unwrap().chars,
        Some(MAX_FILE as i64)
    );
    let binary = t.path().join("bin.md");
    fs::write(&binary, [0xff, 0xfe, 0x00, 0x80]).unwrap();
    assert!(instructions(&binary, "global").is_none());
}

#[test]
fn the_files_an_instructions_file_imports_are_rows_of_their_own() {
    // the real global CLAUDE.md of one user is only this import
    let t = tempfile::tempdir().unwrap();
    let main = write(t.path(), "CLAUDE.md", "@RTK.md\n");
    write(t.path(), "RTK.md", "# Command output\nCondensed.\n");
    let rows = instructions_with_imports(&main, "global");
    assert_eq!(names(&rows), ["CLAUDE.md", "RTK.md"]);
    assert_eq!(rows[0].chars, Some(8));
    assert_eq!(rows[1].chars, Some(28));
}

#[test]
fn an_import_in_a_code_fence_an_address_and_a_missing_file_are_not_imports() {
    let t = tempfile::tempdir().unwrap();
    let main = write(
        t.path(),
        "CLAUDE.md",
        "Mail me@example.com or @nobody.\n```\n@fenced.md\n```\n@missing.md\n@notes/style.md, please\n",
    );
    write(t.path(), "fenced.md", "never loaded");
    write(t.path(), "notes/style.md", "Style.");
    assert_eq!(
        names(&instructions_with_imports(&main, "global")),
        ["CLAUDE.md", "style.md"]
    );
}

#[test]
fn files_that_import_each_other_are_read_once() {
    let t = tempfile::tempdir().unwrap();
    let a = write(t.path(), "a.md", "@b.md\nA");
    write(t.path(), "b.md", "@a.md\nB");
    assert_eq!(
        names(&instructions_with_imports(&a, "global")),
        ["a.md", "b.md"]
    );
}

#[test]
fn a_skill_is_the_line_the_agent_lists_not_the_whole_file() {
    let t = tempfile::tempdir().unwrap();
    write(
        t.path(),
        "eye/SKILL.md",
        "---\nname: eye\ndescription: Find and resume sessions\n---\n\n# eye\nA long body that is read only when the skill runs.\n",
    );
    let rows = skills(t.path(), "global");
    assert_eq!(names(&rows), ["eye"]);
    assert_eq!(rows[0].kind, CarriedKind::Skill);
    assert_eq!(
        rows[0].chars,
        Some("- eye: Find and resume sessions\n".len() as i64)
    );
}

#[test]
fn a_skill_without_a_name_has_its_folders_and_a_folded_description_is_joined() {
    // the shapes of two real skills: `description`, `argument-hint` and `tools` only; and a
    // description that goes on over several lines
    let t = tempfile::tempdir().unwrap();
    write(
        t.path(),
        "install-expert/SKILL.md",
        "---\ndescription: Install the agents\nargument-hint: <path>\ntools: Bash, Read\n---\nBody",
    );
    write(
        t.path(),
        "folded/SKILL.md",
        "---\nname: folded\ndescription: >\n  First part\n  second part\n---\n",
    );
    let rows = skills(t.path(), "global");
    assert_eq!(names(&rows), ["folded", "install-expert"]);
    assert_eq!(
        rows[0].chars,
        Some("- folded: First part second part\n".len() as i64)
    );
    assert_eq!(
        rows[1].chars,
        Some("- install-expert: Install the agents\n".len() as i64)
    );
}

#[test]
fn a_folder_with_no_skill_file_a_hidden_folder_and_a_name_that_is_a_path_are_left_out() {
    let t = tempfile::tempdir().unwrap();
    write(t.path(), "learned/notes.md", "not a skill");
    write(t.path(), ".system/SKILL.md", "---\nname: hidden\n---\n");
    write(
        t.path(),
        "odd/SKILL.md",
        "---\nname: ../../etc/passwd\n---\n",
    );
    write(t.path(), "ok/SKILL.md", "---\nname: ok\n---\n");
    assert_eq!(names(&skills(t.path(), "global")), ["ok"]);
    assert!(skills(&t.path().join("none"), "global").is_empty());
}

#[test]
fn a_server_is_its_name_and_the_settings_that_start_it_are_never_read_into_a_row() {
    let t = tempfile::tempdir().unwrap();
    let json = write(
        t.path(),
        "mcp_config.json",
        r#"{"mcpServers":{"docs":{"command":"npx","args":["-y","SECRET-PACKAGE"],"env":{"TOKEN":"SECRET-TOKEN"}},
            "remote":{"serverUrl":"https://example.test/SECRET-PATH","headers":{"Authorization":"Bearer SECRET-HEADER"}}}}"#,
    );
    let toml = write(
        t.path(),
        "config.toml",
        "[mcp_servers.docs]\ncommand = \"npx\"\nargs = [\"SECRET-PACKAGE\"]\n[mcp_servers.docs.env]\nTOKEN = \"SECRET-TOKEN\"\n[mcp_servers.search]\nurl = \"https://example.test/SECRET-PATH\"\n",
    );
    let rows = servers(json_servers(&json, "mcpServers"), "config");
    assert_eq!(names(&rows), ["docs", "remote"]);
    assert!(rows
        .iter()
        .all(|r| r.chars.is_none() && r.kind == CarriedKind::Mcp));
    let rows = servers(toml_servers(&toml, "mcp_servers"), "config");
    assert_eq!(names(&rows), ["docs", "search"]);
    assert!(!format!("{rows:?}").contains("SECRET"));
}

#[test]
fn a_server_that_is_switched_off_is_not_carried() {
    let t = tempfile::tempdir().unwrap();
    let json = write(
        t.path(),
        "mcp_config.json",
        r#"{"mcpServers":{"on":{"command":"a"},"off":{"command":"b","disabled":true},"off2":{"enabled":false},"odd":"x"}}"#,
    );
    assert_eq!(json_servers(&json, "mcpServers"), ["on"]);
    let toml = write(
        t.path(),
        "config.toml",
        "[mcp_servers.on]\ncommand = \"a\"\n[mcp_servers.off]\ncommand = \"b\"\nenabled = false\n",
    );
    assert_eq!(toml_servers(&toml, "mcp_servers"), ["on"]);
}

#[test]
fn a_settings_file_that_is_empty_or_not_what_it_should_be_gives_no_servers() {
    // agy's real mcp_config.json files are empty
    let t = tempfile::tempdir().unwrap();
    let empty = write(t.path(), "mcp_config.json", "");
    assert!(json_servers(&empty, "mcpServers").is_empty());
    let bad = write(t.path(), "bad.json", "{not json");
    assert!(json_servers(&bad, "mcpServers").is_empty());
    let list = write(t.path(), "list.json", r#"{"mcpServers":["docs"]}"#);
    assert!(json_servers(&list, "mcpServers").is_empty());
    let bad = write(t.path(), "bad.toml", "[mcp_servers\n");
    assert!(toml_servers(&bad, "mcp_servers").is_empty());
    assert!(toml_servers(&t.path().join("none.toml"), "mcp_servers").is_empty());
}

#[test]
fn only_plain_names_are_kept() {
    for ok in [
        "eye",
        "claude_ai_Slack",
        "demo:beta",
        "code-review",
        "AGENTS.md",
        "a b",
    ] {
        assert!(valid_name(ok), "{ok}");
    }
    for bad in ["", "../x", "a/b", "line\nbreak", "<b>", &"x".repeat(81)] {
        assert!(!valid_name(bad), "{bad:?}");
    }
    assert_eq!(
        names(&servers(
            ["bad/name".to_string(), "good".into(), "good".into()],
            "config"
        )),
        ["good"]
    );
}
