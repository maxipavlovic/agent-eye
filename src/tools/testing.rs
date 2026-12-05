//! Helpers the adapters' tool-call tests share.

use super::{ToolCall, ToolOutcome};
use serde_json::Value;

/// Failed results that use the words of a block and are not one: nothing refused the call before it
/// ran. Every adapter's outcome test runs them, and none may count as `blocked` or as a refusal of
/// yours. (`turns::testing::NOT_REFUSALS` is the same idea for the turn events; the ones here are
/// the shapes counted on real transcripts for tools.)
pub const NOT_BLOCKED: [&str; 9] = [
    "Exit code 126\nbash: ./scripts/check.sh: Permission denied",
    "Exit code 1\nfatal: could not read from remote repository.\nPermission denied (publickey).",
    "Exit code 1\n! [rejected]        main -> main (non-fast-forward)\nerror: failed to push some refs",
    "Exit code 1\n! [remote rejected] main -> main (permission denied)",
    "EACCES: permission denied, open '/etc/hosts'",
    "Permission denied: this account is not allowed to search mail",
    "Error: operation not allowed here",
    "Exit code 2\nBlocked: waiting for the lock held by another process",
    "Blocked: this sender is on the deny list",
];

/// The tool and outcome of each call.
pub fn outcomes(calls: &[ToolCall]) -> Vec<(&str, ToolOutcome)> {
    calls.iter().map(|c| (c.tool.as_str(), c.outcome)).collect()
}

/// Read `text` in two goes, split after its first `at` lines, as the scanner does when a file grows
/// between two reads. `read` turns some lines into calls and the carry, given the carry of the read
/// before (None for the first). Returns the calls of each read and the last carry.
pub fn read_in_two(
    text: &str,
    at: usize,
    read: impl Fn(Option<&Value>, &str) -> (Vec<ToolCall>, Option<Value>),
) -> (Vec<ToolCall>, Vec<ToolCall>, Option<Value>) {
    let lines: Vec<&str> = text.lines().collect();
    let (head, tail) = lines.split_at(at);
    let (first, carry) = read(None, &head.join("\n"));
    let (second, carry) = read(carry.as_ref(), &tail.join("\n"));
    (first, second, carry)
}

/// The calls that are not counted ahead of their message (`ToolCall::provisional`): a read that
/// ends on a refusal reports it, and the read that settles it reports it again.
pub fn settled(calls: Vec<ToolCall>) -> Vec<ToolCall> {
    calls.into_iter().filter(|c| !c.provisional).collect()
}

/// A read that stops at any line, and goes on from there, reports what one read of the whole text
/// does: the same calls in the same order and the same calls left waiting, whether the text is read
/// in two goes at any of its line boundaries or one line at a time. This is the rule a growing
/// transcript needs: no call counted twice, none lost. The calls counted ahead of their message
/// are left out of the comparison, which `settled` does for the callers that can have them.
pub fn assert_every_split_matches_whole(
    text: &str,
    read: impl Fn(Option<&Value>, &str) -> (Vec<ToolCall>, Option<Value>),
) {
    let lines: Vec<&str> = text.lines().collect();
    let (whole, whole_carry) = read(None, text);
    let whole = settled(whole);
    for at in 1..lines.len() {
        let (mut a, b, carry) = read_in_two(text, at, &read);
        a.extend(b);
        assert_eq!(settled(a), whole, "read in two goes, split after line {at}");
        assert_eq!(carry, whole_carry, "the carry, split after line {at}");
    }
    let mut each = vec![];
    let mut carry: Option<Value> = None;
    for line in &lines {
        let (calls, next) = read(carry.as_ref(), line);
        each.extend(calls);
        carry = next;
    }
    assert_eq!(settled(each), whole, "read one line at a time");
    assert_eq!(carry, whole_carry, "the carry, one line at a time");
}
