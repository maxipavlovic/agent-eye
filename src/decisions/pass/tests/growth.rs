//! A turn grows after it was read: an agent that goes on speaking when a background task ends, with
//! no prompt of yours between, adds to the reply it had begun. The marker has to know.

use super::*;
use crate::agents::Agent;
use crate::decisions::convo::conversation;

/// A real-shaped session (`tests/fixtures/claude-dialogue.jsonl`): questions and their answers, a
/// background task and its notice, a plan, long replies. Its id and folder are its own.
const DIALOGUE: &str = include_str!("../../../../tests/fixtures/claude-dialogue.jsonl");
const DIALOGUE_SID: &str = "dddddddd-0000-4000-8000-000000000008";

impl Env {
    /// A Claude transcript made of these lines as they are, indexed.
    fn write_lines(&mut self, sid: &str, lines: &[&str]) {
        let path = self
            .tmp
            .path()
            .join(format!("claude/projects/-work-demo/{sid}.jsonl"));
        std::fs::write(path, lines.join("\n") + "\n").unwrap();
        crate::scan::scan(&mut self.db, &self.cfg, false).unwrap();
    }

    /// The turns the pass would read of a transcript of these lines.
    fn turns(&self, sid: &str) -> Vec<Turn> {
        let path = self
            .tmp
            .path()
            .join(format!("claude/projects/-work-demo/{sid}.jsonl"));
        conversation(&self.agent.read_dialogue(&path).unwrap())
    }

    /// The input of the nth question put to the model.
    fn input(&self, n: usize) -> String {
        self.agent.calls()[n].2.clone()
    }
}

/// The lines of the background-task case: the agent says it started a job, the job ends, and the
/// agent speaks again with a question, all in one turn of the conversation.
const TASK: [(char, &str); 4] = [
    ('u', "run the long check in the background"),
    ('a', "Started. I will report when it ends."),
    (
        'u',
        "<task-notification><task-id>x</task-id><status>completed</status></task-notification>",
    ),
    (
        'a',
        "The check failed on two tests. Should I drop the flaky one or fix it properly?",
    ),
];

#[test]
fn what_the_agent_says_after_a_background_task_ends_is_read_the_night_after() {
    let mut e = Env::new();
    e.write(SID, CWD, &TASK[..2]);
    assert_eq!(e.run().read, 1);
    let m = e.marker(SID).unwrap();
    assert_eq!(m.messages, 2);
    assert_eq!(m.last_chars, "Started. I will report when it ends.".len());
    assert!(e.standing(SID).1.is_empty());

    // the notice is no prompt, so the new words join the reply that was read: two turns still
    e.write(SID, CWD, &TASK);
    assert_eq!(e.turns(SID).len(), 2);
    let out = e.run();
    assert_eq!((out.read, out.waiting, out.failed), (1, 0, 0));

    // the turn that grew goes again, from its start, as the next part with the items so far
    let second = e.input(1);
    assert!(
        second.contains("PREVIOUS ITEMS (from the earlier part)\n{"),
        "{second}"
    );
    assert!(
        second
            .contains("CONVERSATION (next part)\n\n### AGENT (message 2)\nStarted. I will report"),
        "{second}"
    );
    assert!(second.contains("The check failed on two tests. Should I drop the flaky one"));
    assert!(!second.contains("### USER (message 1)"), "{second}");
    // and the question in it is found
    let (_, open) = e.standing(SID);
    assert_eq!(open.len(), 1, "{open:?}");
    assert!(open[0].1.contains("drop the flaky one"));
    let m = e.marker(SID).unwrap();
    assert_eq!(m.messages, 2);
    assert_eq!(m.last_chars, e.turns(SID)[1].full);

    // nothing grew since: nobody is asked
    assert_eq!(e.run().read, 0);
    assert_eq!(e.agent.calls().len(), 2);
}

#[test]
fn a_turn_that_grew_and_a_turn_after_it_are_read_together() {
    let mut e = Env::new();
    e.write(SID, CWD, &TASK[..2]);
    e.run();
    // the reply grew and you wrote again, before the night
    let more = [TASK[0], TASK[1], TASK[2], TASK[3], ('u', "fix it properly")];
    e.write(SID, CWD, &more);
    assert_eq!(e.run().read, 1);
    let second = e.input(1);
    assert!(
        second.contains("### AGENT (message 2)\nStarted."),
        "{second}"
    );
    assert!(
        second.contains("### USER (message 3)\nfix it properly"),
        "{second}"
    );
    assert_eq!(e.marker(SID).unwrap().messages, 3);
}

