//! `eye memory tidy` through the real binary, with a fake `claude` on PATH that edits the copy it is
//! given the way a real run would. No real agent runs; nothing outside the temporary home is touched,
//! and the memory folder is a made-up one inside it.

#[allow(dead_code)]
#[path = "support/world.rs"]
mod world;

use std::path::{Path, PathBuf};
use std::process::Output;

/// A word in every made-up memory: it must never come out of anything but the diff.
const CANARY: &str = "zebracanary";

/// The fake Claude: records every argument (NUL-separated), writes the transcript where the adapter
/// reads it, and edits the memory copy in its working folder as `FAKE_MODE` says, from files the
/// test put in `$HOME/fixtures`.
const FAKE_CLAUDE: &str = r#"#!/bin/sh
printf '%s\0' "$@" > "$HOME/claude-argv.bin"
sid=""
while [ $# -gt 0 ]; do
  if [ "$1" = "--session-id" ]; then sid="$2"; fi
  shift
done
cwd=$(pwd -P)
slug=$(printf %s "$cwd" | sed 's/[^A-Za-z0-9]/-/g')
dir="$HOME/.claude/projects/$slug"
mkdir -p "$dir"
case "$FAKE_MODE" in
  good)
    cp "$HOME/fixtures/MEMORY.good" memory/MEMORY.md
    cp "$HOME/fixtures/tidy-notes.json" tidy-notes.json
    ;;
  rewrite)
    cp "$HOME/fixtures/MEMORY.good" memory/MEMORY.md
    echo "one more line the run made up" >> memory/who.md
    ;;
esac
printf '{"type":"user","timestamp":"2026-12-05T01:00:00.000Z","cwd":"%s","sessionId":"%s","message":{"content":"Tidy the memory folder in ./memory."}}\n' "$cwd" "$sid" > "$dir/$sid.jsonl"
printf '{"type":"assistant","timestamp":"2026-12-05T01:00:05.000Z","cwd":"%s","sessionId":"%s","message":{"content":[{"type":"text","text":"done"}]}}\n' "$cwd" "$sid" >> "$dir/$sid.jsonl"
echo done
"#;

fn memory_file(name: &str, kind: &str, modified: &str, body: &str) -> String {
    format!(
        "---\nname: {name}\ndescription: a made-up note\nmetadata:\n  type: {kind}\n  node_type: memory\n  originSessionId: 0000\n  modified: {modified}\n---\n\n{CANARY} {body}\n"
    )
}

/// Index lines of Claude Code's shape: `- [Title](file.md) — hook`.
fn line(title: &str, file: &str, hook: &str) -> String {
    format!("- [{title}]({file}) — {CANARY} {hook}\n")
}

/// The long hook of one line: over 200 characters.
fn long_hook() -> String {
    (0..40)
        .map(|i| format!("word{i}"))
        .collect::<Vec<_>>()
        .join(" ")
}

struct Home {
    dir: tempfile::TempDir,
}

