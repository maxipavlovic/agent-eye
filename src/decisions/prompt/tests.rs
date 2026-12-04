use super::*;
use serde_json::json;

/// The system text exactly as it passed the check on 29 Nov 2026 (`notes/v0.6/b2-eval/extract.py`,
/// `SYSTEM`): Sonnet 96% of decisions and 95% of open questions right, in two parts 96% and 91%;
/// Codex `gpt-5.6-terra` 89.96% and 89%. A changed word is a different prompt: the check has to be
/// run again before this string is edited.
const PASSED: &str = r##"You read a coding session between a user and an AI agent and list (a) the decisions the user made or agreed to and (b) the questions still open when the session ended. eye shows them later in a per-project decision log, where the user looks things up with "what did we decide about X?".

DECISIONS: only choices meant to last.
- Count: project, product and design choices; scope that shapes the work; standing rules the user sets ("for all releases, ...").
- Don't count one-off requests about the current task: how to phrase or explain something, which model or tool to use for this run, names, or who does a small step.
- Don't count temporary holds ("don't reply yet", "wait until I've read it", "leave X out for now"), unless they clearly shape the work beyond the moment.
- The user must have said it, or agreed to it explicitly ("yes", "ok", "go with B", a pick in a multiple-choice question). An agent's proposal, plan or offer that the user never answered is NOT a decision. List it as an open question instead.
- Write each decision as what the user chose, in at most 100 characters. Status: accepted (went with it), rejected (said no to it), deferred (decided to do it later). A text that is already a "no" ("No Spot instances", "Drop option B") is accepted. Use rejected only when the text names the option the user turned down ("Make params required").
- quote: the user's own words that show the decision or the agreement, copied exactly, at most 80 characters.
- When the user later changes a decision, list only the final state.

OPEN QUESTIONS: things still unanswered or undecided at the LAST message.
- Count questions from either side, and agent proposals or offers the user never answered, even offhand ones.
- Don't count anything answered, decided or done later in the session.
- Don't count remarks or caveats that ask nothing.
- A question the agent later treated as settled without the user confirming it stays open.
- Write each as a question of at most 100 characters. quote: the words that raise it, copied exactly, at most 80 characters.

Prefer fewer, solid items over many weak ones. Don't list the same thing twice.

When PREVIOUS ITEMS are given, you see only the next part of the session: keep the earlier items, change one only when this part shows it changed (a decision reversed, a question answered), and add new ones."##;

#[test]
fn the_system_text_is_the_one_that_passed_word_for_word() {
    assert_eq!(SYSTEM, PASSED);
    // and it is the user's six rules, in the words the check used
    for rule in [
        "DECISIONS: only choices meant to last.",
        "An agent's proposal, plan or offer that the user never answered is NOT a decision.",
        "A text that is already a \"no\" (\"No Spot instances\", \"Drop option B\") is accepted.",
        "Don't count remarks or caveats that ask nothing.",
        "A question the agent later treated as settled without the user confirming it stays open.",
        "When PREVIOUS ITEMS are given, you see only the next part of the session",
    ] {
        assert!(SYSTEM.contains(rule), "{rule}");
    }
}

#[test]
fn the_schema_is_the_one_that_passed() {
    assert_eq!(
        schema(),
        json!({
            "type": "object",
            "properties": {
                "decisions": {"type": "array", "items": {"type": "object", "properties": {
                    "text": {"type": "string"},
                    "status": {"type": "string", "enum": ["accepted", "rejected", "deferred"]},
                    "quote": {"type": "string"}}, "required": ["text", "status", "quote"]}},
                "open_questions": {"type": "array", "items": {"type": "object", "properties": {
                    "text": {"type": "string"}, "quote": {"type": "string"}}, "required": ["text", "quote"]}},
            },
            "required": ["decisions", "open_questions"],
        })
    );
}

fn turn(who: Who, text: &str) -> Turn {
    Turn {
        who,
        text: text.into(),
        ts: None,
        full: text.chars().count(),
    }
}

#[test]
fn the_conversation_is_laid_out_as_in_the_check() {
    let turns = [turn(Who::User, "use A"), turn(Who::Agent, "done")];
    assert_eq!(
        input("login rework", None, &turns, 0),
        "SESSION: login rework\n\nCONVERSATION\n\n### USER (message 1)\nuse A\n\n### AGENT (message 2)\ndone"
    );
}

#[test]
fn a_later_part_carries_the_items_so_far_and_goes_on_numbering() {
    let previous = json!({"decisions": [], "open_questions": [{"text": "Who?", "quote": "who"}]});
    let turns = [turn(Who::User, "me")];
    let text = input("t", Some(&previous), &turns, 7);
    assert_eq!(
        text,
        format!(
            "SESSION: t\n\nPREVIOUS ITEMS (from the earlier part)\n{previous}\n\nCONVERSATION (next part)\n\n### USER (message 8)\nme"
        )
    );
    // an earlier part with nothing found still makes this the next part
    let none = json!({"decisions": [], "open_questions": []});
    assert!(input("t", Some(&none), &turns, 1).contains("CONVERSATION (next part)"));
}
