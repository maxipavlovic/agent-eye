use super::*;

/// One session of every shape of question (see `tests/asked.rs`), in `dir`, as a Claude Code
/// transcript. `rename` changes words of it, so two projects can be told apart.
fn asking(w: &World, n: u8, dir: &Path, rename: &[(&str, &str)]) -> String {
    let id = sid(n);
    let mut text = include_str!("../fixtures/claude-asked.jsonl")
        .replace("ffffffff-0000-4000-8000-000000000006", &id);
    text = text.replace("/work/demo", &dir.display().to_string());
    for (from, to) in rename {
        text = text.replace(from, to);
    }
    let file = w.root.join("claude/projects").join(format!("-p{n}"));
    std::fs::create_dir_all(&file).unwrap();
    std::fs::write(file.join(format!("{id}.jsonl")), text).unwrap();
    id
}

/// Run `eye decisions ...` from `dir`.
fn decisions(w: &World, dir: &Path, args: &[&str]) -> String {
    let o = w
        .cmd()
        .current_dir(dir)
        .arg("decisions")
        .args(args)
        .stdin(Stdio::null())
        .output()
        .unwrap();
    assert!(
        o.status.success(),
        "{args:?}: {}",
        String::from_utf8_lossy(&o.stderr)
    );
    String::from_utf8_lossy(&o.stdout).into_owned()
}

/// Two projects with a session each; alpha's is the fixture, beta's talks about vaults.
fn two_projects() -> (World, PathBuf, PathBuf, String, String) {
    let w = World::new();
    // the folders are in a temp folder, which eye leaves out by default (and names `other`)
    std::fs::write(
        w.paths().config_path(),
        "[summary]\nenabled = false\n\n[night]\nenabled = false\n\n[exclude]\ntemp = false\n",
    )
    .unwrap();
    let (alpha, beta) = (w.dir("alpha"), w.dir("beta"));
    let a = asking(&w, 1, &alpha, &[]);
    let b = asking(
        &w,
        2,
        &beta,
        &[("keychain", "vault"), ("OS vault", "A vault")],
    );
    w.ok(&["scan"]);
    (w, alpha, beta, a, b)
}

#[test]
fn decisions_lists_the_log_of_the_folders_project_and_searches_every_project_for_words() {
    let (w, alpha, _, _, _) = two_projects();
    let out = decisions(&w, &alpha, &[]);
    let lines: Vec<&str> = out.lines().collect();
    assert_eq!(lines[0], "other · 4 decisions, 2 open questions", "{out}");
    assert_eq!(lines.len(), 7, "{out}");
    assert!(
        out.contains("picked")
            && out.contains("Where should the demo keep its tokens? → OS keychain"),
        "{out}"
    );
    assert!(
        out.contains("open as of 2 Nov") && out.contains(": Ship the rename in this release?"),
        "{out}"
    );
    // the call you turned down (its note says "not now") is no decision
    assert!(!out.contains("not now"), "{out}");
    // words look in every project, whatever the folder
    let found = decisions(&w, &alpha, &["vault"]);
    assert!(
        found.starts_with("matching \"vault\" · 1 decision, 0 open questions"),
        "{found}"
    );
    assert!(
        found.contains("→ A vault") || found.contains("→ vault"),
        "{found}"
    );
    let both = decisions(&w, &alpha, &["tokens"]);
    assert!(
        both.starts_with("matching \"tokens\" · 2 decisions"),
        "{both}"
    );
    // a project, by its path (the name of one in a temp folder is `other`)
    let beta = decisions(
        &w,
        &alpha,
        &["--project", &w.dir("beta").display().to_string()],
    );
    assert!(
        beta.contains("· 4 decisions, 2 open questions") && beta.contains("vault"),
        "{beta}"
    );
    assert!(!beta.contains("keychain"), "{beta}");
    // a folder that holds no session
    let none = decisions(&w, &w.dir("gamma"), &[]);
    assert!(
        none.contains("· 0 decisions, 0 open questions")
            && none.contains("Nothing logged here yet"),
        "{none}"
    );
}

