use super::live::card_of;
use super::*;

#[test]
fn the_scan_finds_the_sessions_a_person_has_and_leaves_the_rest() {
    let mut w = world();
    let st = w.scan();
    assert_eq!(
        (st.files_seen, st.files_parsed),
        (6, 6),
        "A, B, E and F, and the two real ones"
    );
    for id in [A, B, E, F, R1, R2] {
        assert_eq!(w.session(id).agent, "codex", "{id}");
        assert_eq!(w.session(id).transcript_state.as_deref(), Some("present"));
    }
    assert!(
        w.db.session_by_id(C).unwrap().is_none(),
        "a codex exec run is hidden, as in Codex's own picker"
    );
    assert!(
        w.db.session_by_id(D).unwrap().is_none(),
        "a sub-agent is not a card"
    );
    // a second scan reads nothing
    assert_eq!(w.scan().files_parsed, 0);
}

#[test]
fn a_paginated_session_is_read_in_full() {
    let mut w = world();
    w.scan();
    let s = w.session(A);
    assert_eq!(
        s.title.as_deref(),
        Some("Fix the flaky retry loop, see APP-123")
    );
    assert_eq!(s.title_source.as_deref(), Some("prompt"));
    assert_eq!(
        s.first_prompt.as_deref(),
        Some("Fix the flaky retry loop, see APP-123")
    );
    assert_eq!((s.prompt_count, s.reply_count), (2, 3));
    assert_eq!(
        s.cwd.as_deref(),
        Some("/Users/you/code/app/server"),
        "the folder of the last turn, where a resume belongs"
    );
    assert_eq!(s.git_branch.as_deref(), Some("APP-123-retry"));
    assert_eq!(s.project_dir.as_deref(), Some("2026-11"));
    assert_eq!(s.last_assistant_text.as_deref(), Some("Added the entry."));
    assert_eq!(
        s.last_user_text.as_deref(),
        Some("Yes, add the changelog entry")
    );
    let at = |t: &str| agent_eye::util::iso_to_ms(t);
    assert_eq!(
        (s.started_at, s.last_activity_at),
        (
            at("2026-11-09T14:03:11.482Z"),
            at("2026-11-09T14:10:05.300Z")
        )
    );

    let outs = w.db.outputs_for(A).unwrap();
    let values = |kind: &str| -> Vec<String> {
        outs.iter()
            .filter(|o| o.kind == kind)
            .map(|o| o.value.clone())
            .collect()
    };
    assert_eq!(
        values("commit"),
        ["3f2c1ab"],
        "the commit that failed is not one"
    );
    assert_eq!(values("pr"), ["https://github.com/org/app/pull/42"]);
    assert_eq!(values("jira"), ["APP-123"]);
    let mut folders = values("folder");
    folders.sort();
    assert_eq!(
        folders,
        [
            "/Users/you/code/app/server",
            "/Users/you/code/app/server/tests"
        ],
        "the folders of the files the patch changed"
    );
}

/// What the summary excerpt and the conversation of a session say, to check that no source of the
/// model's own programs is in them.
fn what_is_shown(w: &World, id: &str) -> String {
    let agents = w.agents();
    let s = w.session(id);
    let agent = agents.of_session(&s).unwrap();
    let mut shown = summarize::build_excerpt(&w.db, agent.as_ref(), &s)
        .unwrap()
        .text;
    for m in conversation::read(&s, &w.paths, agent.as_ref()).unwrap() {
        shown.push_str(&m.text);
    }
    shown
}

