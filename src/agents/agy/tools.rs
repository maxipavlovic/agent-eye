//! The tool calls of an agy log, for `tool_day`. A `PLANNER_RESPONSE` step lists the calls the model
//! made (`tool_calls`: a name and its arguments, no id), and the `GENERIC` steps that follow hold
//! their results, one for each call, in the order of the calls. So the results are paired by order:
//! the calls of a model step wait in a queue, and each result step takes the first. The next model
//! step or prompt drops a call that got no result (the session was killed), so a missing result
//! cannot shift the pairs after it. A call waiting at the end of a read is carried to the next.
//!
//! How a result step ends its call (counted on real logs, `docs/agents.md`):
//! - status `DONE` or `RUNNING` (a command that went on as a background task): `ok`;
//! - `ERROR` whose error begins "permission check failed for": `declined` when it says "user denied
//!   permission to run command", else `blocked` (the real one ends "Matches user-configured deny
//!   rule");
//! - any other `ERROR`, and `INVALID` (the model wrote the arguments wrongly): `error`.
//!
//! agy records no exit code for a command, so one that exits non-zero reads as `ok`.

use super::log::Step;
use crate::tools::programs::programs;
use crate::tools::{ToolCall, ToolOutcome};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// The outcomes agy can report. `interrupted` is not one: a stopped turn leaves no step. `unknown`
/// is not either: the real `INVALID` calls are arguments the model wrote wrongly, and no record
/// says a tool does not exist.
pub(super) const OUTCOMES: [ToolOutcome; 4] = [
    ToolOutcome::Ok,
    ToolOutcome::Error,
    ToolOutcome::Blocked,
    ToolOutcome::Declined,
];

/// What a refusal by agy's permission check begins with. The command it names follows, in quotes.
const CHECK: &str = "permission check failed for ";
/// How the refusal of a rule ends: the command it names comes before, never after.
const RULE_END: &str = "Matches user-configured deny rule";
/// What the refusal of you says after the command it names.
const USER_DENIED: &str = "\": user denied permission to run command:";

/// A call as it is carried between reads.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct Call {
    ts: i64,
    tool: String,
    programs: Vec<String>,
    #[serde(default)]
    starts: Vec<String>,
}

/// What a read leaves for the next one.
#[derive(Debug, Default, Serialize, Deserialize)]
struct Carry {
    /// The calls of the last model step that have no result yet, in order.
    open: Vec<Call>,
}

/// Pairs the calls of the steps it is shown, in log order.
pub(super) struct Tools {
    carry: Carry,
    done: Vec<ToolCall>,
}

impl Tools {
    /// Start from what an earlier read carried under `tools` in `carry` (None: nothing waits).
    pub(super) fn resume(carry: Option<&Value>) -> Tools {
        Tools {
            carry: carry
                .and_then(|c| c.get("tools"))
                .and_then(|c| serde_json::from_value(c.clone()).ok())
                .unwrap_or_default(),
            done: vec![],
        }
    }

    /// Take one step.
    pub(super) fn step(&mut self, s: &Step) {
        match s.kind.as_str() {
            "USER_INPUT" => self.carry.open.clear(),
            "PLANNER_RESPONSE" => {
                self.carry.open.clear();
                let Some(ts) = s.ts else {
                    return;
                };
                for (name, args) in &s.tools {
                    let ran = match (
                        name.as_str(),
                        args.get("CommandLine").and_then(Value::as_str),
                    ) {
                        ("run_command", Some(line)) => programs(line),
                        _ => Default::default(),
                    };
                    self.carry.open.push(Call {
                        ts,
                        tool: name.clone(),
                        programs: ran.all,
                        starts: ran.starts,
                    });
                }
            }
            "GENERIC" if !self.carry.open.is_empty() => {
                let call = self.carry.open.remove(0);
                self.done.push(ToolCall {
                    ts: call.ts,
                    tool: call.tool,
                    outcome: outcome(s),
                    programs: call.programs,
                    starts: call.starts,
                    out_bytes: s.content.len() as i64,
                    provisional: false,
                });
            }
            _ => {}
        }
    }

    /// The calls whose result was read, and what to carry to the next read, to put under `tools`.
    pub(super) fn finish(self) -> (Vec<ToolCall>, Option<Value>) {
        let carry = (!self.carry.open.is_empty())
            .then(|| serde_json::to_value(&self.carry).ok())
            .flatten();
        (self.done, carry)
    }
}

/// How a result step says its call ended.
fn outcome(s: &Step) -> ToolOutcome {
    match (s.status.as_str(), s.error.as_deref().map(str::trim)) {
        ("ERROR", Some(e)) if e.starts_with(CHECK) => {
            if e.trim_end_matches('.').ends_with(RULE_END) {
                ToolOutcome::Blocked
            } else if e.contains(USER_DENIED) {
                ToolOutcome::Declined
            } else {
                ToolOutcome::Blocked
            }
        }
        ("ERROR" | "INVALID", _) => ToolOutcome::Error,
        _ => ToolOutcome::Ok,
    }
}

#[cfg(test)]
mod tests;
