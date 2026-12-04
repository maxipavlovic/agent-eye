use super::*;
use std::collections::BTreeMap;

/// A session of Claude Code 2.1.311 as its records are written (counted on real transcripts, then
/// made up): the instruction files, a first listing of tools, server instructions and skills, a
/// skill run by the model and two by slash commands, a server that connected late, a resume that
/// lists the first ones again, a later skill, a side chain of a sub-agent that is not the
/// session's own, and text that only names the records.
const MAIN: &str = include_str!("../../../../tests/fixtures/claude-context.jsonl");
/// A sub-agent's own transcript: it has a listing of its own, and runs a skill twice.
const SUB: &str = include_str!("../../../../tests/fixtures/claude-context-sub.jsonl");

fn read_with(sub: bool, text: &str) -> Vec<ContextItem> {
    let mut ctx = ContextReader::new(sub);
    for line in text.lines() {
        feed(&mut ctx, line.as_bytes());
    }
    ctx.finish()
}

fn read(text: &str) -> Vec<ContextItem> {
    read_with(false, text)
}

/// What the core stores when it adds several reads of one session, by the rule of `merge`.
fn added(reads: Vec<Vec<ContextItem>>) -> Vec<ContextItem> {
    let mut by: BTreeMap<(ContextKind, String), ContextItem> = BTreeMap::new();
    for i in reads.into_iter().flatten() {
        match by.get_mut(&(i.kind, i.name.clone())) {
            Some(old) => old.merge(&i),
            None => {
                by.insert((i.kind, i.name.clone()), i);
            }
        }
    }
    by.into_values().collect()
}

fn find<'a>(items: &'a [ContextItem], kind: ContextKind, name: &str) -> Option<&'a ContextItem> {
    items.iter().find(|i| i.kind == kind && i.name == name)
}

fn size(items: &[ContextItem], kind: ContextKind, name: &str) -> (i64, i64) {
    let i = find(items, kind, name).unwrap_or_else(|| panic!("no {kind:?} {name}"));
    (i.items, i.chars)
}

/// The characters of a line with its line break.
fn line_chars(s: &str) -> i64 {
    s.chars().count() as i64 + 1
}

#[test]
fn the_tool_names_of_each_server_are_one_item_sized_by_the_lines_the_model_read() {
    let items = read(MAIN);
    let slack =
        ["send_message", "read_channel"].map(|t| format!("mcp__claude_ai_Slack__slack_{t}"));
    assert_eq!(
        size(&items, ContextKind::Server, "claude_ai_Slack"),
        (2, slack.iter().map(|s| line_chars(s)).sum())
    );
    assert_eq!(
        size(&items, ContextKind::Server, "plugin_demo_tracker"),
        (1, line_chars("mcp__plugin_demo_tracker__list_issues"))
    );
    // two names were announced and one line was written: the second has a name and no size
    assert_eq!(
        size(&items, ContextKind::Server, "demo"),
        (2, line_chars("mcp__demo__ping"))
    );
    // a tool that is not an MCP one is nobody's server
    assert!(items
        .iter()
        .all(|i| i.kind != ContextKind::Server || !i.name.contains("NotebookEdit")));
}

#[test]
fn a_server_that_connected_late_is_in_the_session_and_a_listing_again_does_not_add() {
    let items = read(MAIN);
    assert_eq!(
        size(&items, ContextKind::Server, "late"),
        (
            2,
            line_chars("mcp__late__lookup") + line_chars("mcp__late__fetch")
        )
    );
    // the resume named the two Slack tools again, without lines: still two names, no more text
    let slack =
        ["send_message", "read_channel"].map(|t| format!("mcp__claude_ai_Slack__slack_{t}"));
    assert_eq!(
        size(&items, ContextKind::Server, "claude_ai_Slack"),
        (2, slack.iter().map(|s| line_chars(s)).sum())
    );
}