/// Real rollouts of Codex 0.167 (`tests/fixtures/codex-home/sessions/2026/11/10`, with the paths
/// and ids made up): every tool runs through code mode, so the model's own record of a call is a
/// JavaScript program, and what ran is in the `item_completed` items next to it.
#[test]
fn a_real_session_is_read_from_its_items_not_from_the_programs() {
    let mut w = world();
    w.scan();
    let s = w.session(R1);
    assert_eq!(
        s.first_prompt.as_deref(),
        Some("Look at calc.py and add a subtract function next to add, then tell me in one sentence what you changed.")
    );
    assert_eq!(
        s.title.as_deref(),
        Some("Look at calc.py and add a subtract function next to add, then tell me in one sen"),
        "the first prompt, cut to a title"
    );
    assert_eq!(s.title_source.as_deref(), Some("prompt"));
    assert_eq!((s.prompt_count, s.reply_count), (1, 2));
    assert_eq!(s.cwd.as_deref(), Some("/Users/you/code/demo"));
    assert_eq!(s.git_branch.as_deref(), Some("master"));
    assert_eq!(s.project_dir.as_deref(), Some("2026-11"));
    assert_eq!(
        s.last_assistant_text.as_deref(),
        Some("Added `subtract(a, b)` beside `add`; it returns `a - b`.")
    );

    // 44924 tokens: 44759 in (37120 of them from the cache) and 165 out
    let t = s.tokens.unwrap();
    assert_eq!(
        (t.input, t.cache_read, t.cache_write, t.output),
        (7_639, 37_120, 0, 165)
    );
    assert_eq!(t.total(), 44_924);
    let t2 = w.session(R2).tokens.unwrap();
    assert_eq!(
        (t2.input, t2.cache_read, t2.output),
        (75_195 - 66_688, 66_688, 398)
    );

    // the change to calc.py is a folder output, once though the file records it twice
    let outs = w.db.outputs_for(R1).unwrap();
    let kinds: Vec<(&str, &str)> = outs
        .iter()
        .map(|o| (o.kind.as_str(), o.value.as_str()))
        .collect();
    assert_eq!(kinds, [("folder", "/Users/you/code/demo")]);
    let kinds2: Vec<String> =
        w.db.outputs_for(R2)
            .unwrap()
            .iter()
            .map(|o| format!("{} {}", o.kind, o.value))
            .collect();
    assert_eq!(kinds2, ["folder /Users/you/code/demo"]);

    // one prompt and a change: worth a card, not the archive
    assert_eq!(card_of(&w, R1).0, "paused");
    assert_eq!(card_of(&w, R2).0, "paused");

    // the conversation counts what ran (a read and a patch), not the two programs and their outputs
    let agents = w.agents();
    let agent = agents.of_session(&s).unwrap();
    let all = conversation::read(&s, &w.paths, agent.as_ref()).unwrap();
    let got: Vec<(&str, u32)> = all.iter().map(|m| (m.role, m.tools)).collect();
    assert_eq!(got, [("user", 0), ("assistant", 2)]);
    let all2 = conversation::read(&w.session(R2), &w.paths, agent.as_ref()).unwrap();
    assert_eq!(all2[1].tools, 4, "a search, two reads and a patch");

    // the summary's tail says what was run and changed
    let ex = summarize::build_excerpt(&w.db, agent.as_ref(), &s).unwrap();
    for want in [
        "[user] Look at calc.py and add a subtract function",
        "> $ sed -n '1,200p' calc.py\n",
        "> edit /Users/you/code/demo/calc.py\n",
        "[assistant] Added `subtract(a, b)` beside `add`; it returns `a - b`.",
    ] {
        assert!(ex.text.contains(want), "{want}\n{}", ex.text);
    }
    let ex2 = summarize::build_excerpt(&w.db, agent.as_ref(), &w.session(R2)).unwrap();
    for want in [
        "> $ rg --files -g 'calc.py' -g 'AGENTS.md'\n",
        "> $ cat calc.py\n",
        "> edit /Users/you/code/demo/calc.py\n",
    ] {
        assert!(ex2.text.contains(want), "{want}\n{}", ex2.text);
    }
    for id in [R1, R2] {
        let shown = what_is_shown(&w, id);
        for js in [
            "await ",
            "tools.",
            "const r ",
            "text(r",
            "max_output_tokens",
        ] {
            assert!(!shown.contains(js), "{id}: {js}\n{shown}");
        }
    }

    // a session that is not open resumes in its folder
    let agents = w.agents();
    assert_eq!(
        agents.resume_line(&s).as_deref(),
        Some(format!("cd '/Users/you/code/demo' && codex resume {R1}").as_str())
    );
}

