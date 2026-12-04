use super::*;
use crate::config::Config;
use crate::model::Session;
use std::sync::Arc;

fn session(id: &str) -> Session {
    Session {
        id: id.into(),
        cwd: Some("/work".into()),
        ..Default::default()
    }
}

#[test]
fn a_folder_with_control_characters_gets_no_command_and_a_reason() {
    let agents = Agents::from_vec(vec![Arc::new(claude::Claude::new("/nonexistent".into()))]);
    for bad in [
        "/work/a\nrm -rf ~",
        "/work/a\u{1b}[2J",
        "/work/a\x7f",
        "/work/a\u{85}b",
        "/work/a\tb",
        "/work/a\0b",
    ] {
        let mut s = session("abcd-1234");
        s.cwd = Some(bad.into());
        assert!(agents.resume_line(&s).is_none(), "{bad:?}");
        assert!(agents.fork_line(&s).is_none(), "{bad:?}");
        let why = agents.runnable(&s).unwrap_err();
        assert!(why.contains("control characters"), "{why}");
    }
    // spaces, quotes and non-ASCII letters are fine: they are quoted
    let mut s = session("abcd-1234");
    s.cwd = Some("/work/it's ü".into());
    assert!(agents.resume_line(&s).is_some());
    // the other reasons, in words
    s.cwd = None;
    assert_eq!(
        agents.runnable(&s).unwrap_err(),
        "this session has no known folder"
    );
    let mut s = session("-x-id");
    assert!(agents
        .runnable(&s)
        .unwrap_err()
        .contains("id of this session"));
    s.agent = "gone".into();
    assert!(agents.runnable(&s).unwrap_err().contains("not enabled"));
}

#[test]
fn the_models_offered_for_summaries_start_with_the_default_and_repeat_none() {
    let agents = known(&Config::default());
    let choices = |id: &str| summary_choices(agents.get(id).unwrap().as_ref());
    // Claude Code's three aliases, as `claude --help` gives them
    assert_eq!(choices("claude"), ["haiku", "sonnet", "opus"]);
    // the others list no names of their own: only their default is offered
    for id in ["codex", "agy", "opencode"] {
        let default = agents.get(id).unwrap().default_summary_model();
        assert_eq!(choices(id), [default], "{id}");
    }
    assert_eq!(choices("opencode"), ["free"]);
}

#[test]
fn agent_names_read_as_a_phrase() {
    assert_eq!(Agents::default().names_or(), "your coding agent");
    let one = Agents::from_vec(vec![Arc::new(claude::Claude::new("/x".into()))]);
    assert_eq!(one.names_or(), "Claude Code");
}

#[test]
fn resume_and_fork_lines_refuse_ids_that_could_be_flags_or_paths() {
    let agents = Agents::from_vec(vec![Arc::new(claude::Claude::new("/nonexistent".into()))]);
    assert_eq!(
        agents.resume_line(&session("abcd-1234")).as_deref(),
        Some("cd '/work' && claude --resume abcd-1234")
    );
    assert!(agents.fork_line(&session("abcd-1234")).is_some());
    for bad in [
        "--dangerously-skip-permissions",
        "-x-id",
        "../up",
        "a b c d",
        "x;id",
        "ab",
    ] {
        assert!(agents.resume_line(&session(bad)).is_none(), "{bad}");
        assert!(agents.fork_line(&session(bad)).is_none(), "{bad}");
    }
    // no folder, no line
    let mut s = session("abcd-1234");
    s.cwd = None;
    assert!(agents.resume_line(&s).is_none());
    // an agent that is not enabled gives none either
    assert!(Agents::default()
        .resume_line(&session("abcd-1234"))
        .is_none());
}
