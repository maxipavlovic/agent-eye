use super::*;
use crate::agents::CarriedKind;
use std::fs;

fn home(files: &[(&str, &str)]) -> tempfile::TempDir {
    let t = tempfile::tempdir().unwrap();
    for (p, text) in files {
        let p = t.path().join(p);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, text).unwrap();
    }
    t
}

/// The sections of one real `~/.codex/config.toml` (a hooks table with a state table of trusted
/// hooks, a `projects` table, `tui`), and the documented `[mcp_servers.<name>]` tables, which that
/// file has none of. Its skills folder holds only eye's own skill.
const CONFIG: &str = "[hooks]\n\n[hooks.state.\"/home/u/.codex/hooks.json:stop:0:0\"]\ntrusted_hash = \"sha256:00\"\n\n[projects.\"/work/app\"]\ntrust_level = \"trusted\"\n\n[tui]\ntheme = \"dark\"\n\n[mcp_servers.docs]\ncommand = \"npx\"\nargs = [\"-y\", \"docs-server\"]\n\n[mcp_servers.docs.env]\nAPI_KEY = \"SECRET\"\n\n[mcp_servers.search]\nurl = \"https://example.test/mcp\"\n";
const SKILL: &str =
    "---\nname: eye\ndescription: Find, resume and tidy up Codex CLI sessions\n---\n\n# eye\n";

#[test]
fn the_instructions_the_skills_and_the_servers_in_the_config_are_what_codex_loads() {
    let t = home(&[
        ("AGENTS.md", "Prefer small diffs.\n"),
        ("config.toml", CONFIG),
        ("skills/eye/SKILL.md", SKILL),
        (
            "skills/.system/openai-docs/SKILL.md",
            "---\nname: openai-docs\ndescription: Docs\n---\n",
        ),
    ]);
    let rows = read(t.path());
    let of = |kind| -> Vec<(&str, &str)> {
        rows.iter()
            .filter(|c| c.kind == kind)
            .map(|c| (c.name.as_str(), c.from.as_str()))
            .collect()
    };
    assert_eq!(of(CarriedKind::Instructions), [("AGENTS.md", "global")]);
    assert_eq!(
        of(CarriedKind::Skill),
        [("eye", "global"), ("openai-docs", "built-in")]
    );
    assert_eq!(
        of(CarriedKind::Mcp),
        [("docs", "config"), ("search", "config")]
    );
    assert!(!format!("{rows:?}").contains("SECRET"));
}

#[test]
fn an_override_file_replaces_the_instructions_file() {
    let t = home(&[("AGENTS.md", "base"), ("AGENTS.override.md", "override")]);
    let rows = read(t.path());
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].name, "AGENTS.override.md");
}

#[test]
fn a_codex_with_only_its_own_skill_and_no_servers_carries_just_that() {
    // the real folder this was counted on: no AGENTS.md, no server, one skill
    let t = home(&[
        ("config.toml", "[tui]\ntheme = \"dark\"\n"),
        ("skills/eye/SKILL.md", SKILL),
    ]);
    let rows = read(t.path());
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].kind, CarriedKind::Skill);
}
