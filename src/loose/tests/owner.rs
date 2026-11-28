//! Who owns a process or a container: a session id, the folder and the hour.

use super::*;

#[test]
fn a_session_id_in_the_working_folder_names_the_owner() {
    let fake = Fake {
        procs: vec![proc(
            38090,
            NOW / 1000 - 3600,
            "node /x/server.js",
            "/private/tmp/claude-501/proj/aaaa-1111/scratch",
            &[4321],
        )],
        roots: vec!["/private/tmp/claude-501".into()],
        ..Fake::default()
    };
    let inp = input(vec![sess("aaaa-1111", "/Users/zed/code/a", NOW)], &[]);
    let found = find(&inp, &fake, NOW);
    assert_eq!(found.len(), 1);
    let f = &found[0];
    assert_eq!(
        (f.session_id.as_str(), f.kind),
        ("aaaa-1111", Kind::Process)
    );
    assert_eq!(f.key, format!("proc:38090:{}", NOW / 1000 - 3600));
    assert_eq!(
        f.confirm().unwrap(),
        "Stop node server.js (pid 38090, port 4321)?"
    );
    assert!(f.line.contains("port 4321") && f.line.ends_with("ago"));
}

#[test]
fn the_folder_and_the_hour_name_the_owner_and_most_events_wins() {
    let start = NOW / 1000 - 5 * 3600;
    let hour = worked::hour_of(start * 1000);
    let fake = Fake {
        procs: vec![proc(
            7,
            start,
            "python3 -m http.server 8000",
            "/Users/zed/code/a/web",
            &[8000],
        )],
        ..Fake::default()
    };
    let inp = input(
        vec![
            sess("s-quiet", "/Users/zed/code/a", NOW - 1),
            sess("s-busy", "/Users/zed/code/a", NOW - 2),
            sess("s-other-hour", "/Users/zed/code/a", NOW),
            sess("s-elsewhere", "/Users/zed/code/b", NOW),
        ],
        &[
            ("s-quiet", hour, 2),
            ("s-busy", hour, 9),
            ("s-other-hour", hour + 1, 50),
            ("s-elsewhere", hour, 99),
        ],
    );
    let found = find(&inp, &fake, NOW);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].session_id, "s-busy");
    // nobody worked in that hour: not listed
    let inp = input(
        vec![sess("s-x", "/Users/zed/code/a", NOW)],
        &[("s-x", hour + 3, 5)],
    );
    assert!(find(&inp, &fake, NOW).is_empty());
    // a session folder that is the home folder claims nothing
    let inp = input(
        vec![sess("s-home", "/Users/zed", NOW)],
        &[("s-home", hour, 5)],
    );
    assert!(find(&inp, &fake, NOW).is_empty());
}

#[test]
fn agents_shells_editors_and_helpers_are_never_listed() {
    let start = NOW / 1000 - 3600;
    let hour = worked::hour_of(start * 1000);
    let dir = "/Users/zed/code/a";
    let fake = Fake {
        procs: vec![
            proc(1, start, "/opt/homebrew/bin/claude --resume x", dir, &[]),
            proc(2, start, "codex resume y", dir, &[]),
            proc(3, start, "-zsh", dir, &[]),
            proc(4, start, "/Users/zed/.local/bin/eye daemon", dir, &[7420]),
            proc(5, start, "nvim notes.md", dir, &[]),
            proc(
                6,
                start,
                "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
                dir,
                &[9222],
            ),
            proc(7, start, "npx @modelcontextprotocol/server-x mcp", dir, &[]),
            proc(8, start, "rust-analyzer", dir, &[]),
            proc(9, start, "sleep 600", dir, &[]),
        ],
        ..Fake::default()
    };
    let inp = input(vec![sess("s1", dir, NOW)], &[("s1", hour, 3)]);
    let found = find(&inp, &fake, NOW);
    let pids: Vec<&str> = found.iter().map(|f| f.key.as_str()).collect();
    assert_eq!(pids.len(), 1, "{pids:?}");
    assert!(pids[0].starts_with("proc:9:"));
    assert!(found[0].line.starts_with("sleep (pid 9) is still running"));
}