#[test]
fn tokens_are_the_last_total_and_sub_agents_are_counted_apart() {
    let mut w = world();
    w.scan();
    let t = w.session(A).tokens.unwrap();
    // the last total of the thread (20000 in, 15000 of them cached, 1500 out), not a sum of the two
    assert_eq!(
        (t.input, t.cache_read, t.cache_write, t.output),
        (5_000, 15_000, 0, 1_500)
    );
    assert_eq!(t.subagents_total, 3_200, "the sub-agent's own thread total");
    let b = w.session(B).tokens.unwrap();
    assert_eq!((b.input, b.cache_read, b.output), (300, 100, 80));
    let streams = w.db.streams_for(A).unwrap();
    let child = streams
        .iter()
        .find(|s| s.kind == "child")
        .expect("the sub-agent is a child stream");
    assert_eq!(
        (
            child.key.as_str(),
            child.title.as_deref(),
            child.detail.as_deref(),
            child.status.as_deref()
        ),
        (D, Some("Hume"), Some("explorer"), Some("done"))
    );
}

#[test]
fn a_legacy_session_has_its_ide_context_stripped_and_its_rename_as_the_title() {
    let mut w = world();
    w.scan();
    let s = w.session(B);
    assert_eq!(
        s.title.as_deref(),
        Some("Docs cleanup"),
        "from session_index.jsonl"
    );
    assert_eq!(s.title_source.as_deref(), Some("custom"));
    assert_eq!(
        s.first_prompt.as_deref(),
        Some("Tidy the docs index and fix broken links")
    );
    assert_eq!((s.prompt_count, s.reply_count), (2, 2));
    assert_eq!(s.cwd.as_deref(), Some("/Users/you/code/docs"));
    assert_eq!(s.git_branch, None, "a legacy session has no git info");
}

#[test]
fn a_rename_changes_the_title_though_the_rollout_did_not_change() {
    let mut w = world();
    w.scan();
    assert_eq!(w.session(A).title_source.as_deref(), Some("prompt"));
    append(
        &w.dir.join("session_index.jsonl"),
        &format!(
            "{}\n",
            json!({"id": A, "thread_name": "Retry work", "updated_at": "2026-11-10T08:00:00.000Z"})
        ),
    );
    // a rename touches session_index.jsonl, so the named sessions are read again (A among them)
    assert!(w.scan().files_parsed >= 1);
    assert_eq!(w.session(A).title.as_deref(), Some("Retry work"));
    assert_eq!(w.session(A).title_source.as_deref(), Some("custom"));
    assert_eq!(w.session(A).prompt_count, 2, "nothing was counted twice");
    // taking the name away gives the prompt back
    append(
        &w.dir.join("session_index.jsonl"),
        &format!(
            "{}\n",
            json!({"id": A, "thread_name": "", "updated_at": "2026-11-10T09:00:00.000Z"})
        ),
    );
    assert!(w.scan().files_parsed >= 1);
    assert_eq!(
        w.session(A).title.as_deref(),
        Some("Fix the flaky retry loop, see APP-123")
    );
}

#[test]
fn an_archived_session_is_a_session_too() {
    let mut w = world();
    w.scan();
    let s = w.session(F);
    assert!(s
        .transcript_path
        .as_deref()
        .unwrap()
        .contains("archived_sessions/rollout-2026-10-30"));
    assert_eq!(s.project_dir.as_deref(), Some("2026-10"));
    assert_eq!(
        s.first_prompt.as_deref(),
        Some("Port the old billing script to Python 3")
    );
    // a session Codex archives later keeps its row: the file only moves
    let live = w.rollout(A);
    let name = live.file_name().unwrap().to_owned();
    std::fs::create_dir_all(w.dir.join("archived_sessions")).unwrap();
    std::fs::rename(&live, w.dir.join("archived_sessions").join(name)).unwrap();
    w.scan();
    let a = w.session(A);
    assert!(a
        .transcript_path
        .as_deref()
        .unwrap()
        .contains("archived_sessions"));
    assert_eq!(a.transcript_state.as_deref(), Some("present"));
    assert_eq!(
        a.prompt_count, 2,
        "read again from the new place, not added"
    );
}

