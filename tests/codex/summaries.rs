use super::*;
use agent_eye::agents::codex::Codex;
use agent_eye::agents::{Agent, HeadlessRequest};
use std::os::unix::fs::PermissionsExt;
use std::process::Command;
use std::time::Duration;

/// A `codex` that knows `exec --help`, records how it was run and answers the way a summary
/// is answered, into the file it is given with `-o`.
fn stub(dir: &Path, help: &str, body: &str) -> PathBuf {
    let p = dir.join("codex");
    std::fs::write(
        &p,
        format!(
            "#!/bin/sh\nd=\"$(dirname \"$0\")\"\n\
             if [ \"$1\" = exec ] && [ \"$2\" = --help ]; then echo '{help}'; exit 0; fi\n\
             printf '%s\\n' \"$@\" > \"$d/args.log\"\ncat > \"$d/stdin.log\"\npwd > \"$d/cwd.log\"\n\
             while [ $# -gt 0 ]; do case \"$1\" in -o) out=\"$2\"; shift ;; --output-schema) schema=\"$2\"; shift ;; esac; shift; done\n\
             cp \"$schema\" \"$d/schema.log\"\n{body}\n"
        ),
    )
    .unwrap();
    std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
    p
}

const HELP: &str = "Usage: codex exec [OPTIONS] [PROMPT] --ephemeral --ignore-user-config --ignore-rules --skip-git-repo-check --output-schema <FILE> -o, --output-last-message <FILE>";
const ANSWER: &str = r#"printf '%s' '{"status":"needs_you","state":"Retry loop fixed, PR open","next":"You: review the pull request","topics":[]}' > "$out""#;

fn request<'a>(work: &'a Path, schema: &'a Value, model: &'a str) -> HeadlessRequest<'a> {
    HeadlessRequest {
        model,
        effort: agent_eye::agents::Effort::Low,
        system: "You report where the work stands.",
        input: "# Session\nthe excerpt",
        schema,
        work_dir: work,
        timeout: Duration::from_secs(30),
    }
}

#[test]
fn a_summary_is_codex_exec_in_a_read_only_sandbox_that_keeps_nothing() {
    let tmp = tempfile::tempdir().unwrap();
    let exe = stub(tmp.path(), HELP, ANSWER);
    let work = tmp.path().join("work");
    std::fs::create_dir_all(&work).unwrap();
    let c = Codex::new(tmp.path().join("codex-home")).with_executable(&exe.to_string_lossy());
    let schema = summarize::schema();
    let reply = c.ask(&request(&work, &schema, "gpt-6-luna")).unwrap();
    assert_eq!(reply.output["status"], "needs_you");
    assert_eq!(reply.output["next"], "You: review the pull request");

    let args = std::fs::read_to_string(tmp.path().join("args.log")).unwrap();
    let args: Vec<&str> = args.lines().collect();
    // Checked on Codex 0.167.0 against a recording server (no model reached): with
    // `project_doc_max_bytes=0` no `AGENTS.md` of the work folder or of the repository around
    // it goes into the request. The one in `$CODEX_HOME` still does, and no switch drops it
    // (`docs/security.md`), so the run is not claimed to load nothing.
    assert_eq!(
        args[..13],
        [
            "exec",
            "--ephemeral",
            "--ignore-user-config",
            "--ignore-rules",
            "--skip-git-repo-check",
            "-s",
            "read-only",
            "-m",
            "gpt-6-luna",
            "-c",
            "model_reasoning_effort=low",
            "-c",
            "project_doc_max_bytes=0"
        ]
    );
    assert_eq!(args[13], "--output-schema");
    assert_eq!((args[15], args[17]), ("-o", "-"), "the prompt is on stdin");
    let stdin = std::fs::read_to_string(tmp.path().join("stdin.log")).unwrap();
    assert!(stdin.contains("You report where the work stands.") && stdin.contains("the excerpt"));
    // it ran in a folder of its own below the work folder, which is gone again
    let cwd = std::fs::read_to_string(tmp.path().join("cwd.log")).unwrap();
    let cwd = std::fs::canonicalize(cwd.trim()).unwrap_or_else(|_| PathBuf::from(cwd.trim()));
    assert!(
        cwd.starts_with(std::fs::canonicalize(&work).unwrap()),
        "{}",
        cwd.display()
    );
    assert_eq!(
        std::fs::read_dir(&work).unwrap().count(),
        0,
        "nothing left behind"
    );
    // the schema it was given is the strict one
    let given: Value =
        serde_json::from_str(&std::fs::read_to_string(tmp.path().join("schema.log")).unwrap())
            .unwrap();
    assert_eq!(given["additionalProperties"], false);
    assert_eq!(
        given["required"],
        json!(["status", "state", "next", "topics"])
    );
    assert!(!given.to_string().contains("maxLength"));
}

