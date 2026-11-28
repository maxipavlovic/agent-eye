use super::*;
use std::process::{Command, Output, Stdio};

/// A machine: a home folder, a place for eye's program and one for the service file.
struct Machine {
    tmp: tempfile::TempDir,
}

impl Machine {
    fn new() -> Machine {
        let m = Machine {
            tmp: tempfile::tempdir().unwrap(),
        };
        std::fs::create_dir_all(m.home()).unwrap();
        m
    }

    fn home(&self) -> PathBuf {
        self.tmp.path().join("home")
    }

    fn eye(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_agent-eye"))
            .env("HOME", self.home())
            .env_remove("EYE_HOME")
            .env_remove("EYE_CLAUDE_DIR")
            .env_remove("EYE_CLAUDE_BIN")
            .env_remove("EYE_CODEX_BIN")
            .env_remove("CODEX_HOME")
            // no agent program on PATH: an agent is there when its folder is
            .env("PATH", "/usr/bin:/bin")
            .env("NO_COLOR", "1")
            .args(args)
            .stdin(Stdio::null())
            .output()
            .unwrap()
    }

    fn setup(&self, cmd: &str, extra: &[&str]) -> String {
        let bin = self.tmp.path().join("bin");
        let svc = self.tmp.path().join("svc");
        let mut args = vec![
            cmd,
            "--no-service",
            "--bin-dir",
            bin.to_str().unwrap(),
            "--service-dir",
            svc.to_str().unwrap(),
        ];
        args.extend(extra);
        let o = self.eye(&args);
        let text = format!(
            "{}{}",
            String::from_utf8_lossy(&o.stdout),
            String::from_utf8_lossy(&o.stderr)
        );
        assert!(o.status.success(), "{text}");
        text
    }

    fn entries(&self) -> Vec<String> {
        let mut v: Vec<String> = std::fs::read_dir(self.home())
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        v.sort();
        v
    }

    fn config(&self) -> String {
        std::fs::read_to_string(self.home().join(".agent-eye/config.toml")).unwrap_or_default()
    }
}

#[test]
fn a_machine_with_only_codex_gets_a_working_install_and_no_claude_folder() {
    let m = Machine::new();
    std::fs::create_dir_all(m.home().join(".codex")).unwrap();
    let out = m.setup("install", &[]);
    assert!(
        out.contains("agents  Codex CLI (enabled in ~/.agent-eye/config.toml)"),
        "{out}"
    );
    assert!(
        out.contains("codex   hooks added (6 events) to ~/.codex/hooks.json, skill added"),
        "{out}"
    );
    assert_eq!(
        out.matches("Next: start Codex and run /hooks once").count(),
        1,
        "the trust step is said once: {out}"
    );
    assert!(!out.to_lowercase().contains("claude"), "{out}");
    assert_eq!(
        m.entries(),
        [".agent-eye", ".codex"],
        "no ~/.claude is made"
    );
    assert!(
        m.config().contains("enabled = [\"codex\"]"),
        "{}",
        m.config()
    );
    let hooks = std::fs::read_to_string(m.home().join(".codex/hooks.json")).unwrap();
    assert!(
        hooks.contains("agent-eye hook Stop --agent codex"),
        "{hooks}"
    );
    assert!(m.home().join(".codex/skills/eye/SKILL.md").is_file());
    assert!(
        m.tmp.path().join("svc").read_dir().unwrap().count() == 1,
        "the service file"
    );
    // the summaries are written by the agent that is there, and the checks name only it
    let doctor = m.eye(&["doctor"]);
    let text = String::from_utf8_lossy(&doctor.stdout).into_owned();
    assert!(text.contains("agent: Codex CLI (codex)"), "{text}");
    assert!(
        text.contains("summaries are written by Codex CLI"),
        "{text}"
    );
    assert!(text.contains("hooks present for all 6 events"), "{text}");
    assert!(!text.contains("Claude Code"), "{text}");
    // and it goes away again
    let out = m.setup("uninstall", &[]);
    assert!(out.contains("hooks removed (6 entries) from "), "{out}");
    assert!(!out.to_lowercase().contains("claude"), "{out}");
    assert!(!m.home().join(".codex/skills/eye").exists());
    let hooks: Value =
        serde_json::from_str(&std::fs::read_to_string(m.home().join(".codex/hooks.json")).unwrap())
            .unwrap();
    assert_eq!(hooks, json!({}));
}

