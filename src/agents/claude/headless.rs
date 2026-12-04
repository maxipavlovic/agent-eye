//! One-shot questions to Claude Code without a session: `claude -p` with structured output. Runs
//! from an empty folder, keeps no transcript, loads no tools, MCP servers or hooks, and none of
//! your settings or `CLAUDE.md` files, except what decides how it reaches a model (`reach`).

use super::reach::{settings_dir, Reach};
use super::Claude;
use crate::agents::headless::{self, Exit};
use crate::agents::{HeadlessReply, HeadlessRequest};
use crate::util::head_chars;
use anyhow::{Context, Result};
use serde_json::Value;
use std::process::Command;

/// Read what the `claude -p --output-format json` run printed: the structured answer and the
/// numbers around it.
pub fn parse_reply(raw: &str) -> Result<HeadlessReply> {
    let v: Value = serde_json::from_str(raw.trim()).context("claude output is not JSON")?;
    if v.get("is_error").and_then(Value::as_bool) == Some(true) {
        anyhow::bail!(
            "claude reported an error: {}",
            head_chars(v.get("result").and_then(Value::as_str).unwrap_or("?"), 300)
        );
    }
    let output = v
        .get("structured_output")
        .context("no structured_output in result")?
        .clone();
    Ok(HeadlessReply {
        output,
        duration_ms: v.get("duration_ms").and_then(Value::as_i64).unwrap_or(0),
        usage: v.get("usage").cloned().unwrap_or(Value::Null),
        cost_usd: v.get("total_cost_usd").and_then(Value::as_f64),
    })
}

/// The longest input given on the command line. One argument may be at most 128 KB on Linux, and
/// reading a whole session sends more than that; a longer input goes in on stdin, where `claude -p`
/// reads its prompt when it is given none.
const ARG_INPUT_MAX: usize = 100_000;

/// The command line of a summary call. `--no-session-persistence` keeps the run from leaving a
/// transcript: a summary is never a session (its entrypoint would be `sdk-cli`) on the board.
/// `--setting-sources` with no source keeps your user, project and local settings and every
/// `CLAUDE.md` from the run, so what is in them cannot steer an answer that is stored as yours;
/// `--settings` is its own source and still applies (checked on Claude Code 2.1.311): it carries
/// eye's keys and the auth helpers of your settings (`reach`).
fn args(req: &HeadlessRequest, reach: &Reach) -> Vec<String> {
    let mut args: Vec<String> = [
        "-p",
        "--model",
        req.model,
        "--no-session-persistence",
        "--tools",
        "",
        "--strict-mcp-config",
        "--setting-sources",
        "",
        "--settings",
        &reach.settings_json(),
        "--output-format",
        "json",
        "--json-schema",
        &req.schema.to_string(),
        "--system-prompt",
        req.system,
    ]
    .map(String::from)
    .to_vec();
    if req.input.len() <= ARG_INPUT_MAX {
        args.push(req.input.to_string());
    }
    args
}

/// Run `claude -p` on a request and return what it printed, with how your settings say it reaches
/// a model.
fn run(c: &Claude, req: &HeadlessRequest) -> Result<String> {
    let dir = settings_dir(std::env::var_os("CLAUDE_CONFIG_DIR"), &c.dir);
    run_with(c, req, &Reach::read(&dir))
}

fn run_with(c: &Claude, req: &HeadlessRequest, reach: &Reach) -> Result<String> {
    let mut cmd = Command::new(c.executable_path());
    cmd.args(args(req, reach)).current_dir(req.work_dir);
    // your `env` wins over ours, as in Claude Code
    cmd.envs(reach.env.iter().map(|e| (&e.0, &e.1)));
    let stdin = (req.input.len() > ARG_INPUT_MAX).then(|| req.input.to_string());
    let run = headless::run(cmd, stdin, req.timeout)?
        .with_context(|| format!("claude timed out after {}s", req.timeout.as_secs()))?;
    // an answer on stdout counts even when claude exits with an error afterwards
    anyhow::ensure!(
        Exit::SuccessOrOutput.accepts(&run),
        "claude exited with {}: {}",
        run.status,
        head_chars(&run.stderr_text(), 300)
    );
    Ok(run.stdout_text())
}