#[test]
fn decisions_open_json_and_the_lines_come_from_one_function() {
    let (w, alpha, _, a, _) = two_projects();
    let open = decisions(&w, &alpha, &["--open"]);
    assert!(open.starts_with("other · 2 open questions"), "{open}");
    assert_eq!(
        open.lines().filter(|l| l.contains("open as of")).count(),
        2,
        "{open}"
    );
    // the JSON holds the lines the text prints, and the structure behind them
    let text = decisions(&w, &alpha, &[]);
    let j: Value = serde_json::from_str(&decisions(&w, &alpha, &["--json"])).unwrap();
    assert_eq!(j["header"], text.lines().next().unwrap());
    let items = j["items"].as_array().unwrap();
    assert_eq!(items.len(), 6);
    for item in items {
        assert!(
            text.lines().any(|l| l == item["line"].as_str().unwrap()),
            "{item}"
        );
    }
    let picked = items
        .iter()
        .find(|i| i["answer"] == "Next release")
        .unwrap();
    assert_eq!(picked["status"], "picked");
    assert_eq!(picked["note"], "the docs are not ready");
    assert_eq!(picked["session"]["id"], a.as_str());
    assert_eq!(picked["session"]["project"], "other");
    // --limit
    let one = decisions(&w, &alpha, &["--limit", "1"]);
    assert!(one.contains("… and 5 more (--limit)"), "{one}");
    assert!(!w.err(&["decisions", "--limit", "0"]).is_empty());
}

#[test]
fn decisions_leave_out_hidden_sessions_and_a_programs_until_all() {
    let (w, alpha, _, a, b) = two_projects();
    w.ok(&["hide", &a[..8]]);
    assert!(decisions(&w, &alpha, &["tokens"]).starts_with("matching \"tokens\" · 1 decision"));
    assert!(decisions(&w, &alpha, &["tokens", "--all"])
        .starts_with("matching \"tokens\" · 2 decisions"));
    // a session a script started has no questions of yours, with --all too
    w.db()
        .conn
        .execute("UPDATE session SET origin='headless' WHERE id=?1", [&b])
        .unwrap();
    assert!(
        decisions(&w, &alpha, &["tokens", "--all"]).starts_with("matching \"tokens\" · 1 decision")
    );
}

#[test]
fn show_lists_what_the_session_asked_and_keeps_the_rows_out_of_the_stream_lines() {
    let (w, _, _, a, _) = two_projects();
    let shown = w.ok(&["show", &a]);
    assert!(
        shown.contains("asked:    7 questions: 4 answered, 1 turned down, 2 open"),
        "{shown}"
    );
    assert!(
        shown.contains("Where should the demo keep its tokens? → OS keychain"),
        "{shown}"
    );
    assert!(
        shown.contains("What should the first screen show? → turned down"),
        "{shown}"
    );
    assert!(shown.contains("→ no answer yet"), "{shown}");
    assert!(!shown.contains("[asked]"), "{shown}");
    // the JSON keeps every row
    let j = w.json(&["show", &a, "--json"]);
    let kinds: Vec<&str> = j["streams"]
        .as_array()
        .unwrap()
        .iter()
        .map(|s| s["kind"].as_str().unwrap())
        .collect();
    assert_eq!(kinds.iter().filter(|k| **k == "asked").count(), 7);
}

/// What the nightly pass would have stored for alpha's session.
fn stored(w: &World, id: &str) {
    use agent_eye::decisions::items::{put, Item, Kind, Status};
    let item = |kind, key: &str, text: &str, status, quote: &str, at: i64| Item {
        kind,
        key: key.into(),
        text: text.into(),
        quote: quote.into(),
        status,
        at,
    };
    let day = agent_eye::util::DAY_MS;
    let base = 1_793_000_000_000;
    put(
        &w.db().conn,
        id,
        &[
            item(
                Kind::Decision,
                "d1",
                "No password fallback",
                Status::Accepted,
                "drop the fallback",
                base,
            ),
            item(
                Kind::Decision,
                "d2",
                "Single sign-on for teams",
                Status::Deferred,
                "after launch",
                base + day,
            ),
            item(
                Kind::Decision,
                "d2~1",
                "Single sign-on now",
                Status::Superseded,
                "now",
                base - day,
            ),
            item(
                Kind::Question,
                "q1",
                "Who owns the rotation schedule?",
                Status::Open,
                "who owns",
                base + 2 * day,
            ),
            item(
                Kind::Question,
                "q2",
                "Rename the module?",
                Status::Resolved,
                "rename",
                base,
            ),
        ],
    )
    .unwrap();
}

