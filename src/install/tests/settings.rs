use super::*;
use serde_json::{json, Value};

const RTK_LIKE: &str = r#"{
  "env": {
    "A": "1"
  },
  "hooks": {
    "PreToolUse": [
      {
        "matcher": "Bash",
        "hooks": [
          {
            "type": "command",
            "command": "/Users/x/.claude/hooks/rtk-rewrite.sh"
          }
        ]
      }
    ],
    "Stop": [
      {
        "hooks": [
          {
            "type": "command",
            "command": "/opt/notify/bin/notify stop"
          }
        ]
      }
    ]
  },
  "permissions": {
    "allow": [
      "Bash(git status:*)"
    ]
  }
}
"#;

#[test]
fn round_trip_keeps_other_entries_byte_identical() {
    for manager in MANAGERS {
        round_trip(manager);
    }
}

fn round_trip(manager: Manager) {
    let t = tempfile::tempdir().unwrap();
    let o = opts_for(t.path(), manager);
    let (agents, settings) = claude(t.path());
    std::fs::write(&settings, RTK_LIKE).unwrap();

    let mut dry = o.clone();
    dry.dry_run = true;
    let rep = install(&dry, &agents).unwrap().body(true);
    assert!(rep.contains("would add hooks (8 events) to "), "{rep}");
    assert!(rep.contains("\"SessionStart\""), "the diff is there: {rep}");
    assert_eq!(
        std::fs::read_to_string(&settings).unwrap(),
        RTK_LIKE,
        "dry-run writes nothing"
    );
    assert!(!o.bin_dir.exists() && !o.service_dir.exists());

    install(&o, &agents).unwrap();
    let after = std::fs::read_to_string(&settings).unwrap();
    let v: Value = serde_json::from_str(&after).unwrap();
    for ev in ["SessionStart", "Stop", "SessionEnd", "Notification"] {
        let groups = v["hooks"][ev].as_array().unwrap();
        let ours: Vec<_> = groups
            .iter()
            .filter(|g| g.to_string().contains("eye hook"))
            .collect();
        assert_eq!(ours.len(), 1, "{ev}");
        assert_eq!(ours[0]["hooks"][0]["async"], true);
        assert_eq!(ours[0]["hooks"][0]["timeout"], 5);
        // the form already on installed machines: no agent argument
        assert!(ours[0]["hooks"][0]["command"]
            .as_str()
            .unwrap()
            .ends_with(&format!("agent-eye hook {ev}")));
    }
    assert!(after.contains("rtk-rewrite.sh") && after.contains("/opt/notify/bin/notify stop"));
    assert_eq!(v["hooks"]["Stop"].as_array().unwrap().len(), 2);
    let skill = t.path().join("claude/skills/eye/SKILL.md");
    assert!(
        std::fs::read_link(o.alias_bin()).unwrap() == Path::new(BIN_NAME)
            && o.eye_bin().is_file()
            && o.unit().is_file()
            && skill.is_file()
    );
    let unit = std::fs::read_to_string(o.unit()).unwrap();
    match manager {
        Manager::Launchd => {
            assert!(unit.contains("<string>daemon</string>") && unit.contains("KeepAlive"))
        }
        Manager::Systemd => {
            assert!(unit.contains("agent-eye daemon\n") && unit.contains("Restart=on-failure"))
        }
    }
    // Claude Code lives in a non-default folder, so the daemon is told where
    assert!(unit.contains("EYE_CLAUDE_DIR"));
    assert!(std::fs::read_dir(t.path().join("claude"))
        .unwrap()
        .any(|e| e
            .unwrap()
            .file_name()
            .to_string_lossy()
            .starts_with("settings.json.eye-backup-")));

    // second install changes nothing
    let again = install(&o, &agents).unwrap().body(true);
    assert!(again.contains("hooks ok (8 events)"), "{again}");
    assert_eq!(std::fs::read_to_string(&settings).unwrap(), after);

    uninstall(&o, &agents).unwrap();
    assert_eq!(std::fs::read_to_string(&settings).unwrap(), RTK_LIKE);
    assert!(
        o.alias_bin().symlink_metadata().is_err()
            && !o.eye_bin().exists()
            && !o.unit().exists()
            && !skill.exists()
    );
    assert!(!t.path().join("claude/skills/eye").exists());
}

#[test]
fn install_creates_missing_settings_and_uninstall_empties_it() {
    let t = tempfile::tempdir().unwrap();
    let o = opts(t.path());
    let (agents, settings) = claude(t.path());
    install(&o, &agents).unwrap();
    assert!(settings.exists());
    uninstall(&o, &agents).unwrap();
    let v: Value = serde_json::from_str(&std::fs::read_to_string(&settings).unwrap()).unwrap();
    assert_eq!(v, json!({}));
}

/// A settings file somebody formatted by hand: one line, tabs and a key order of their own.
const HAND_FORMATTED: &str = "{\"permissions\":{\"allow\":[\"Bash(git status:*)\"]},\n\t\"hooks\": {\"Stop\":[{\"hooks\":[{\"type\":\"command\",\"command\":\"/opt/notify/bin/notify stop\"}]}]},\n  \"env\":{\"A\":\"1\"}}";