#[test]
fn a_servers_instructions_are_named_by_the_id_its_tools_carry() {
    let items = read(MAIN);
    assert_eq!(
        size(&items, ContextKind::ServerNotes, "claude_ai_Slack"),
        (1, "## claude.ai Slack\nUse threads.".chars().count() as i64)
    );
    assert_eq!(
        size(&items, ContextKind::ServerNotes, "plugin_demo_tracker"),
        (
            1,
            "## plugin:demo:tracker\nTrack issues here.".chars().count() as i64
        )
    );
}

#[test]
fn every_skill_of_a_listing_is_sized_by_its_line_and_a_later_listing_adds_to_them() {
    let items = read(MAIN);
    for (name, line) in [
        ("alpha", "- alpha: Does alpha things when asked."),
        ("demo:beta", "- demo:beta: Does beta things."),
        ("code", "- code: Short."),
        ("code-review", "- code-review: Reviews code."),
        ("extra", "- extra: Added later."),
    ] {
        assert_eq!(
            size(&items, ContextKind::Skill, name),
            (1, line_chars(line)),
            "{name}"
        );
    }
    assert!(find(&items, ContextKind::Skill, "sidechain").is_none());
}

#[test]
fn an_older_listing_without_names_gives_them_from_its_lines() {
    let line = serde_json::json!({"type": "attachment", "isSidechain": false, "attachment": {
        "type": "skill_listing", "skillCount": 2, "isInitial": true,
        "content": "Skills:\n\n- alpha: One.\n- demo:beta: Two: with a colon."}});
    let items = read(&line.to_string());
    assert_eq!(
        size(&items, ContextKind::Skill, "alpha"),
        (1, line_chars("- alpha: One."))
    );
    assert_eq!(
        size(&items, ContextKind::Skill, "demo:beta"),
        (1, line_chars("- demo:beta: Two: with a colon."))
    );
}

#[test]
fn a_skill_with_an_alias_in_its_line_is_named_without_it() {
    // counted on real listings: `- name (alias): description`, with `names` holding `name`
    let content =
        "Skills:\n\n- ansible-add-module (add-module): Add a module.\n- ansible: Another.";
    let with_names = serde_json::json!({"type": "attachment", "isSidechain": false, "attachment": {
        "type": "skill_listing", "isInitial": true, "content": content,
        "names": ["ansible-add-module", "ansible"]}});
    let without = serde_json::json!({"type": "attachment", "isSidechain": false, "attachment": {
        "type": "skill_listing", "isInitial": true, "content": content}});
    for line in [with_names, without] {
        let items = read(&line.to_string());
        assert_eq!(
            items.iter().map(|i| i.name.as_str()).collect::<Vec<_>>(),
            ["ansible", "ansible-add-module"]
        );
        assert_eq!(
            size(&items, ContextKind::Skill, "ansible-add-module").1,
            line_chars("- ansible-add-module (add-module): Add a module.")
        );
    }
}

#[test]
fn instruction_files_are_named_by_file_and_the_memory_index_is_left_to_the_memory_report() {
    let items = read(MAIN);
    assert_eq!(
        size(&items, ContextKind::Instructions, "CLAUDE.md"),
        (1, 120)
    );
    assert_eq!(size(&items, ContextKind::Instructions, "RTK.md"), (1, 40));
    assert_eq!(
        size(&items, ContextKind::Instructions, "CLAUDE.md (project)"),
        (1, 300)
    );
    assert!(items
        .iter()
        .filter(|i| i.kind == ContextKind::Instructions)
        .all(|i| !i.name.contains("MEMORY") && !i.name.contains('/')));
}

