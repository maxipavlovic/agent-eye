use super::*;
use crate::agents::CarriedKind;
use std::fs;

/// Shapes counted in one real `~/.claude` (names kept, text made up): a `CLAUDE.md` that is only an
/// import, the imported file, skills with a name and a description, one with `argument-hint` and
/// `tools` and no name, and folders with no `SKILL.md`.
fn home() -> tempfile::TempDir {
    let t = tempfile::tempdir().unwrap();
    let w = |p: &str, text: &str| {
        let p = t.path().join(p);
        fs::create_dir_all(p.parent().unwrap()).unwrap();
        fs::write(p, text).unwrap();
    };
    w("CLAUDE.md", "@RTK.md\n");
    w("RTK.md", "# Command output\n\nCondensed to save tokens.\n");
    w(
        "skills/eye/SKILL.md",
        "---\nname: eye\ndescription: Find and resume sessions\n---\n\n# eye\n",
    );
    w(
        "skills/install-expert/SKILL.md",
        "---\ndescription: Install the agents\nargument-hint: <path>\ntools: Bash, Read\n---\nBody",
    );
    w("skills/learned/notes.md", "no skill file here");
    w(
        "projects/-tmp-demo/memory/MEMORY.md",
        "- [a](a.md) - the memory index is not read here\n",
    );
    t
}

#[test]
fn the_global_instructions_with_their_imports_and_the_skills_are_what_the_files_say() {
    let t = home();
    let rows = read(t.path());
    let of = |kind| -> Vec<(&str, &str)> {
        rows.iter()
            .filter(|c| c.kind == kind)
            .map(|c| (c.name.as_str(), c.from.as_str()))
            .collect()
    };
    assert_eq!(
        of(CarriedKind::Instructions),
        [("CLAUDE.md", "global"), ("RTK.md", "global")]
    );
    assert_eq!(
        of(CarriedKind::Skill),
        [("eye", "global"), ("install-expert", "global")]
    );
    assert!(rows
        .iter()
        .all(|c| c.kind != CarriedKind::Mcp && c.kind != CarriedKind::Memory));
}

#[test]
fn a_folder_with_nothing_in_it_carries_nothing() {
    assert!(read(tempfile::tempdir().unwrap().path()).is_empty());
    assert!(read(Path::new("/nonexistent/claude")).is_empty());
}