#[test]
fn search_finds_what_was_said_and_not_what_was_injected() {
    let mut w = world();
    w.scan();
    assert_eq!(hits(&w.db, "retry"), [A]);
    assert_eq!(hits(&w.db, "jittered"), [E]);
    assert_eq!(hits(&w.db, "changelog"), [A]);
    assert_eq!(hits(&w.db, "quickstart"), [B]);
    assert_eq!(hits(&w.db, "billing"), [F]);
    assert!(
        hits(&w.db, "linter").is_empty(),
        "AGENTS.md is injected, not said"
    );
    assert!(hits(&w.db, "environment_context").is_empty());
    assert!(
        hits(&w.db, "SECRET-COMPACTION-TEXT").is_empty(),
        "a compaction is not text"
    );
    assert!(hits(&w.db, "summary").is_empty());
    assert!(
        hits(&w.db, "repo").is_empty(),
        "the exec run's words are not indexed"
    );
}

#[test]
fn a_session_that_grows_is_read_on_from_where_it_stopped() {
    let mut w = world();
    let path = w.rollout(A);
    let full = std::fs::read_to_string(&path).unwrap();
    let split = full
        .match_indices('\n')
        .map(|(i, _)| i + 1)
        .find(|&i| {
            full[i..].contains("\"turn_id\":\"t2\"")
                && full[i..].starts_with('{')
                && full[i..]
                    .lines()
                    .next()
                    .unwrap()
                    .contains("\"turn_id\":\"t2\"")
        })
        .unwrap();
    let (turn1, turn2) = full.split_at(split);
    // turn 1, and the first bytes of the next line (it is still being written)
    let partial = &turn2[..40];
    std::fs::write(&path, format!("{turn1}{partial}")).unwrap();
    w.scan();
    let s = w.session(A);
    assert_eq!((s.prompt_count, s.reply_count), (1, 2));
    assert_eq!(s.cwd.as_deref(), Some("/Users/you/code/app"));
    let t = s.tokens.unwrap();
    assert_eq!((t.input, t.cache_read, t.output), (4_000, 8_000, 900));
    assert!(!hits(&w.db, "yes").contains(&A.to_string()));
    let cursor = w.db.cursor_get(&path.to_string_lossy()).unwrap().unwrap();
    assert_eq!(
        cursor.marker,
        turn1.len().to_string(),
        "the half line is left for later"
    );

    // the line is finished and turn 2 follows, in another folder
    std::fs::write(&path, &full).unwrap();
    let st = w.scan();
    assert_eq!(st.files_parsed, 1);
    let s = w.session(A);
    assert_eq!(
        (s.prompt_count, s.reply_count),
        (2, 3),
        "nothing counted twice"
    );
    assert_eq!(s.cwd.as_deref(), Some("/Users/you/code/app/server"));
    let t = s.tokens.unwrap();
    assert_eq!(
        (t.input, t.cache_read, t.output),
        (5_000, 15_000, 1_500),
        "the new total replaces the old one, it is not added to it"
    );
    assert!(
        hits(&w.db, "yes").contains(&A.to_string()),
        "what turn 2 said is searchable now"
    );
}

#[test]
fn a_session_that_only_gained_lines_does_not_start_again() {
    let mut w = world();
    w.scan();
    let path = w.rollout(E);
    let marker_before =
        w.db.cursor_get(&path.to_string_lossy())
            .unwrap()
            .unwrap()
            .marker;
    append(
        &path,
        &format!(
            "{}\n",
            json!({"timestamp": "2026-11-09T18:05:00.000Z", "ordinal": 4, "type": "event_msg",
                   "payload": {"type": "item_completed", "turn_id": "e1",
                               "item": {"type": "AgentMessage", "id": "m9", "phase": "final_answer",
                                        "content": [{"type": "Text", "text": "Jitter added; tests pass."}]}}})
        ),
    );
    w.scan();
    let s = w.session(E);
    assert_eq!((s.prompt_count, s.reply_count), (1, 1));
    let marker_after =
        w.db.cursor_get(&path.to_string_lossy())
            .unwrap()
            .unwrap()
            .marker;
    assert!(marker_after.parse::<u64>().unwrap() > marker_before.parse::<u64>().unwrap());
    assert_eq!(hits(&w.db, "jitter"), [E]);
}