#[test]
fn an_old_codex_that_lacks_a_flag_is_told_so_before_anything_is_run() {
    let tmp = tempfile::tempdir().unwrap();
    let old = HELP.replace("--ignore-rules ", "");
    let exe = stub(tmp.path(), &old, ANSWER);
    let work = tmp.path().join("work");
    let c = Codex::new(tmp.path().join("h")).with_executable(&exe.to_string_lossy());
    let schema = summarize::schema();
    let e = c
        .ask(&request(&work, &schema, "m"))
        .unwrap_err()
        .to_string();
    assert!(
        e.contains("no --ignore-rules") && e.contains("update Codex"),
        "{e}"
    );
    assert!(
        !tmp.path().join("args.log").exists(),
        "exec itself was not run"
    );
    // and doctor says it too
    let ctx = agent_eye::agents::InstallCtx {
        eye_bin: Path::new("/x/agent-eye"),
        dry_run: true,
    };
    let checks = c.doctor(&ctx);
    assert!(
        checks
            .iter()
            .any(|k| !k.ok && k.msg.starts_with("summaries:") && k.msg.contains("--ignore-rules")),
        "{checks:?}"
    );
}

#[test]
fn a_failed_run_a_wrong_answer_and_a_slow_codex_are_errors_with_a_reason() {
    let tmp = tempfile::tempdir().unwrap();
    let work = tmp.path().join("work");
    let schema = summarize::schema();
    let ask = |body: &str, timeout: Duration| {
        let exe = stub(tmp.path(), HELP, body);
        let c = Codex::new(tmp.path().join("h")).with_executable(&exe.to_string_lossy());
        let mut req = request(&work, &schema, "m");
        req.timeout = timeout;
        c.ask(&req).unwrap_err().to_string()
    };
    let long = Duration::from_secs(30);
    let e = ask("echo 'not logged in' >&2; exit 3", long);
    assert!(
        e.contains("exited with") && e.contains("not logged in"),
        "{e}"
    );
    let e = ask("printf '%s' 'Sorry, no.' > \"$out\"", long);
    assert!(
        e.contains("did not answer with JSON") && e.contains("Sorry"),
        "{e}"
    );
    let e = ask("exit 0", long);
    assert!(e.contains("wrote no answer"), "{e}");
    let e = ask("exec sleep 5", Duration::from_millis(300));
    assert!(e.contains("timed out"), "{e}");
    let e = Codex::new(tmp.path().join("h"))
        .with_executable("/nonexistent/codex")
        .ask(&request(&work, &schema, "m"))
        .unwrap_err()
        .to_string();
    assert!(e.contains("starting"), "{e}");
}