fn backups(dir: &Path) -> Vec<PathBuf> {
    std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| {
            p.file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("settings.json.eye-backup-")
        })
        .collect()
}

#[test]
fn a_hand_formatted_settings_file_is_reformatted_after_a_backup() {
    let t = tempfile::tempdir().unwrap();
    let o = opts(t.path());
    let (agents, settings) = claude(t.path());
    std::fs::write(&settings, HAND_FORMATTED).unwrap();
    let original: Value = serde_json::from_str(HAND_FORMATTED).unwrap();

    let mut dry = o.clone();
    dry.dry_run = true;
    let rep = install(&dry, &agents).unwrap().body(true);
    assert!(
        rep.contains("would be rewritten as 2-space JSON, after a backup"),
        "{rep}"
    );
    assert_eq!(std::fs::read_to_string(&settings).unwrap(), HAND_FORMATTED);

    let rep = install(&o, &agents).unwrap();
    let row = rep.row("claude").unwrap();
    assert!(
        row.text.contains("backup ") && row.text.contains("rewritten as 2-space JSON"),
        "one line says so: {}",
        row.text
    );
    // the diff shows what eye added, not the whole file
    assert!(!row.detail.iter().any(|l| l.starts_with("- ")), "{row:?}");
    let saved = backups(&t.path().join("claude"));
    assert_eq!(saved.len(), 1);
    assert_eq!(std::fs::read_to_string(&saved[0]).unwrap(), HAND_FORMATTED);
    let after = std::fs::read_to_string(&settings).unwrap();
    let v: Value = serde_json::from_str(&after).unwrap();
    assert_eq!(after, crate::files::pretty_json(&v), "now 2-space JSON");
    assert_eq!(v["permissions"], original["permissions"]);
    assert_eq!(v["env"], original["env"]);
    assert_eq!(v["hooks"]["Stop"].as_array().unwrap().len(), 2);
    assert!(v["hooks"]["Stop"][0].to_string().contains("notify stop"));

    // hooks already there: the file is not touched again, not even to reformat it
    std::fs::write(&settings, after.replace("\n  ", "\n    ")).unwrap();
    let again = install(&o, &agents).unwrap().body(true);
    assert!(again.contains("hooks ok (8 events)") && !again.contains("rewritten"));
    assert_eq!(backups(&t.path().join("claude")).len(), 1);

    // uninstall takes out eye's hooks and nothing else
    uninstall(&o, &agents).unwrap();
    let v: Value = serde_json::from_str(&std::fs::read_to_string(&settings).unwrap()).unwrap();
    assert_eq!(v, original);
}

#[test]
fn uninstall_reformats_a_hand_formatted_file_and_keeps_its_entries() {
    let t = tempfile::tempdir().unwrap();
    let o = opts(t.path());
    let (agents, settings) = claude(t.path());
    std::fs::write(&settings, HAND_FORMATTED).unwrap();
    install(&o, &agents).unwrap();
    let mut v: Value = serde_json::from_str(&std::fs::read_to_string(&settings).unwrap()).unwrap();
    v["theme"] = json!("dark");
    std::fs::write(&settings, serde_json::to_string(&v).unwrap()).unwrap();
    let rep = uninstall(&o, &agents).unwrap().body(true);
    assert!(
        rep.contains("backup ") && rep.contains("rewritten as 2-space JSON"),
        "{rep}"
    );
    let back: Value = serde_json::from_str(&std::fs::read_to_string(&settings).unwrap()).unwrap();
    let mut want: Value = serde_json::from_str(HAND_FORMATTED).unwrap();
    want["theme"] = json!("dark");
    assert_eq!(back, want);
}

#[test]
fn bad_json_and_a_wrong_shape_stop_the_install_before_anything_is_written() {
    let t = tempfile::tempdir().unwrap();
    let o = opts(t.path());
    let (agents, settings) = claude(t.path());
    for bad in ["{nope", "[]", "{\"hooks\": {\"Stop\": \"x\"}}"] {
        std::fs::write(&settings, bad).unwrap();
        assert!(install(&o, &agents).is_err(), "{bad}");
        assert_eq!(std::fs::read_to_string(&settings).unwrap(), bad);
        assert!(!o.bin_dir.exists() && !o.service_dir.exists(), "{bad}");
    }
}

#[test]
fn nothing_installed_for_an_agent_that_is_not_there() {
    let t = tempfile::tempdir().unwrap();
    let o = opts(t.path());
    // Claude Code has no folder here and no program: skipped, and no folder is made
    let dir = t.path().join("no-claude");
    let agents = Agents::from_vec(vec![Arc::new(
        Claude::new(dir.clone()).with_executable("/nonexistent/claude"),
    )]);
    let rep = install(&o, &agents).unwrap();
    let row = &rep.row("claude").unwrap().text;
    assert!(row.starts_with("not found (no "), "{row}");
    assert!(row.contains("no `claude` on PATH"), "{row}");
    assert!(
        !dir.exists(),
        "no folder is made for an agent that is not installed"
    );
    assert!(o.unit().is_file());
    // no agent at all: still installs, with no row for an agent
    let none = install(&o, &Agents::default()).unwrap();
    assert!(!none.failed && none.row("claude").is_none());
    assert!(none.row("binary").is_some() && none.row("daemon").is_some());
}