impl Home {
    fn new() -> Home {
        let dir = tempfile::tempdir().unwrap();
        let h = dir.path();
        std::fs::create_dir_all(h.join(".claude/projects")).unwrap();
        std::fs::create_dir_all(h.join("bin")).unwrap();
        std::fs::create_dir_all(h.join("fixtures")).unwrap();
        let p = h.join("bin/claude");
        std::fs::write(&p, FAKE_CLAUDE).unwrap();
        std::fs::set_permissions(&p, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        std::fs::create_dir_all(h.join(".agent-eye")).unwrap();
        // the fake agent needs no sandbox, and a Linux box may have none
        std::fs::write(
            h.join(".agent-eye/config.toml"),
            "[night]\nallow_unsandboxed = true\n[exclude]\ntemp = false\n",
        )
        .unwrap();
        // the memory: sections who -> how -> projects -> where, so that a tidy has an order to fix
        let mem = h.join("memory");
        std::fs::create_dir_all(&mem).unwrap();
        let notes = [
            ("who.md", "user", "2026-11-01", "who"),
            ("how.md", "feedback", "2026-11-02", "how"),
            ("p1.md", "project", "2026-11-03", "project one"),
            ("p2.md", "project", "2026-11-04", "project two"),
            ("where.md", "reference", "2026-11-05", "where"),
        ];
        for (f, k, m, b) in notes {
            std::fs::write(mem.join(f), memory_file(f, k, m, b)).unwrap();
        }
        let index = format!(
            "## Who\n{}\n## How\n{}\n## Projects\n{}{}\n## Where\n{}",
            line("Who", "who.md", "the user"),
            line("How", "how.md", "how to work"),
            line("P1", "p1.md", &long_hook()),
            line("P2", "p2.md", "second"),
            line("Where", "where.md", "places"),
        );
        std::fs::write(mem.join("MEMORY.md"), &index).unwrap();
        // the tidied index: where before projects, the long line cut short
        let good = format!(
            "## Who\n{}\n## How\n{}\n## Where\n{}\n## Projects\n{}{}",
            line("Who", "who.md", "the user"),
            line("How", "how.md", "how to work"),
            line("Where", "where.md", "places"),
            line("P1", "p1.md", "word0 word1"),
            line("P2", "p2.md", "second"),
        );
        std::fs::write(h.join("fixtures/MEMORY.good"), good).unwrap();
        std::fs::write(
            h.join("fixtures/tidy-notes.json"),
            r#"{"near_duplicates": [["p1.md", "p2.md"]], "contradictions": [["who.md", "how.md"]]}"#,
        )
        .unwrap();
        std::fs::write(
            h.join(".claude/settings.json"),
            serde_json::json!({"autoMemoryDirectory": mem}).to_string(),
        )
        .unwrap();
        Home { dir }
    }

    fn path(&self) -> &Path {
        self.dir.path()
    }

    fn mem(&self) -> PathBuf {
        self.path().join("memory")
    }

    fn eye(&self, args: &[&str], mode: &str) -> Output {
        let path = format!(
            "{}:/usr/bin:/bin:/usr/local/bin:/opt/homebrew/bin",
            self.path().join("bin").display()
        );
        world::eye_at(self.path())
            .env("PATH", path)
            .env("FAKE_MODE", mode)
            .args(args)
            .current_dir(self.path())
            .output()
            .unwrap()
    }

    fn ok(&self, args: &[&str]) -> String {
        let o = self.eye(args, "good");
        let t = text(&o);
        assert!(o.status.success(), "eye {args:?}: {t}");
        t
    }

    fn fail(&self, args: &[&str]) -> String {
        let o = self.eye(args, "good");
        let t = text(&o);
        assert!(!o.status.success(), "eye {args:?} should have failed: {t}");
        t
    }

    /// Plan a tidy and let the fake agent do it.
    fn tidied(&self, mode: &str) -> String {
        let planned = self.ok(&["memory", "tidy", "--tonight"]);
        assert!(planned.contains("planned run 1"), "{planned}");
        let o = self.eye(&["night", "run-now", "1", "--yes", "--wait"], mode);
        let t = text(&o);
        assert!(o.status.success(), "{t}");
        t
    }

    /// Every file of the memory folder with its bytes.
    fn snapshot(&self) -> Vec<(String, Vec<u8>)> {
        let mut v: Vec<_> = std::fs::read_dir(self.mem())
            .unwrap()
            .flatten()
            .map(|e| {
                (
                    e.file_name().to_string_lossy().into_owned(),
                    std::fs::read(e.path()).unwrap(),
                )
            })
            .collect();
        v.sort();
        v
    }

    fn argv(&self) -> Vec<String> {
        std::fs::read(self.path().join("claude-argv.bin"))
            .unwrap()
            .split(|b| *b == 0)
            .map(|a| String::from_utf8_lossy(a).into_owned())
            .collect()
    }
}

fn text(o: &Output) -> String {
    format!(
        "{}{}",
        String::from_utf8_lossy(&o.stdout),
        String::from_utf8_lossy(&o.stderr)
    )
}

fn show_json(h: &Home) -> serde_json::Value {
    serde_json::from_str(&h.ok(&["memory", "tidy", "show", "1", "--json"])).unwrap()
}

#[test]
fn a_tidy_is_planned_run_and_reported_and_the_real_memory_is_not_touched() {
    let h = Home::new();
    let before = h.snapshot();
    let out = h.tidied("good");
    // what the person is told holds counts and names, never memory text or the folder's path
    assert!(out.contains("Index: 12 → 12 lines"), "{out}");
    assert!(out.contains("Checked against your folder"), "{out}");
    let shown = h.ok(&["memory", "tidy", "show", "1"]);
    assert!(
        shown.contains(
            "Nothing is changed in your memory until you apply it: eye memory tidy apply 1"
        ),
        "{shown}"
    );
    assert!(!out.contains(CANARY), "{out}");
    assert!(
        !out.contains(&h.mem().to_string_lossy().to_string()),
        "{out}"
    );
    // isolation: the real folder is exactly as it was
    assert_eq!(h.snapshot(), before);
    let v = show_json(&h);
    assert_eq!(v["state"], "proposed");
    assert_eq!(v["can_apply"], true);
    assert_eq!(v["shortened"], 1);
    assert_eq!(v["reordered"], 1);
    assert_eq!(
        v["near_duplicates"],
        serde_json::json!([["p1.md", "p2.md"]])
    );
    assert_eq!(
        v["contradictions"],
        serde_json::json!([["how.md", "who.md"]])
    );
    assert!(!v.to_string().contains(CANARY));
    // the board's list shows the label where a folder would be
    let runs = h.ok(&["night", "ls", "--json"]);
    assert!(
        runs.contains("Tidy memory: Claude · memory index (global)"),
        "{runs}"
    );
    assert!(
        !runs.contains(&h.mem().to_string_lossy().to_string()),
        "{runs}"
    );
    assert!(!runs.contains(CANARY), "{runs}");
}

#[test]
fn the_run_is_given_the_fixed_prompt_and_the_barrier_of_any_night_run() {
    let h = Home::new();
    h.tidied("good");
    let argv = h.argv();
    let at = |flag: &str| argv.iter().position(|a| a == flag).unwrap();
    let prompt = &argv[at("-p") + 1];
    assert!(
        prompt.starts_with("Tidy the memory folder in ./memory."),
        "{prompt}"
    );
    assert!(
        prompt.contains("Never change what a memory says"),
        "{prompt}"
    );
    assert!(
        !prompt.contains(CANARY) && !prompt.contains(&h.mem().to_string_lossy().to_string()),
        "{prompt}"
    );
    let s: serde_json::Value = serde_json::from_str(&argv[at("--settings") + 1]).unwrap();
    // the real folder is denied to the file tools and, with the sandbox, to the shell
    let mem = h
        .mem()
        .to_string_lossy()
        .trim_start_matches('/')
        .to_string();
    let deny = s["permissions"]["deny"].as_array().unwrap();
    assert!(
        deny.iter()
            .any(|d| d.as_str().unwrap().starts_with(&format!("Edit(//{mem}"))),
        "{deny:?}"
    );
    // pushes and publishes are denied as for any run, and the run keeps the agent's memory off
    assert!(deny.iter().any(|d| d == "Bash(git push*)"), "{deny:?}");
    assert_eq!(s["autoMemoryEnabled"], false);
    assert!(s["hooks"]["PreToolUse"].is_array());
    // where a sandbox is there: no network, secrets unreadable, writes only in the run's folder
    if let Some(sb) = s.get("sandbox") {
        assert_eq!(sb["network"]["allowedDomains"], serde_json::json!([]));
        assert_eq!(sb["network"]["strictAllowlist"], true);
        assert_eq!(sb["allowUnsandboxedCommands"], false);
        let writes = sb["filesystem"]["allowWrite"].as_array().unwrap();
        assert!(
            writes.iter().all(|w| !w.as_str().unwrap().contains(&mem)),
            "{writes:?}"
        );
        let night = h.path().join(".agent-eye/night");
        assert!(
            writes
                .iter()
                .any(|w| Path::new(w.as_str().unwrap()).starts_with(&night)),
            "{writes:?}"
        );
        let denied = sb["filesystem"]["denyWrite"].as_array().unwrap();
        assert!(
            denied.iter().any(|w| w.as_str().unwrap().contains(&mem)),
            "{denied:?}"
        );
    }
}

#[test]
fn apply_backs_up_replaces_and_undo_brings_back_the_same_bytes() {
    let h = Home::new();
    let before = h.snapshot();
    h.tidied("good");
    let diff = h.ok(&["memory", "tidy", "diff", "1"]);
    assert!(
        diff.contains("--- MEMORY.md (changed)") && diff.contains(CANARY),
        "{diff}"
    );
    let out = h.ok(&["memory", "tidy", "apply", "1", "--yes"]);
    assert!(
        out.contains("applied") && out.contains("-run1-claude-memory-index"),
        "{out}"
    );
    assert_ne!(h.snapshot(), before);
    let index = String::from_utf8(
        h.snapshot()
            .into_iter()
            .find(|f| f.0 == "MEMORY.md")
            .unwrap()
            .1,
    )
    .unwrap();
    assert!(
        index.find("## Where").unwrap() < index.find("## Projects").unwrap(),
        "{index}"
    );
    // a backup sits next to eye's own, with the folder as it was
    let backups = h.path().join(".agent-eye/backups/memory");
    let name = std::fs::read_dir(&backups)
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .file_name();
    let held = backups.join(&name).join("files");
    for (f, bytes) in &before {
        assert_eq!(&std::fs::read(held.join(f)).unwrap(), bytes, "{f}");
    }
    assert_eq!(show_json(&h)["state"], "applied");
    // a second apply is refused; undo brings back exactly what was there
    assert!(h
        .fail(&["memory", "tidy", "apply", "1", "--yes"])
        .contains("applied already"));
    let out = h.ok(&["memory", "tidy", "undo", "1", "--yes"]);
    assert!(out.contains("undone"), "{out}");
    assert_eq!(h.snapshot(), before);
    assert_eq!(show_json(&h)["state"], "undone");
}

#[test]
fn apply_refuses_when_the_memory_changed_after_the_run_started() {
    let h = Home::new();
    h.tidied("good");
    std::fs::write(
        h.mem().join("how.md"),
        "written by a session in the night\n",
    )
    .unwrap();
    let before = h.snapshot();
    assert_eq!(show_json(&h)["state"], "live_changed");
    let e = h.fail(&["memory", "tidy", "apply", "1", "--yes"]);
    assert!(
        e.contains("cannot be applied") || e.contains("changed after the run started"),
        "{e}"
    );
    assert_eq!(h.snapshot(), before);
    assert!(!h.path().join(".agent-eye/backups/memory").exists());
}

#[test]
fn a_run_that_changed_what_a_memory_says_cannot_be_applied() {
    let h = Home::new();
    let before = h.snapshot();
    let out = h.tidied("rewrite");
    assert!(
        out.contains("Not safe to apply: who.md changed what it says."),
        "{out}"
    );
    assert_eq!(show_json(&h)["state"], "not_safe");
    let e = h.fail(&["memory", "tidy", "apply", "1", "--yes"]);
    assert!(e.contains("cannot be applied"), "{e}");
    assert_eq!(h.snapshot(), before);
}

#[test]
fn discard_deletes_the_copy_and_leaves_the_memory_alone() {
    let h = Home::new();
    let before = h.snapshot();
    h.tidied("good");
    let wt = h.path().join(".agent-eye/night/1/work");
    assert!(wt.join("memory/MEMORY.md").exists());
    h.ok(&["night", "discard", "1", "--yes"]);
    assert!(!wt.exists());
    assert_eq!(h.snapshot(), before);
    assert_eq!(show_json(&h)["state"], "discarded");
    assert!(h
        .fail(&["memory", "tidy", "apply", "1", "--yes"])
        .contains("cannot be applied"));
}

#[test]
fn a_tidy_needs_a_store_and_a_time_and_names_what_it_found() {
    let h = Home::new();
    assert!(h.fail(&["memory", "tidy"]).contains("say when"));
    assert!(h
        .fail(&["memory", "tidy", "--tonight", "--store", "nothing"])
        .contains("no memory store is called 'nothing'"));
    h.ok(&["memory", "tidy", "--tonight"]);
    assert!(h
        .fail(&["memory", "tidy", "--tonight"])
        .contains("already planned"));
    // eye memory itself is as it was
    let health = h.ok(&["memory"]);
    assert!(health.contains("memory index"), "{health}");
}