#[test]
fn a_container_is_owned_through_its_compose_folder_or_a_bind_mount() {
    let created = NOW / 1000 - 7200;
    let hour = worked::hour_of(created * 1000);
    let web = Docker {
        id: "a".repeat(64),
        name: "web".into(),
        image: "nginx".into(),
        created,
        workdir: Some("/Users/zed/code/a".into()),
        mounts: vec![],
    };
    let db_box = Docker {
        id: "b".repeat(64),
        name: "db".into(),
        image: "postgres".into(),
        created,
        workdir: None,
        mounts: vec!["/Users/zed/code/c/data".into()],
    };
    let stranger = Docker {
        id: "c".repeat(64),
        name: "other".into(),
        image: "redis".into(),
        created,
        workdir: Some("/Users/zed/code/zzz".into()),
        mounts: vec![],
    };
    let fake = Fake {
        boxes: vec![web, db_box, stranger],
        ..Fake::default()
    };
    let inp = input(
        vec![
            sess("s-a", "/Users/zed/code/a", NOW),
            sess("s-c", "/Users/zed/code/c", NOW),
        ],
        &[("s-a", hour, 1), ("s-c", hour, 1)],
    );
    let found = find(&inp, &fake, NOW);
    let by: Vec<(&str, &str)> = found
        .iter()
        .map(|f| (f.session_id.as_str(), f.kind.as_str()))
        .collect();
    assert_eq!(by, vec![("s-a", "container"), ("s-c", "container")]);
    assert!(found[0]
        .confirm()
        .unwrap()
        .starts_with("Stop container web (aaaaaaaaaaaa)"));
}

#[test]
fn docker_ps_json_is_read() {
    let line = r#"{"ID":"abc123","Names":"web","Image":"nginx","Labels":"a=b,com.docker.compose.project.working_dir=/w/x,c=d","Mounts":"vol1,/host/dir","CreatedAt":"2026-11-21 10:00:00 +0100 CET"}"#;
    let c = &parse_docker_ps(&format!("{line}\nnot json\n"))[0];
    assert_eq!(c.workdir.as_deref(), Some("/w/x"));
    assert_eq!(c.mounts, vec!["/host/dir".to_string()]);
    assert_eq!(c.created, 1_795_251_600);
}

#[test]
fn a_process_says_once_how_long_ago_it_started_and_just_now_when_it_did() {
    let dir = "/Users/zed/code/a";
    let (old, fresh) = (NOW / 1000 - 360, NOW / 1000 - 10);
    let fake = Fake {
        procs: vec![
            proc(1, old, "node old.js", dir, &[3000]),
            proc(2, fresh, "node fresh.js", dir, &[3001]),
        ],
        ..Fake::default()
    };
    let inp = input(
        vec![sess("s1", dir, NOW)],
        &[
            ("s1", worked::hour_of(old * 1000), 3),
            ("s1", worked::hour_of(fresh * 1000), 3),
        ],
    );
    let lines: Vec<String> = find(&inp, &fake, NOW).into_iter().map(|f| f.line).collect();
    assert_eq!(lines.len(), 2, "{lines:?}");
    assert!(
        lines.iter().any(|l| l.ends_with("started 6m ago")),
        "{lines:?}"
    );
    assert!(
        lines.iter().any(|l| l.ends_with("started just now")),
        "{lines:?}"
    );
}

#[test]
fn a_container_says_once_how_long_ago_it_was_created_and_just_now_when_it_was() {
    let dir = "/Users/zed/code/a";
    let (old, fresh) = (NOW / 1000 - 360, NOW / 1000 - 10);
    let boxed = |id: &str, name: &str, created: i64| Docker {
        id: id.repeat(64),
        name: name.into(),
        image: "nginx".into(),
        created,
        workdir: Some(dir.into()),
        mounts: vec![],
    };
    let fake = Fake {
        boxes: vec![boxed("a", "old", old), boxed("b", "fresh", fresh)],
        ..Fake::default()
    };
    let inp = input(
        vec![sess("s1", dir, NOW)],
        &[
            ("s1", worked::hour_of(old * 1000), 3),
            ("s1", worked::hour_of(fresh * 1000), 3),
        ],
    );
    let lines: Vec<String> = find(&inp, &fake, NOW).into_iter().map(|f| f.line).collect();
    assert_eq!(lines.len(), 2, "{lines:?}");
    assert!(
        lines.iter().any(|l| l.ends_with("created 6m ago")),
        "{lines:?}"
    );
    assert!(
        lines.iter().any(|l| l.ends_with("created just now")),
        "{lines:?}"
    );
}
