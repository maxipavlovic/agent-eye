use super::*;
use agent_eye::agents::codex::Codex;
use agent_eye::agents::{Agent, InstallCtx};
use std::os::unix::fs::PermissionsExt;

/// The hooks.json of somebody who already has hooks, and a notify program in config.toml.
const USERS_HOOKS: &str = r#"{
  "hooks": {
"PreToolUse": [
  {
    "matcher": "Bash",
    "hooks": [
      {
        "type": "command",
        "command": "/home/you/bin/audit-shell"
      }
    ]
  }
],
"Stop": [
  {
    "hooks": [
      {
        "type": "command",
        "command": "/opt/notify/bin/notify stop",
        "timeout": 10
      }
    ]
  }
]
  }
}
"#;
const USERS_CONFIG: &str = "model = \"gpt-6\"\nnotify = [\"/opt/notify/bin/notify\", \"codex\"]\n";
const EYE: &str = "/home/you/.local/bin/agent-eye";

/// A program that prints what `codex --version` prints.
fn stub_codex(dir: &Path) -> PathBuf {
    std::fs::create_dir_all(dir.join("bin")).unwrap();
    let p = dir.join("bin/codex");
    std::fs::write(&p, "#!/bin/sh\necho 'codex-cli 0.167.0'\n").unwrap();
    std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
    p
}

fn adapter(codex: &Path, exe: &Path) -> Codex {
    Codex::new(codex.to_path_buf()).with_executable(&exe.to_string_lossy())
}

fn ctx(dry_run: bool) -> InstallCtx<'static> {
    InstallCtx {
        eye_bin: Path::new(EYE),
        dry_run,
    }
}

fn files(dir: &Path) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    v.sort();
    v
}

#[test]
fn hooks_are_merged_beside_the_users_own_and_taken_out_again() {
    let tmp = tempfile::tempdir().unwrap();
    let codex = tmp.path().join("codex");
    std::fs::create_dir_all(&codex).unwrap();
    std::fs::write(codex.join("hooks.json"), USERS_HOOKS).unwrap();
    std::fs::write(codex.join("config.toml"), USERS_CONFIG).unwrap();
    let a = adapter(&codex, &stub_codex(tmp.path()));

    // a dry run says what it would do and writes nothing
    let rep = a.install(&ctx(true)).unwrap().body(true);
    assert!(rep.contains("would add hooks (6 events) to "), "{rep}");
    assert!(
        rep.contains("\"PostToolUse\""),
        "the diff is in a dry run: {rep}"
    );
    assert!(
        rep.contains("Next: start Codex and run /hooks once"),
        "the trust step is said: {rep}"
    );
    assert_eq!(
        std::fs::read_to_string(codex.join("hooks.json")).unwrap(),
        USERS_HOOKS
    );
    assert!(!codex.join("skills").exists());

    let done = a.install(&ctx(false)).unwrap();
    let rep = done.body(false);
    assert!(
        rep.contains("hooks added (6 events) to ") && rep.contains("(backup "),
        "{rep}"
    );
    assert!(
        !rep.contains("PostToolUse"),
        "no diff without asking: {rep}"
    );
    assert_eq!(rep.matches("Next: ").count(), 1, "{rep}");
    assert!(rep.contains("run /hooks once"), "{rep}");
    let v: Value =
        serde_json::from_str(&std::fs::read_to_string(codex.join("hooks.json")).unwrap()).unwrap();
    let mine = |ev: &str| -> Vec<Value> {
        v["hooks"][ev]
            .as_array()
            .unwrap()
            .iter()
            .filter(|g| g.to_string().contains("agent-eye hook"))
            .cloned()
            .collect()
    };
    for ev in [
        "SessionStart",
        "UserPromptSubmit",
        "PermissionRequest",
        "PostToolUse",
        "Stop",
        "SessionEnd",
    ] {
        let ours = mine(ev);
        assert_eq!(ours.len(), 1, "{ev}");
        assert_eq!(
            ours[0]["hooks"][0]["command"],
            format!("{EYE} hook {ev} --agent codex")
        );
        assert_eq!(ours[0]["hooks"][0]["type"], "command");
    }
    assert!(
        v["hooks"].get("Notification").is_none(),
        "Codex has no Notification hook"
    );
    // the user's own entries are where they were, with their own settings
    assert_eq!(v["hooks"]["PreToolUse"].as_array().unwrap().len(), 1);
    assert_eq!(
        v["hooks"]["PreToolUse"][0]["hooks"][0]["command"],
        "/home/you/bin/audit-shell"
    );
    assert_eq!(v["hooks"]["Stop"].as_array().unwrap().len(), 2);
    assert_eq!(v["hooks"]["Stop"][0]["hooks"][0]["timeout"], 10);
    // the notify setting is Codex's own and stays as it was, byte for byte
    assert_eq!(
        std::fs::read_to_string(codex.join("config.toml")).unwrap(),
        USERS_CONFIG
    );
    let backups: Vec<String> = files(&codex)
        .into_iter()
        .filter(|n| n.starts_with("hooks.json.eye-backup-"))
        .collect();
    assert_eq!(backups.len(), 1);
    assert_eq!(
        std::fs::read_to_string(codex.join(&backups[0])).unwrap(),
        USERS_HOOKS
    );
    let skill = std::fs::read_to_string(codex.join("skills/eye/SKILL.md")).unwrap();
    assert!(skill.starts_with("---\nname: eye\n") && skill.contains("Codex"));

    // a second install changes nothing
    let after = std::fs::read_to_string(codex.join("hooks.json")).unwrap();
    let again = a.install(&ctx(false)).unwrap().body(true);
    assert!(again.contains("hooks ok (6 events), skill ok"), "{again}");
    assert!(!again.contains("Next:"), "nothing new to trust: {again}");
    assert_eq!(
        std::fs::read_to_string(codex.join("hooks.json")).unwrap(),
        after
    );
    assert_eq!(
        files(&codex)
            .iter()
            .filter(|n| n.contains("eye-backup"))
            .count(),
        1
    );

    // the checks see the hooks, and say plainly that trust is not theirs to see
    let checks = a.doctor(&ctx(true));
    let says = |s: &str| checks.iter().any(|c| c.ok && c.msg.contains(s));
    assert!(
        says("hooks present for all 6 events") && says("cannot see"),
        "{checks:?}"
    );
    assert!(says("codex-cli 0.167.0"), "{checks:?}");

    // uninstall takes out eye's and only eye's
    let rep = a.uninstall(&ctx(false)).unwrap().body(true);
    assert!(rep.contains("hooks removed (6 entries) from "), "{rep}");
    assert!(rep.contains("skill removed"), "{rep}");
    let back: Value =
        serde_json::from_str(&std::fs::read_to_string(codex.join("hooks.json")).unwrap()).unwrap();
    assert_eq!(back, serde_json::from_str::<Value>(USERS_HOOKS).unwrap());
    assert!(!codex.join("skills/eye").exists());
    assert_eq!(
        std::fs::read_to_string(codex.join("config.toml")).unwrap(),
        USERS_CONFIG
    );
}

