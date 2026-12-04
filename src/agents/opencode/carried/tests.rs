use super::*;
use crate::agents::CarriedKind;
use std::fs;

fn config(files: &[(&str, &str)]) -> tempfile::TempDir {
    let t = tempfile::tempdir().unwrap();
    for (p, text) in files {
        let p = t.path().join(p);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, text).unwrap();
    }
    t
}

/// A config folder made on a real OpenCode 2.3.2 (run with its own `XDG_*` folders): `AGENTS.md`, a
/// skill folder `skill/<name>/SKILL.md`, and `opencode.json` with a server under `mcp.<name>`,
/// which `opencode debug config` then prints as `mcp.servers.<name>`. A server with `enabled`
/// false is not started, so it is not carried.
const CONFIG: &str = r#"{"$schema":"https://opencode.ai/config.json","mcp":{"probe-server":{"type":"local","command":["true"],"enabled":true},"off-server":{"type":"local","command":["true"],"enabled":false}}}"#;
const SKILL: &str = "---\nname: probe\ndescription: A probe skill\n---\nBody\n";

#[test]
fn the_instructions_the_skill_and_the_server_of_a_real_config_folder() {
    let t = config(&[
        ("AGENTS.md", "Global rules\n"),
        ("opencode.json", CONFIG),
        ("skill/probe/SKILL.md", SKILL),
    ]);
    let rows = read(t.path());
    assert_eq!(
        rows.iter()
            .map(|c| (c.kind, c.name.as_str(), c.from.as_str()))
            .collect::<Vec<_>>(),
        [
            (CarriedKind::Instructions, "AGENTS.md", "global"),
            (CarriedKind::Skill, "probe", "global"),
            (CarriedKind::Mcp, "probe-server", "config"),
        ]
    );
}

#[test]
fn both_shapes_of_servers_and_both_names_of_the_skills_folder_are_read() {
    let t = config(&[
        (
            "opencode.json",
            r#"{"mcp":{"servers":{"docs":{"type":"remote","url":"https://example.test/SECRET"}}}}"#,
        ),
        (
            "skills/other/SKILL.md",
            "---\nname: other\ndescription: Another\n---\n",
        ),
    ]);
    let rows = read(t.path());
    assert_eq!(rows.len(), 2);
    assert!(rows
        .iter()
        .any(|c| c.kind == CarriedKind::Mcp && c.name == "docs"));
    assert!(rows
        .iter()
        .any(|c| c.kind == CarriedKind::Skill && c.name == "other"));
    assert!(!format!("{rows:?}").contains("SECRET"));
}

#[test]
fn an_empty_config_folder_and_a_config_that_is_not_json_carry_nothing() {
    // an `opencode.json` with comments cannot be read as JSON
    let t = config(&[("opencode.json", "{ // servers\n \"mcp\": {\"docs\": {}} }")]);
    assert!(read(t.path()).is_empty());
    assert!(read(config(&[]).path()).is_empty());
}