#[test]
fn a_marker_with_no_length_trusts_the_turn_count_and_gets_its_length_at_the_next_read() {
    let mut e = Env::new();
    e.write(SID, CWD, &TASK[..2]);
    e.run();
    // a marker an earlier build of schema 19 made: the count, and no length
    e.db.conn
        .execute("UPDATE decision_state SET last_chars=0", [])
        .unwrap();
    e.write(SID, CWD, &TALK);
    e.run();
    let m = e.marker(SID).unwrap();
    assert_eq!((m.messages, m.last_chars), (8, "Should I tag it?".len()));
}

/// Where the pass goes on after `before` was read, as the turns of `after` say.
fn goes_on_at(before: &[Turn], after: &[Turn]) -> usize {
    match (before.last(), after.get(before.len().saturating_sub(1))) {
        (Some(was), Some(now)) if now.full != was.full => before.len() - 1,
        _ => before.len(),
    }
}

/// The ends of the fixture's lines that hold a turn of the dialogue, as line counts: cutting
/// the file at each is one read of the session on one night and the rest on the next.
fn splits() -> Vec<usize> {
    (1..DIALOGUE.lines().count()).collect()
}

#[test]
fn a_session_read_in_two_steps_cut_at_every_line_gives_what_one_read_gives_and_loses_no_words() {
    let lines: Vec<&str> = DIALOGUE.lines().collect();
    let mut whole = Env::new();
    whole.write_lines(DIALOGUE_SID, &lines);
    assert_eq!(whole.run().read, 1);
    let all = whole.turns(DIALOGUE_SID);
    assert_eq!(all.len(), 12, "the fixture is twelve turns of the dialogue");
    let standing = whole.standing(DIALOGUE_SID);
    assert!(!standing.0.is_empty() && !standing.1.is_empty());

    for cut in splits() {
        let mut e = Env::new();
        e.write_lines(DIALOGUE_SID, &lines[..cut]);
        e.run();
        let before = e.turns(DIALOGUE_SID);
        e.write_lines(DIALOGUE_SID, &lines);
        let night = e.run();
        let changed = e.turns(DIALOGUE_SID) != before;
        assert_eq!(night.read, usize::from(changed), "cut at {cut}");
        assert_eq!(e.standing(DIALOGUE_SID), standing, "cut at {cut}");
        assert_eq!(e.marker(DIALOGUE_SID).unwrap().messages, all.len());
        assert_eq!(e.marker(DIALOGUE_SID).unwrap().last_chars, all[11].full);

        // every word reached the model: each turn of the whole is in what was sent, as far as the
        // cut leaves it, and a turn that did not change is sent once
        let sent: String = e.agent.calls().iter().map(|c| c.2.as_str()).collect();
        for (i, t) in all.iter().enumerate() {
            let rendered = format!("### {} (message {})\n{}", who(t), i + 1, t.text);
            assert!(
                sent.contains(&rendered),
                "cut at {cut}: turn {} is lost",
                i + 1
            );
        }
        if changed {
            let from = goes_on_at(&before, &all);
            let second = e.input(e.agent.calls().len() - 1);
            for i in 0..all.len() {
                let header = format!("(message {})\n", i + 1);
                assert_eq!(
                    second.contains(&header),
                    i >= from,
                    "cut at {cut}: message {} of the second night, which goes on at {}",
                    i + 1,
                    from + 1
                );
            }
        }
    }
}

fn who(t: &Turn) -> &'static str {
    match t.who {
        Who::User => "USER",
        Who::Agent => "AGENT",
    }
}

#[test]
fn a_session_read_a_line_a_night_gives_what_one_read_gives() {
    let lines: Vec<&str> = DIALOGUE.lines().collect();
    let mut whole = Env::new();
    whole.write_lines(DIALOGUE_SID, &lines);
    whole.run();
    let mut e = Env::new();
    let mut states: Vec<(usize, usize)> = vec![];
    for upto in 1..=lines.len() {
        e.write_lines(DIALOGUE_SID, &lines[..upto]);
        e.run();
        let turns = e.turns(DIALOGUE_SID);
        let state = (turns.len(), turns.last().map_or(0, |t| t.full));
        if states.last() != Some(&state) {
            states.push(state);
        }
        assert_eq!(
            e.marker(DIALOGUE_SID).map(|m| (m.messages, m.last_chars)),
            Some(state)
        );
    }
    assert_eq!(e.standing(DIALOGUE_SID), whole.standing(DIALOGUE_SID));
    // the model was asked once for each night the conversation changed in
    assert_eq!(e.agent.calls().len(), states.len());
}