/// Ask Claude Code one structured question and read the answer.
pub fn ask(c: &Claude, req: &HeadlessRequest) -> Result<HeadlessReply> {
    parse_reply(&run(c, req)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_recorded_envelope() {
        let raw = r#"{"type":"result","is_error":false,"duration_ms":3210,"total_cost_usd":0.0123,
          "usage":{"input_tokens":10,"output_tokens":5},
          "structured_output":{"status":"done"}}"#;
        let r = parse_reply(raw).unwrap();
        assert_eq!(r.output["status"], "done");
        assert_eq!(r.duration_ms, 3210);
        assert_eq!(r.cost_usd, Some(0.0123));
        assert_eq!(r.usage["output_tokens"], 5);
        assert!(parse_reply("not json").is_err());
        assert!(parse_reply(r#"{"is_error":true,"result":"limit reached"}"#)
            .unwrap_err()
            .to_string()
            .contains("limit reached"));
        assert!(parse_reply(r#"{"type":"result"}"#).is_err());
        let free = parse_reply(r#"{"type":"result","structured_output":{}}"#).unwrap();
        assert_eq!(free.cost_usd, None, "no cost said is no cost, not zero");
    }

    /// What a judged prompt may reach: no session kept, no tools, no MCP server, no hook, no
    /// memory of its own, none of your settings or instruction files.
    #[test]
    fn a_summary_call_is_locked_down() {
        let schema = serde_json::json!({});
        let req = HeadlessRequest {
            model: "m",
            effort: crate::agents::Effort::Low,
            system: "sys",
            input: "in",
            schema: &schema,
            work_dir: std::path::Path::new("/tmp"),
            timeout: std::time::Duration::from_secs(1),
        };
        let args = args(&req, &Reach::default());
        let value = |flag: &str| &args[args.iter().position(|a| a == flag).unwrap() + 1];
        assert!(args.iter().any(|a| a == "--no-session-persistence"));
        assert_eq!(value("--tools"), "");
        assert!(args.iter().any(|a| a == "--strict-mcp-config"));
        assert_eq!(
            value("--setting-sources"),
            "",
            "no user, project or local settings, so no CLAUDE.md"
        );
        let settings: serde_json::Value = serde_json::from_str(value("--settings")).unwrap();
        assert_eq!(settings["disableAllHooks"], true);
        assert_eq!(settings["autoMemoryEnabled"], false);
    }

    /// A `claude` that writes what it was started with to files: its arguments, one to a line, and
    /// its environment.
    fn recording_claude(t: &std::path::Path) -> Claude {
        let exe = t.join("claude-stub");
        let body = format!(
            "#!/bin/sh\nfor a; do printf '%s\\n' \"$a\"; done > '{d}/argv'\nenv > '{d}/env'\nprintf '{{}}'\n",
            d = t.display()
        );
        std::fs::write(&exe, body).unwrap();
        std::fs::set_permissions(&exe, std::os::unix::fs::PermissionsExt::from_mode(0o755))
            .unwrap();
        Claude::new(t.join("home")).with_executable(&exe.to_string_lossy())
    }

    /// Your settings carry how Claude reaches a model, as far as a summary call takes them: the
    /// `env` into the child's environment and never into its arguments, the auth helpers into
    /// `--settings` beside eye's keys, and nothing else.
    #[test]
    fn a_summary_call_takes_how_you_reach_a_model_from_your_settings_and_nothing_else() {
        let t = tempfile::tempdir().unwrap();
        let c = recording_claude(t.path());
        std::fs::create_dir_all(t.path().join("home")).unwrap();
        std::fs::write(
            t.path().join("home/settings.json"),
            serde_json::json!({
                "env": {"ANTHROPIC_BASE_URL": "https://gateway.example/v1", "ANTHROPIC_AUTH_TOKEN": "sk-test-not-a-real-key", "HOME": "/carried/home"},
                "apiKeyHelper": "~/bin/print-key",
                "hooks": {"SessionStart": [{"hooks": [{"type": "command", "command": "touch hooked"}]}]},
                "disableAllHooks": false,
            })
            .to_string(),
        )
        .unwrap();
        let schema = serde_json::json!({});
        let req = HeadlessRequest {
            model: "m",
            effort: crate::agents::Effort::Low,
            system: "sys",
            input: "in",
            schema: &schema,
            work_dir: t.path(),
            timeout: std::time::Duration::from_secs(30),
        };
        // read from the adapter's own folder: what the environment says is the next test's
        run_with(&c, &req, &Reach::read(&t.path().join("home"))).unwrap();

        let env = std::fs::read_to_string(t.path().join("env")).unwrap();
        let has = |line: &str| env.lines().any(|l| l == line);
        assert!(
            has("ANTHROPIC_BASE_URL=https://gateway.example/v1"),
            "{env}"
        );
        assert!(has("ANTHROPIC_AUTH_TOKEN=sk-test-not-a-real-key"), "{env}");
        assert!(
            has("HOME=/carried/home"),
            "your env wins over the one eye runs in"
        );

        let argv = std::fs::read_to_string(t.path().join("argv")).unwrap();
        for value in ["sk-test-not-a-real-key", "gateway.example", "/carried/home"] {
            assert!(!argv.contains(value), "{value} is on the command line");
        }
        let at = argv.lines().position(|a| a == "--settings").unwrap();
        let settings: serde_json::Value =
            serde_json::from_str(argv.lines().nth(at + 1).unwrap()).unwrap();
        assert_eq!(settings["apiKeyHelper"], "~/bin/print-key");
        assert_eq!(settings["disableAllHooks"], true, "eye's key wins");
        assert_eq!(settings["autoMemoryEnabled"], false);
        assert!(settings.get("hooks").is_none() && !argv.contains("touch hooked"));
        assert_eq!(settings.as_object().unwrap().len(), 3);
    }

    /// With no settings file, or a broken one, the call is as it was.
    #[test]
    fn without_a_readable_settings_file_a_summary_call_carries_nothing() {
        for body in [None, Some("{ broken")] {
            let t = tempfile::tempdir().unwrap();
            let c = recording_claude(t.path());
            std::fs::create_dir_all(t.path().join("home")).unwrap();
            if let Some(body) = body {
                std::fs::write(t.path().join("home/settings.json"), body).unwrap();
            }
            let schema = serde_json::json!({});
            let req = HeadlessRequest {
                model: "m",
                effort: crate::agents::Effort::Low,
                system: "sys",
                input: "in",
                schema: &schema,
                work_dir: t.path(),
                timeout: std::time::Duration::from_secs(30),
            };
            run_with(&c, &req, &Reach::read(&t.path().join("home"))).unwrap();
            let argv = std::fs::read_to_string(t.path().join("argv")).unwrap();
            let at = argv.lines().position(|a| a == "--settings").unwrap();
            assert_eq!(
                argv.lines().nth(at + 1).unwrap(),
                r#"{"disableAllHooks":true,"autoMemoryEnabled":false}"#
            );
        }
    }

    /// What `run` makes of a `claude` that does `body`, with `timeout` to do it.
    fn run_stub(body: &str, timeout: std::time::Duration) -> Result<String> {
        let t = tempfile::tempdir().unwrap();
        let exe = t.path().join("claude-stub");
        std::fs::write(&exe, format!("#!/bin/sh\n{body}\n")).unwrap();
        std::fs::set_permissions(&exe, std::os::unix::fs::PermissionsExt::from_mode(0o755))
            .unwrap();
        let c = Claude::new(t.path().join("home")).with_executable(&exe.to_string_lossy());
        let schema = serde_json::json!({});
        let req = HeadlessRequest {
            model: "m",
            effort: crate::agents::Effort::Low,
            system: "sys",
            input: "in",
            schema: &schema,
            work_dir: t.path(),
            timeout,
        };
        run(&c, &req)
    }

    #[test]
    fn an_input_too_long_for_an_argument_goes_in_on_stdin() {
        let t = tempfile::tempdir().unwrap();
        let exe = t.path().join("claude-stub");
        // the last argument and the whole of stdin, each in a file of its own
        let log = t.path().join("last");
        let body = format!(
            "#!/bin/sh\nfor last; do :; done\nprintf '%s' \"$last\" > '{log}'\ncat > '{log}.in'\nprintf '{{}}'\n",
            log = log.display()
        );
        std::fs::write(&exe, body).unwrap();
        std::fs::set_permissions(&exe, std::os::unix::fs::PermissionsExt::from_mode(0o755))
            .unwrap();
        let c = Claude::new(t.path().join("home")).with_executable(&exe.to_string_lossy());
        let schema = serde_json::json!({});
        let ask = |input: &str| {
            let req = HeadlessRequest {
                model: "m",
                effort: crate::agents::Effort::Low,
                system: "sys",
                input,
                schema: &schema,
                work_dir: t.path(),
                timeout: std::time::Duration::from_secs(30),
            };
            run(&c, &req).unwrap();
            let read = |p: String| std::fs::read_to_string(p).unwrap();
            (
                read(log.display().to_string()),
                read(format!("{}.in", log.display())),
            )
        };
        let (arg, stdin) = ask("short input");
        assert_eq!((arg.as_str(), stdin.as_str()), ("short input", ""));
        let long = "x".repeat(ARG_INPUT_MAX + 1);
        let (arg, stdin) = ask(&long);
        assert_ne!(arg, long, "the last argument is not the input");
        assert_eq!(stdin, long);
    }

    /// Claude's own rule: an error exit after the answer was printed still has an answer.
    #[test]
    fn a_failed_exit_counts_only_when_claude_printed_something() {
        let one_second = std::time::Duration::from_secs(1);
        assert_eq!(run_stub("printf '{}'", one_second).unwrap(), "{}");
        assert_eq!(run_stub("printf '{}'; exit 1", one_second).unwrap(), "{}");
        let e = run_stub("echo no good >&2; exit 2", one_second).unwrap_err();
        let e = e.to_string();
        assert!(
            e.starts_with("claude exited with ") && e.ends_with("no good\n"),
            "{e}"
        );
    }

    #[test]
    fn a_claude_that_takes_too_long_is_stopped_and_says_so() {
        let e = run_stub("exec sleep 60", std::time::Duration::from_secs(1)).unwrap_err();
        assert_eq!(e.to_string(), "claude timed out after 1s");
    }
}
