use super::*;
use crate::agents::CarriedKind;
use std::fs;

fn gemini(files: &[(&str, &str)]) -> tempfile::TempDir {
    let t = tempfile::tempdir().unwrap();
    for (p, text) in files {
        let p = t.path().join(p);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, text).unwrap();
    }
    t
}

/// What one real `~/.gemini` holds: an empty `GEMINI.md`, two empty `mcp_config.json` files (in
/// `config/` and `antigravity/`), and the skills agy ships in `antigravity-cli/builtin/skills/`.
/// The shape of a server in a non-empty file is Antigravity's documented `mcpServers` object.
#[test]
fn what_agy_ships_with_is_built_in_and_empty_files_carry_nothing() {
    let t = gemini(&[
        ("GEMINI.md", ""),
        ("config/mcp_config.json", ""),
        ("antigravity/mcp_config.json", ""),
        (
            "antigravity-cli/builtin/skills/automation/SKILL.md",
            "---\nname: automation\ndescription: Schedule things\n---\n",
        ),
        (
            "antigravity-cli/builtin/skills/native_swarm/SKILL.md",
            "---\nname: native_swarm\ndescription: Many agents\n---\n",
        ),
    ]);
    let rows = read(&t.path().join("antigravity-cli"));
    assert_eq!(
        rows.iter()
            .map(|c| (c.name.as_str(), c.from.as_str()))
            .collect::<Vec<_>>(),
        [("automation", "built-in"), ("native_swarm", "built-in")]
    );
}

#[test]
fn the_global_instructions_the_skills_you_added_and_the_servers_in_either_config_file() {
    let t = gemini(&[
        ("GEMINI.md", "Answer briefly.\n"),
        (
            "config/skills/eye/SKILL.md",
            "---\nname: eye\ndescription: Find sessions\n---\n",
        ),
        (
            "config/mcp_config.json",
            r#"{"mcpServers":{"docs":{"command":"npx","env":{"K":"SECRET"}}}}"#,
        ),
        (
            "antigravity/mcp_config.json",
            r#"{"mcpServers":{"docs":{"command":"npx"},"remote":{"serverUrl":"https://example.test/SECRET"}}}"#,
        ),
    ]);
    let rows = read(&t.path().join("antigravity-cli"));
    let of = |kind| -> Vec<(&str, &str)> {
        rows.iter()
            .filter(|c| c.kind == kind)
            .map(|c| (c.name.as_str(), c.from.as_str()))
            .collect()
    };
    assert_eq!(of(CarriedKind::Instructions), [("GEMINI.md", "global")]);
    assert_eq!(of(CarriedKind::Skill), [("eye", "global")]);
    assert_eq!(
        of(CarriedKind::Mcp),
        [("docs", "config"), ("remote", "config")]
    );
    assert!(!format!("{rows:?}").contains("SECRET"));
}

#[test]
fn a_folder_with_no_parent_or_nothing_in_it_carries_nothing() {
    assert!(read(Path::new("/")).is_empty());
    assert!(read(Path::new("/nonexistent/.gemini/antigravity-cli")).is_empty());
}