#[test]
fn summaries_by_codex_are_written_and_use_its_own_cheap_model() {
    let tmp = tempfile::tempdir().unwrap();
    let w = world();
    let home = w.paths.home.clone();
    stub(tmp.path(), HELP, ANSWER);
    let eye = |args: &[&str]| {
        let out = Command::new(env!("CARGO_BIN_EXE_agent-eye"))
            .args(args)
            .env("EYE_HOME", &home)
            // the stub is the `codex` on PATH, found the way a real one is
            .env("PATH", format!("{}:/usr/bin:/bin", tmp.path().display()))
            .env_remove("EYE_CODEX_BIN")
            .env_remove("CODEX_HOME")
            .env("NO_COLOR", "1")
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "{args:?}: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        String::from_utf8_lossy(&out.stdout).into_owned()
    };
    std::fs::write(
        home.join("config.toml"),
        format!(
            "[agents]\nenabled = [\"codex\"]\n[agents.codex]\ndir = \"{}\"\n[summary]\nagent = \"codex\"\n",
            w.dir.display()
        ),
    )
    .unwrap();
    eye(&["scan"]);
    let out = eye(&["summarize", A, "--json"]);
    let done: Value = serde_json::from_str(out.trim()).unwrap();
    assert_eq!(done[0]["result"], "summarized", "{out}");
    let args = std::fs::read_to_string(tmp.path().join("args.log")).unwrap();
    assert!(
        args.contains("-m\ngpt-6-luna\n"),
        "no model set: Codex's own default\n{args}"
    );
    assert!(
        args.contains("model_reasoning_effort=low\n"),
        "a summary asks for the least effort\n{args}"
    );
    assert!(args.contains("-c\nproject_doc_max_bytes=0\n"), "{args}");
    let db = Db::open(&home.join("eye.db")).unwrap();
    let s = db.session_by_id(A).unwrap().unwrap();
    assert_eq!(s.state_line.as_deref(), Some("Retry loop fixed, PR open"));
    assert_eq!(s.ai_status.as_deref(), Some("needs_you"));
    let payload: String = db
        .conn
        .query_row("SELECT payload FROM event WHERE kind='summary'", [], |r| {
            r.get(0)
        })
        .unwrap();
    assert!(payload.contains("\"model\":\"gpt-6-luna\""), "{payload}");
    // a model in the config is used as it is
    let cfg = std::fs::read_to_string(home.join("config.toml")).unwrap();
    std::fs::write(
        home.join("config.toml"),
        cfg.replace(
            "agent = \"codex\"",
            "agent = \"codex\"\nmodel = \"gpt-6-terra\"",
        ),
    )
    .unwrap();
    eye(&["summarize", A, "--force", "--json"]);
    let args = std::fs::read_to_string(tmp.path().join("args.log")).unwrap();
    assert!(args.contains("-m\ngpt-6-terra\n"), "{args}");
}

/// What a decisions read of the fixture's first session answers: one decision and no question.
const DECISIONS: &str = r#"printf '%s' '{"decisions":[{"text":"Retry three times","status":"accepted","quote":"three"}],"open_questions":[]}' > "$out""#;

#[test]
fn a_decisions_run_asks_codex_for_medium_effort_and_its_model_must_be_one_that_passed() {
    let tmp = tempfile::tempdir().unwrap();
    let mut w = world();
    w.scan();
    let exe = stub(tmp.path(), HELP, DECISIONS);
    let agents = agent_eye::agents::Agents::from_vec(vec![std::sync::Arc::new(
        Codex::new(w.dir.clone()).with_executable(&exe.to_string_lossy()),
    )]);
    let last = w.session(A).last_activity_at.unwrap();
    let now = last + agent_eye::util::DAY_MS;
    let run = |cfg: &Config| {
        agent_eye::decisions::pass::run(&w.db, &w.paths, cfg, &agents, now, &mut |_| {}).unwrap()
    };
    let args = || std::fs::read_to_string(tmp.path().join("args.log")).ok();

    // Codex's own default model is not one that passed: nobody is asked
    let mut cfg = w.cfg.clone();
    cfg.summary.agent = "codex".into();
    assert!(run(&cfg).stopped.is_some());
    assert!(args().is_none(), "codex was run");

    // Terra passed, at medium effort
    cfg.summary.model = "gpt-5.6-terra".into();
    let out = run(&cfg);
    assert!(out.read >= 1 && out.stopped.is_none(), "{out:?}");
    let args = args().unwrap();
    assert!(args.contains("-m\ngpt-5.6-terra\n"), "{args}");
    assert!(args.contains("model_reasoning_effort=medium\n"), "{args}");
    assert!(!args.contains("model_reasoning_effort=low"), "{args}");
    assert!(args.contains("-c\nproject_doc_max_bytes=0\n"), "{args}");
    let found = agent_eye::decisions::items::of_session(&w.db.conn, A).unwrap();
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].text, "Retry three times");
}