#[test]
fn a_rollout_that_shrank_is_read_again_from_the_start() {
    let mut w = world();
    w.scan();
    assert!(hits(&w.db, "yes").contains(&A.to_string()));
    let path = w.rollout(A);
    let full = std::fs::read_to_string(&path).unwrap();
    let turn1: String = full
        .lines()
        .take_while(|l| !l.contains("\"turn_id\":\"t2\""))
        .map(|l| format!("{l}\n"))
        .collect();
    std::fs::write(&path, turn1).unwrap();
    w.scan();
    let s = w.session(A);
    assert_eq!((s.prompt_count, s.reply_count), (1, 2));
    assert!(
        !hits(&w.db, "yes").contains(&A.to_string()),
        "the words that are gone are not found"
    );
    let t = s.tokens.unwrap();
    assert_eq!((t.input, t.output), (4_000, 900));
}

#[test]
fn garbage_and_unknown_lines_do_not_stop_a_read() {
    let mut w = empty();
    let dir = w.dir.join("sessions/2026/11/09");
    std::fs::create_dir_all(&dir).unwrap();
    let id = "019a7000-0000-7000-8000-000000000001";
    let text = [
        json!({"timestamp": "2026-11-09T10:00:00.000Z", "type": "session_meta", "payload": {"id": id, "cwd": "/w/x", "source": "cli"}}).to_string(),
        "{not json".to_string(),
        json!({"timestamp": "2026-11-09T10:00:01.000Z", "type": "from_the_future", "payload": {"x": 1}}).to_string(),
        json!({"timestamp": "2026-11-09T10:00:02.000Z", "type": "event_msg", "payload": {"type": "user_message", "message": "still reads this one"}}).to_string(),
        "[1,2,3]".to_string(),
    ]
    .join("\n")
        + "\n";
    std::fs::write(
        dir.join(format!("rollout-2026-11-09T11-00-00-{id}.jsonl")),
        text,
    )
    .unwrap();
    w.scan();
    let s = w.session(id);
    assert_eq!((s.prompt_count, s.cwd.as_deref()), (1, Some("/w/x")));
}

#[test]
fn the_conversation_and_the_summary_tail_are_the_real_exchange() {
    let mut w = world();
    w.scan();
    let agents = w.agents();
    let s = w.session(A);
    let agent = agents.of_session(&s).unwrap();
    let all = conversation::read(&s, &w.paths, agent.as_ref()).unwrap();
    let got: Vec<(&str, &str, u32)> = all
        .iter()
        .map(|m| (m.role, m.text.as_str(), m.tools))
        .collect();
    assert_eq!(
        got,
        [
            ("user", "Fix the flaky retry loop, see APP-123", 0),
            (
                "assistant",
                "I'll look at the retry code first.\n\nDone. I opened https://github.com/org/app/pull/42 for review. Want me to also add a changelog entry?",
                4
            ),
            ("user", "Yes, add the changelog entry", 0),
            ("assistant", "Added the entry.", 0),
        ]
    );
    let ex = summarize::build_excerpt(&w.db, agent.as_ref(), &s).unwrap();
    for want in [
        "[user] Fix the flaky retry loop, see APP-123",
        "> $ rg -n retry server",
        "> edit /Users/you/code/app/server/retry.py, /Users/you/code/app/server/tests/test_retry.py",
        "> $ git add -A && git commit -m \"Fix retry loop\"",
        "> error: exit 1 nothing to commit, working tree clean",
        "[assistant] Added the entry.",
        "## Sub-agents\n- Hume (done)",
    ] {
        assert!(ex.text.contains(want), "{want}\n{}", ex.text);
    }
    assert!(!ex.text.contains("AGENTS.md") && !ex.text.contains("environment_context"));
    assert!(ex.system.contains("Codex session"), "{}", ex.system);
    // the compaction is a note in the tail of a session that has one, and its text is not
    let b = w.session(B);
    let ex = summarize::build_excerpt(&w.db, agent.as_ref(), &b).unwrap();
    assert!(ex.text.contains("> context compacted"), "{}", ex.text);
    assert!(!ex.text.contains("SECRET-COMPACTION-TEXT"));
}