#[test]
fn hooks_from_before_they_had_a_name_are_updated_and_trust_is_asked_again() {
    let tmp = tempfile::tempdir().unwrap();
    let codex = tmp.path().join("codex");
    std::fs::create_dir_all(&codex).unwrap();
    let a = adapter(&codex, &stub_codex(tmp.path()));
    a.install(&ctx(false)).unwrap();
    let path = codex.join("hooks.json");
    let mut v: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    let events = [
        "SessionStart",
        "UserPromptSubmit",
        "PermissionRequest",
        "PostToolUse",
        "Stop",
        "SessionEnd",
    ];
    for ev in events {
        v["hooks"][ev][0]["hooks"][0]
            .as_object_mut()
            .unwrap()
            .remove("statusMessage");
    }
    std::fs::write(&path, serde_json::to_string_pretty(&v).unwrap()).unwrap();
    let rep = a.install(&ctx(false)).unwrap();
    let body = rep.body(true);
    assert!(body.contains("hooks updated (6 events) in "), "{body}");
    assert_eq!(rep.next.len(), 1, "the /hooks note, once: {body}");
    let v: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    for ev in events {
        assert_eq!(
            v["hooks"][ev].as_array().unwrap().len(),
            1,
            "{ev}: no second entry"
        );
        assert_eq!(
            v["hooks"][ev][0]["hooks"][0]["statusMessage"], "agent-eye",
            "{ev}"
        );
    }
    assert!(a
        .install(&ctx(false))
        .unwrap()
        .body(true)
        .contains("hooks ok (6 events)"));
}

#[test]
fn an_install_from_before_post_tool_use_is_brought_up_to_date() {
    let tmp = tempfile::tempdir().unwrap();
    let codex = tmp.path().join("codex");
    std::fs::create_dir_all(&codex).unwrap();
    let a = adapter(&codex, &stub_codex(tmp.path()));
    a.install(&ctx(false)).unwrap();
    let path = codex.join("hooks.json");
    let mut v: Value = serde_json::from_str(&std::fs::read_to_string(&path).unwrap()).unwrap();
    let entry = v["hooks"]["PostToolUse"][0]["hooks"][0].clone();
    assert_eq!(
        entry,
        json!({"type": "command", "command": format!("{EYE} hook PostToolUse --agent codex"),
               "statusMessage": "agent-eye", "async": true, "timeout": 5})
    );
    v["hooks"].as_object_mut().unwrap().remove("PostToolUse");
    std::fs::write(&path, serde_json::to_string_pretty(&v).unwrap()).unwrap();
    // doctor names what is missing, and install adds only that
    let checks = a.doctor(&ctx(true));
    assert!(
        checks
            .iter()
            .any(|c| !c.ok && c.msg.starts_with("hooks missing: PostToolUse (run ")),
        "{checks:?}"
    );
    let rep = a.install(&ctx(false)).unwrap();
    let text = rep.body(true);
    assert!(text.contains("hooks added (PostToolUse) to "), "{text}");
    assert!(
        text.contains("Next: "),
        "a new hook is to be trusted: {text}"
    );
    assert!(a
        .doctor(&ctx(true))
        .iter()
        .any(|c| c.ok && c.msg.contains("all 6 events")));
}