#[test]
fn show_and_decisions_list_what_the_pass_found_and_the_stream_lines_do_not_repeat_it() {
    let (w, alpha, _, a, _) = two_projects();
    stored(&w, &a);
    let shown = w.ok(&["show", &a]);
    assert!(shown.contains("decided:  2 decisions"), "{shown}");
    assert!(shown.contains("accepted  No password fallback"), "{shown}");
    assert!(
        shown.contains("deferred  Single sign-on for teams"),
        "{shown}"
    );
    assert!(shown.contains("open:     1 question"), "{shown}");
    assert!(
        shown.contains("open as of") && shown.contains("Who owns the rotation schedule?"),
        "{shown}"
    );
    for gone in [
        "Single sign-on now",
        "Rename the module?",
        "[decision]",
        "[question]",
    ] {
        assert!(!shown.contains(gone), "{gone}: {shown}");
    }
    // the log has them beside the picks, with the statuses and the open questions
    let log = decisions(&w, &alpha, &[]);
    assert!(
        log.contains("accepted") && log.contains("deferred") && log.contains("picked"),
        "{log}"
    );
    assert!(log.contains("Who owns the rotation schedule?"), "{log}");
    let open = decisions(&w, &alpha, &["--open"]);
    assert!(
        open.contains("Who owns the rotation schedule?") && !open.contains("accepted"),
        "{open}"
    );
    let j: serde_json::Value =
        serde_json::from_str(&decisions(&w, &alpha, &["--json", "after", "launch"])).unwrap();
    assert_eq!(j["items"][0]["source"], "read");
    assert_eq!(j["items"][0]["quote"], "after launch");
}

#[test]
fn decisions_read_runs_the_nightly_pass_now_and_says_what_it_did() {
    let (w, alpha, _, _, _) = two_projects();
    // with summaries off, and with the default model, no session is read, and it says why
    let why = w.err(&["decisions", "--read"]);
    assert!(why.contains("not read: summaries are off"), "{why}");
    std::fs::write(
        w.paths().config_path(),
        "[night]\nenabled = false\n\n[exclude]\ntemp = false\n",
    )
    .unwrap();
    let why = w.err(&["decisions", "--read"]);
    assert!(
        why.contains("not read: Claude Code · ")
            && why.contains("is not a pair that reads sessions"),
        "{why}"
    );
    // a stand-in `claude` that finds one decision in any session
    let fake = w.root.join("bin/claude");
    std::fs::write(
        &fake,
        "#!/bin/sh\necho '{\"structured_output\":{\"decisions\":[{\"text\":\"Keep tokens in the OS keychain\",\"status\":\"accepted\",\"quote\":\"keychain\"}],\"open_questions\":[]}}'\n",
    )
    .unwrap();
    std::fs::write(
        w.paths().config_path(),
        "[summary]\nmodel = \"sonnet\"\n\n[night]\nenabled = false\n\n[exclude]\ntemp = false\n",
    )
    .unwrap();
    assert_eq!(
        w.ok(&["decisions", "--read"]),
        "2 sessions read, 2 items stored\n"
    );
    let log = decisions(&w, &alpha, &[]);
    assert!(
        log.lines()
            .any(|l| l.contains("accepted") && l.contains("Keep tokens in the OS keychain")),
        "{log}"
    );
    // nothing grew since
    assert_eq!(
        w.ok(&["decisions", "--read"]),
        "Nothing new to read: every session is read to its end.\n"
    );
    // it reads; it does not list
    assert!(!w.err(&["decisions", "--read", "tokens"]).is_empty());
}