#[test]
fn skills_that_ran_are_counted_by_name_from_calls_and_from_slash_commands() {
    let items = read(MAIN);
    // two `Skill` calls (the model's), one slash command, a command that is not a skill
    assert_eq!(size(&items, ContextKind::SkillUsed, "alpha"), (2, 0));
    assert_eq!(size(&items, ContextKind::SkillUsed, "demo:beta"), (1, 0));
    assert_eq!(size(&items, ContextKind::SkillUsed, "effort"), (1, 0));
    // the command text of a meta line is not you typing it, and a side chain is the sub-agent's
    assert!(find(&items, ContextKind::SkillUsed, "extra").is_none());
    assert!(find(&items, ContextKind::SkillUsed, "code").is_none());
}

#[test]
fn a_message_that_quotes_a_command_is_not_a_command() {
    // counted on real transcripts: every command line is a string that starts with its tags
    let quoted = serde_json::json!({"type": "user", "isSidechain": false, "message": {
        "role": "user", "content": "why does <command-name>/eye</command-name> print nothing?"}});
    let in_blocks = serde_json::json!({"type": "user", "isSidechain": false, "message": {
        "role": "user", "content": [{"type": "text", "text": "<command-name>/eye</command-name>"}]}});
    assert!(read(&quoted.to_string()).is_empty());
    assert!(read(&in_blocks.to_string()).is_empty());
}

#[test]
fn a_name_that_reads_as_a_path_is_not_kept() {
    let line = |skill: &str| {
        serde_json::json!({"type": "assistant", "isSidechain": false, "message": {"role": "assistant",
            "content": [{"type": "tool_use", "id": "t", "name": "Skill", "input": {"skill": skill}}]}})
            .to_string()
    };
    for bad in ["/home/u/.claude/skills/eye", "../x", "a\\b", "two\nlines"] {
        assert!(read(&line(bad)).is_empty(), "{bad:?}");
    }
    assert_eq!(read(&line("demo:beta")).len(), 1);
}

#[test]
fn a_transcript_without_listings_says_nothing_which_is_not_reported_and_not_zero() {
    let plain = [
        r#"{"type":"user","isSidechain":false,"message":{"role":"user","content":"hello"}}"#,
        r#"{"type":"assistant","isSidechain":false,"message":{"role":"assistant","content":[{"type":"text","text":"hi"}]}}"#,
    ]
    .join("\n");
    assert!(read(&plain).is_empty());
    assert!(read("").is_empty());
}

#[test]
fn words_that_only_name_the_records_are_not_records() {
    // the user line asking what they mean, and a tool result that quotes one
    let lines: Vec<&str> = MAIN.lines().rev().take(2).collect();
    assert!(read(&lines.join("\n")).is_empty());
}

#[test]
fn a_sub_agents_file_counts_the_skills_it_ran_and_leaves_its_own_listing_out() {
    let items = read_with(true, SUB);
    assert_eq!(items.len(), 1);
    assert_eq!(size(&items, ContextKind::SkillUsed, "code"), (2, 0));
}

#[test]
fn a_whole_file_is_read_by_the_path_it_has() {
    let t = tempfile::tempdir().unwrap();
    let main = t.path().join("s.jsonl");
    std::fs::create_dir(t.path().join("subagents")).unwrap();
    let sub = t.path().join("subagents/agent-1.jsonl");
    std::fs::write(&main, MAIN).unwrap();
    std::fs::write(&sub, SUB).unwrap();
    assert_eq!(read_context(&main).unwrap(), read(MAIN));
    assert_eq!(read_context(&sub).unwrap(), read_with(true, SUB));
}

/// A read that stops at any line and goes on from there, added by the core, is what one read of
/// the whole file is: whether the file is read in two goes or a line at a time.
#[test]
fn every_split_of_the_file_adds_up_to_the_whole_read() {
    let lines: Vec<&str> = MAIN.lines().collect();
    let whole = read(MAIN);
    for at in 1..lines.len() {
        let (a, b) = lines.split_at(at);
        let got = added(vec![read(&a.join("\n")), read(&b.join("\n"))]);
        assert_eq!(got, whole, "split after line {at}");
    }
    let each = added(lines.iter().map(|l| read(l)).collect());
    assert_eq!(each, whole, "one line at a time");
}