#[test]
fn a_hooks_file_that_is_not_json_is_never_touched() {
    let tmp = tempfile::tempdir().unwrap();
    let codex = tmp.path().join("codex");
    std::fs::create_dir_all(&codex).unwrap();
    let a = adapter(&codex, &stub_codex(tmp.path()));
    for bad in ["{nope", "[]", "{\"hooks\": {\"Stop\": \"x\"}}"] {
        std::fs::write(codex.join("hooks.json"), bad).unwrap();
        assert!(a.preflight(&ctx(false)).is_err(), "{bad}");
        assert!(a.install(&ctx(false)).is_err(), "{bad}");
        assert_eq!(
            std::fs::read_to_string(codex.join("hooks.json")).unwrap(),
            bad
        );
    }
    std::fs::write(codex.join("hooks.json"), "{nope").unwrap();
    let checks = a.doctor(&ctx(true));
    assert!(
        checks
            .iter()
            .any(|c| !c.ok && c.msg.starts_with("hooks.json:")),
        "{checks:?}"
    );
}

#[test]
fn nothing_is_written_for_a_machine_without_codex() {
    let tmp = tempfile::tempdir().unwrap();
    let codex = tmp.path().join("no-codex");
    let a = Codex::new(codex.clone()).with_executable("/nonexistent/codex");
    let rep = a.install(&ctx(false)).unwrap().body(true);
    assert!(rep.contains("codex   not found (no "), "{rep}");
    assert!(!rep.contains("Next:"), "nothing to trust: {rep}");
    assert!(
        !codex.exists(),
        "no folder is made for an agent that is not there"
    );
    assert!(
        a.uninstall(&ctx(false)).unwrap().is_empty(),
        "nothing to say either"
    );
    let checks = a.doctor(&ctx(true));
    assert!(checks.len() == 1 && !checks[0].ok && checks[0].msg.contains("Codex CLI not found"));
}

#[test]
fn the_hook_command_the_install_writes_reaches_the_codex_adapter() {
    let mut w = world();
    w.scan();
    let home = w.paths.home.clone();
    let rollout = w.rollout(A);
    let q = tmp_queue(&w);
    // what Codex sends a hook: the thread id as session_id, the rollout as transcript_path
    let run = |event: &str, payload: Value| {
        let mut c = std::process::Command::new(env!("CARGO_BIN_EXE_agent-eye"));
        c.args(["hook", event, "--agent", "codex"])
            .env("EYE_HOME", &home)
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped());
        let mut child = c.spawn().unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(payload.to_string().as_bytes())
            .unwrap();
        let out = child.wait_with_output().unwrap();
        assert!(
            out.status.success() && out.stdout.is_empty(),
            "a hook prints nothing"
        );
    };
    run(
        "PermissionRequest",
        json!({"session_id": A, "turn_id": "t3", "transcript_path": rollout, "cwd": "/Users/you/code/app/server",
               "hook_event_name": "PermissionRequest", "model": "gpt-6", "permission_mode": "default",
               "tool_name": "Bash", "tool_input": {"command": "cargo test --all", "description": "run the tests"}}),
    );
    let lines: Vec<Value> = std::fs::read_to_string(&q)
        .unwrap()
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert_eq!(lines.len(), 1);
    assert_eq!(lines[0]["agent"], "codex");
    assert_eq!(lines[0]["event"], "PermissionRequest");
    assert_eq!(lines[0]["session_id"], A);
    assert_eq!(lines[0]["tool_detail"], "cargo test --all");

    // the daemon applies it: the session blocks on the request, a question waits, a prompt clears
    let drain = |w: &World| {
        agent_eye::daemon::drain_queue(&w.db, &w.paths, &w.agents()).unwrap();
    };
    drain(&w);
    let s = w.session(A);
    assert_eq!(
        s.waiting_note.as_deref(),
        Some("allow Bash: cargo test --all")
    );
    assert!(s.waiting_prompt && s.waiting_since.is_some());
    run(
        "Stop",
        json!({"session_id": A, "turn_id": "t3", "hook_event_name": "Stop",
               "last_assistant_message": "Tests pass. Shall I open the PR?"}),
    );
    drain(&w);
    let s = w.session(A);
    assert_eq!(
        s.waiting_note.as_deref(),
        Some("answer: Shall I open the PR?")
    );
    assert!(!s.waiting_prompt);
    run(
        "UserPromptSubmit",
        json!({"session_id": A, "hook_event_name": "UserPromptSubmit", "prompt": "yes"}),
    );
    drain(&w);
    let s = w.session(A);
    assert_eq!((s.waiting_since, s.waiting_note), (None, None));
}

fn tmp_queue(w: &World) -> PathBuf {
    agent_eye::hook::queue_path(&w.paths)
}
