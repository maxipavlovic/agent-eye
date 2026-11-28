use super::*;

pub(super) fn finder() -> (World, String, String) {
    let w = World::new();
    let a = w.session(
        1,
        "Retry failed webhook deliveries",
        &w.dir("payments-api"),
        Some("needs_you"),
        30,
    );
    let b = w.session(
        2,
        "Fix stale tokens in the account store",
        &w.dir("auth-service"),
        Some("done"),
        90,
    );
    w.db()
        .conn
        .execute("UPDATE session SET origin='night' WHERE id=?1", [&b])
        .unwrap();
    (w, a, b)
}

#[test]
fn find_ranks_by_words_filters_and_prints_json() {
    let (w, a, _) = finder();
    let out = w.ok(&["find", "webhook"]);
    assert!(out.contains("Retry failed webhook deliveries"), "{out}");
    assert!(!out.contains("stale tokens"), "{out}");
    let none = w.ok(&["find", "zzzzqqqq"]);
    assert!(!none.contains("Retry"), "{none}");
    let j = w.json(&["find", "tokens", "--json"]);
    assert_eq!(j.as_array().unwrap().len(), 1);
    assert!(j[0].to_string().contains("stale tokens"));
    // score keeps 0.2's lower-is-better order; relevance is the same number turned around
    let relevance = j[0]["relevance"].as_f64().unwrap();
    assert!(relevance > 0.0, "{}", j[0]);
    assert_eq!(j[0]["score"].as_f64().unwrap(), -relevance);
    assert_eq!(
        w.json(&["find", "failed", "--json", "--limit", "1"])
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert!(w.ok(&["find", &a[..8]]).contains("Retry failed"));
}

#[test]
fn ls_filters_by_column_and_origin_and_hide_takes_a_session_off_it() {
    let (w, a, b) = finder();
    let ls = |args: &[&str]| -> Vec<String> {
        let mut v = vec!["ls", "--json"];
        v.extend_from_slice(args);
        w.json(&v)
            .as_array()
            .unwrap()
            .iter()
            .map(|r| r["id"].as_str().unwrap().to_string())
            .collect()
    };
    assert_eq!(ls(&[]).len(), 2);
    assert_eq!(ls(&["--column", "needs_you"]), vec![a.clone()]);
    assert_eq!(ls(&["--column", "done"]), vec![b.clone()]);
    assert_eq!(ls(&["--origin", "night"]), vec![b.clone()]);
    assert_eq!(ls(&["--limit", "1"]).len(), 1);
    w.ok(&["hide", &a[..8]]);
    assert_eq!(ls(&[]), vec![b.clone()]);
    assert_eq!(ls(&["--all"]).len(), 2);
    w.ok(&["unhide", &a[..8]]);
    assert_eq!(ls(&[]).len(), 2);
    assert!(!w.err(&["ls", "--column", "nowhere"]).is_empty());
}

#[test]
fn show_prints_a_session_as_text_json_and_conversation() {
    let (w, a, _) = finder();
    let text = w.ok(&["show", &a]);
    assert!(text.contains("Retry failed webhook deliveries"), "{text}");
    assert!(text.contains("needs_you"), "{text}");
    assert!(text.contains("claude --resume"), "{text}");
    let j = w.json(&["show", &a[..10], "--json"]);
    assert_eq!(j["id"], a.as_str());
    assert!(w.err(&["show", "ffffffff"]).contains("no session"));
    // a transcript makes the conversation readable; secrets are masked
    let t = w.root.join("claude/projects/-p/t.jsonl");
    std::fs::create_dir_all(t.parent().unwrap()).unwrap();
    std::fs::write(
        &t,
        format!(
            "{}\n{}\n",
            serde_json::json!({"type":"user","timestamp":"2026-11-01T10:00:00.000Z","cwd":"/x","sessionId":a,"message":{"content":"first question"}}),
            serde_json::json!({"type":"assistant","timestamp":"2026-11-01T10:00:05.000Z","cwd":"/x","sessionId":a,"message":{"content":[{"type":"text","text":"the answer uses ghp_AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA"}]}})
        ),
    )
    .unwrap();
    w.db()
        .conn
        .execute(
            "UPDATE session SET transcript_path=?2, transcript_state='present' WHERE id=?1",
            params![a, t.display().to_string()],
        )
        .unwrap();
    let conv = w.ok(&["show", &a, "--conversation", "-n", "5"]);
    assert!(
        conv.contains("first question") && conv.contains("the answer"),
        "{conv}"
    );
    assert!(!conv.contains("ghp_AAAA"), "{conv}");
}

#[test]
fn pick_without_a_screen_lists_ranks_and_prints_the_resume_command() {
    let (w, a, b) = finder();
    let list = w.ok(&["pick", "--filter", "webhook"]);
    assert!(list.contains("Retry failed webhook deliveries"), "{list}");
    assert!(!list.contains("stale"), "{list}");
    let all = w.ok(&["pick", "--filter", "", "--limit", "1", "--no-scan"]);
    assert_eq!(
        all.lines().filter(|l| l.contains("c1e0000")).count(),
        1,
        "{all}"
    );
    let cmd = w.ok(&["pick", "--first", "--print", "stale", "tokens"]);
    assert!(cmd.contains(&format!("claude --resume {b}")), "{cmd}");
    let fork = w.ok(&["pick", "--first", "--print", "--fork", "webhook"]);
    assert!(
        fork.contains("--fork-session") && fork.contains(&a),
        "{fork}"
    );
    assert!(!w
        .err(&["pick", "--first", "--print", "qqqqzzzz"])
        .is_empty());
}