#[test]
fn resume_and_fork_run_codex_in_the_last_folder() {
    let w = {
        let mut w = world();
        w.scan();
        w
    };
    let agents = w.agents();
    let s = w.session(A);
    assert_eq!(
        agents.resume_line(&s).as_deref(),
        Some(format!("cd '/Users/you/code/app/server' && codex resume {A}").as_str())
    );
    assert_eq!(
        agents.fork_line(&s).as_deref(),
        Some(format!("cd '/Users/you/code/app/server' && codex fork {A}").as_str())
    );
    let rt = tokio::runtime::Runtime::new().unwrap();
    let app = w.app();
    let card = rt.block_on(call(&app, "GET", &format!("/api/cards/{A}"), None));
    assert_eq!(card["agent"], "codex");
    assert_eq!(card["agent_name"], "Codex");
    assert_eq!(
        card["resume_cmd"],
        format!("cd '/Users/you/code/app/server' && codex resume {A}")
    );
    let plan = rt.block_on(call(
        &app,
        "POST",
        &format!("/api/cards/{A}/resume"),
        Some(json!({"dry_run": true, "fork": true})),
    ));
    assert_eq!(
        plan["command"],
        format!("cd '/Users/you/code/app/server' && codex fork {A}")
    );
    let agents_api = rt.block_on(call(&app, "GET", "/api/agents", None));
    assert_eq!(
        agents_api,
        json!({"agents": [{"id": "codex", "name": "Codex CLI", "short": "Codex", "default": true}]})
    );
}

#[test]
fn the_archive_keeps_a_rollout_and_puts_it_back_where_it_was() {
    let mut w = world();
    w.scan();
    let agents = w.agents();
    let path = w.rollout(A);
    let original = std::fs::read(&path).unwrap();
    let Archived::Copied(bytes) = archive::archive_session(&w.db, &w.paths, &agents, A).unwrap()
    else {
        panic!("not copied");
    };
    assert!(bytes > 0);
    let copy = w
        .paths
        .home
        .join(format!("archive/@codex/2026-11/{A}.jsonl.zst"));
    assert!(copy.is_file(), "{}", copy.display());
    // Codex deletes the session: it is read from the copy, then restored to its own place
    std::fs::remove_file(&path).unwrap();
    w.scan();
    assert_eq!(w.session(A).transcript_state.as_deref(), Some("archived"));
    let s = w.session(A);
    let agent = agents.of_session(&s).unwrap();
    let all = conversation::read(&s, &w.paths, agent.as_ref()).unwrap();
    assert_eq!(all.len(), 4);
    let back = archive::restore(&w.db, &w.paths, &agents, A).unwrap();
    assert_eq!(back, path);
    assert_eq!(std::fs::read(&path).unwrap(), original);
    w.scan();
    assert_eq!(w.session(A).transcript_state.as_deref(), Some("present"));
}

#[test]
fn a_session_says_where_codex_was_started() {
    let mut w = world();
    w.scan();
    let of = |id: &str| {
        let s = w.session(id);
        (s.origin, s.origin_raw)
    };
    let t = |o: &str, r: &str| (Some(o.to_string()), Some(r.to_string()));
    assert_eq!(of(A), t("terminal", "codex_cli_rs/cli"));
    assert_eq!(of(B), t("terminal", "codex_cli_rs/cli"));
    assert_eq!(of(R1), t("terminal", "codex-tui/cli"));
    // the source says it came from the editor, whatever the originator
    assert_eq!(of(R2), t("ide", "codex-tui/vscode"));
}