#[test]
fn a_dry_run_shows_the_choice_and_writes_nothing() {
    let m = Machine::new();
    std::fs::create_dir_all(m.home().join(".codex")).unwrap();
    let out = m.setup("install", &["--dry-run"]);
    assert!(out.contains("dry run: nothing was changed"), "{out}");
    assert!(
        out.contains("agents  Codex CLI (would enable it in ~/.agent-eye/config.toml)"),
        "{out}"
    );
    assert!(out.contains("would add hooks (6 events)"), "{out}");
    assert_eq!(m.entries(), [".codex"]);
    assert_eq!(
        std::fs::read_dir(m.home().join(".codex")).unwrap().count(),
        0
    );
}

#[test]
fn a_machine_with_both_follows_both() {
    let m = Machine::new();
    std::fs::create_dir_all(m.home().join(".codex")).unwrap();
    std::fs::create_dir_all(m.home().join(".claude")).unwrap();
    let out = m.setup("install", &[]);
    assert!(
        out.contains("agents  Claude Code, Codex CLI (both enabled in ~/.agent-eye/config.toml)"),
        "{out}"
    );
    assert!(
        m.config().contains("enabled = [\"claude\", \"codex\"]"),
        "{}",
        m.config()
    );
    let claude = std::fs::read_to_string(m.home().join(".claude/settings.json")).unwrap();
    assert!(
        claude.contains("agent-eye hook Stop\""),
        "Claude's own form: {claude}"
    );
    assert!(!claude.contains("--agent"));
    let codex = std::fs::read_to_string(m.home().join(".codex/hooks.json")).unwrap();
    assert!(codex.contains("agent-eye hook Stop --agent codex"));
}

#[test]
fn a_machine_with_only_claude_is_installed_as_before() {
    let m = Machine::new();
    std::fs::create_dir_all(m.home().join(".claude")).unwrap();
    let out = m.setup("install", &[]);
    assert!(
        out.contains("agents  Claude Code (enabled in ~/.agent-eye/config.toml)"),
        "{out}"
    );
    assert!(!out.contains("codex"), "nothing about Codex: {out}");
    assert_eq!(
        m.entries(),
        [".agent-eye", ".claude"],
        "no ~/.codex is made"
    );
    assert!(m.home().join(".claude/skills/eye/SKILL.md").is_file());
    let codex = m.setup("uninstall", &[]);
    assert!(
        !codex.contains("codex") && !codex.contains("Codex"),
        "{codex}"
    );
}

#[test]
fn an_existing_config_keeps_its_agents_and_hears_about_the_other_one() {
    let m = Machine::new();
    std::fs::create_dir_all(m.home().join(".claude")).unwrap();
    std::fs::create_dir_all(m.home().join(".agent-eye")).unwrap();
    let mine = "[agents]\nenabled = [\"claude\"]\n\n[summary]\nmodel = \"haiku\"\n";
    std::fs::write(m.home().join(".agent-eye/config.toml"), mine).unwrap();
    // Claude only: nothing to say, nothing changed
    let out = m.setup("install", &[]);
    assert!(
        out.contains("agents  Claude Code (from ~/.agent-eye/config.toml)\n"),
        "{out}"
    );
    assert!(!out.contains("Codex"), "{out}");
    assert_eq!(m.config(), mine);
    // Codex arrives later: it is mentioned, not switched on
    std::fs::create_dir_all(m.home().join(".codex")).unwrap();
    let out = m.setup("install", &[]);
    assert!(
        out.contains(
            "Codex CLI found but not followed: add \"codex\" to [agents] enabled to follow it"
        ),
        "{out}"
    );
    assert_eq!(m.config(), mine);
    assert!(
        !m.home().join(".codex/hooks.json").exists(),
        "no hooks for an agent that is off"
    );
}
