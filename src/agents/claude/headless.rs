//! One-shot questions to Claude Code without a session: `claude -p` with structured output. Runs
//! from an empty folder, keeps no transcript, loads no tools, MCP servers or hooks.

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

/// The command line of a summary call. `--no-session-persistence` keeps the run from leaving a
/// transcript: a summary is never a session (its entrypoint would be `sdk-cli`) on the board.
fn args(req: &HeadlessRequest) -> Vec<String> {
    [
        "-p",
        "--model",
        req.model,
        "--no-session-persistence",
        "--tools",
        "",
        "--strict-mcp-config",
        "--settings",
        r#"{"disableAllHooks":true,"autoMemoryEnabled":false}"#,
        "--output-format",
        "json",
        "--json-schema",
        &req.schema.to_string(),
        "--system-prompt",
        req.system,
        req.input,
    ]
    .map(String::from)
    .to_vec()
}

/// Run `claude -p` on a request and return what it printed.
fn run(c: &Claude, req: &HeadlessRequest) -> Result<String> {
    let mut cmd = Command::new(c.executable_path());
    cmd.args(args(req)).current_dir(req.work_dir);
    let run = headless::run(cmd, None, req.timeout)?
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
    /// memory of its own.
    #[test]
    fn a_summary_call_is_locked_down() {
        let schema = serde_json::json!({});
        let req = HeadlessRequest {
            model: "m",
            system: "sys",
            input: "in",
            schema: &schema,
            work_dir: std::path::Path::new("/tmp"),
            timeout: std::time::Duration::from_secs(1),
        };
        let args = args(&req);
        let value = |flag: &str| &args[args.iter().position(|a| a == flag).unwrap() + 1];
        assert!(args.iter().any(|a| a == "--no-session-persistence"));
        assert_eq!(value("--tools"), "");
        assert!(args.iter().any(|a| a == "--strict-mcp-config"));
        let settings: serde_json::Value = serde_json::from_str(value("--settings")).unwrap();
        assert_eq!(settings["disableAllHooks"], true);
        assert_eq!(settings["autoMemoryEnabled"], false);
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
            system: "sys",
            input: "in",
            schema: &schema,
            work_dir: t.path(),
            timeout,
        };
        run(&c, &req)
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
