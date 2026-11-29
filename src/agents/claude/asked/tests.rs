use super::*;
use crate::agents::claude::Claude;
use crate::agents::Agent;
use std::collections::BTreeMap;

/// The shapes of one `AskUserQuestion` session, copied from real transcripts (counted 29 Nov: 132
/// calls, 395 questions, answers as one string or, three times, a list, notes on 14 answers, and a
/// repeat of the result with no time and no `toolUseResult` for 17 calls) with the words made up.
const FIXTURE: &str = include_str!("../../../../tests/fixtures/claude-asked.jsonl");

fn at(m: u32, s: u32) -> i64 {
    iso_to_ms(&format!("2026-11-02T10:{m:02}:{s:02}.000Z")).unwrap()
}

/// What one read of `text` reports, given the carry of the read before it (None for the first).
fn read_lines(carry: Option<&Value>, text: &str) -> (Vec<Asked>, Option<Value>) {
    let carry = carry.map(|c| serde_json::json!({ "asked": c }));
    let mut asking = Asking::resume(carry.as_ref());
    for line in text.lines() {
        let v: Value = serde_json::from_str(line).unwrap();
        let ty = v["type"].as_str().unwrap().to_string();
        asking.line(&v, &ty);
    }
    asking.finish()
}

fn whole(text: &str) -> Vec<Asked> {
    read_lines(None, text).0
}

fn by_key(items: Vec<Asked>) -> BTreeMap<String, Asked> {
    items.into_iter().map(|a| (a.key.clone(), a)).collect()
}

/// What the store does with the reads in turn: a settled question replaces what was there, an open
/// one only comes if nothing was.
fn merged(reads: Vec<Vec<Asked>>) -> BTreeMap<String, Asked> {
    let mut out = BTreeMap::new();
    for item in reads.into_iter().flatten() {
        if item.status != AskedStatus::Open || !out.contains_key(&item.key) {
            out.insert(item.key.clone(), item);
        }
    }
    out
}

fn item<'a>(items: &'a [Asked], key: &str) -> &'a Asked {
    items.iter().find(|a| a.key == key).unwrap()
}

#[test]
fn the_fixture_reads_as_questions_and_what_you_picked() {
    let items = whole(FIXTURE);
    assert_eq!(
        items.len(),
        7,
        "four, one, and two open: the Bash call is no question"
    );

    let a = item(&items, "toolu_ask1:0");
    assert_eq!(a.question, "Where should the demo keep its tokens?");
    assert_eq!(a.header, "Storage");
    assert_eq!(a.answers, ["OS keychain"]);
    assert_eq!(a.status, AskedStatus::Answered);
    assert_eq!((a.ts, a.answered_at), (at(1, 10), Some(at(2, 30))));
    // a preview beside the pick is the option's own, not something you typed
    assert_eq!(a.note, None);

    // several picks, and a label with a comma in it stays whole
    let a = item(&items, "toolu_ask1:1");
    assert_eq!(
        a.answers,
        ["Unit tests", "Lint, format and types", "Smoke run"]
    );

    // text typed instead of an option stays one pick
    let a = item(&items, "toolu_ask1:2");
    assert_eq!(a.answers, ["Whatever opens fastest on a small screen"]);

    // a note beside a pick
    let a = item(&items, "toolu_ask1:3");
    assert_eq!(a.answers, ["Next release"]);
    assert_eq!(a.note.as_deref(), Some("the docs are not ready"));

    // turned down: no pick; what you typed when you did goes on the call's first question
    let a = item(&items, "toolu_ask2:0");
    assert_eq!(a.status, AskedStatus::Declined);
    assert!(a.answers.is_empty());
    assert_eq!(a.note.as_deref(), Some("not now, ask me later"));
    assert_eq!(a.answered_at, Some(at(4, 30)));

    // no result yet
    for key in ["toolu_ask3:0", "toolu_ask3:1"] {
        let a = item(&items, key);
        assert_eq!(a.status, AskedStatus::Open);
        assert_eq!((a.ts, a.answered_at), (at(6, 0), None));
    }
}

#[test]
fn a_read_that_stops_at_any_line_and_goes_on_gives_what_one_read_does() {
    let lines: Vec<&str> = FIXTURE.lines().collect();
    let expected = by_key(whole(FIXTURE));
    for split in 1..lines.len() {
        let (head, tail) = lines.split_at(split);
        let (first, carry) = read_lines(None, &head.join("\n"));
        let (second, _) = read_lines(carry.as_ref(), &tail.join("\n"));
        assert_eq!(
            merged(vec![first, second]),
            expected,
            "read in two goes, split after line {split}"
        );
    }
    let mut each = vec![];
    let mut carry: Option<Value> = None;
    for line in &lines {
        let (items, next) = read_lines(carry.as_ref(), line);
        each.push(items);
        carry = next;
    }
    assert_eq!(merged(each), expected, "read one line at a time");
}

#[test]
fn a_call_with_no_result_yet_goes_in_the_carry_and_the_next_read_settles_it() {
    let lines: Vec<&str> = FIXTURE.lines().collect();
    // between the call (line 3) and its result (line 4)
    let (first, carry) = read_lines(None, &lines[..3].join("\n"));
    assert_eq!(first.len(), 4);
    assert!(first.iter().all(|a| a.status == AskedStatus::Open));
    assert!(carry.is_some());

    let (second, carry) = read_lines(carry.as_ref(), lines[3]);
    assert!(second
        .iter()
        .all(|a| a.status == AskedStatus::Answered && a.ts == at(1, 10)));
    assert_eq!(carry, None, "nothing waits any more");
}

#[test]
fn an_answer_with_no_text_is_no_answer_and_never_a_pick() {
    // the real shape of the first result, with the answers taken out one way each: empty text, a
    // list with nothing in it, the question missing from the answers
    for emptied in [
        serde_json::json!(""),
        serde_json::json!("  "),
        serde_json::json!([]),
        Value::Null,
    ] {
        let mut lines: Vec<Value> = FIXTURE
            .lines()
            .map(|l| serde_json::from_str(l).unwrap())
            .collect();
        let answers = &mut lines[3]["toolUseResult"]["answers"];
        let q = "Where should the demo keep its tokens?";
        if emptied.is_null() {
            answers.as_object_mut().unwrap().remove(q);
        } else {
            answers[q] = emptied.clone();
        }
        let text = lines
            .iter()
            .map(Value::to_string)
            .collect::<Vec<_>>()
            .join("\n");
        let items = whole(&text);
        let a = item(&items, "toolu_ask1:0");
        assert_eq!(a.status, AskedStatus::Declined, "answer {emptied}");
        assert!(a.answers.is_empty(), "answer {emptied}");
        // the other questions of the call keep their picks
        assert_eq!(item(&items, "toolu_ask1:3").status, AskedStatus::Answered);
    }
}

#[test]
fn an_answer_that_comes_as_a_list_is_the_list() {
    let mut lines: Vec<Value> = FIXTURE
        .lines()
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    lines[3]["toolUseResult"]["answers"]["Which checks should run before a release?"] =
        serde_json::json!(["Smoke run", "Manual review"]);
    let text = lines
        .iter()
        .map(Value::to_string)
        .collect::<Vec<_>>()
        .join("\n");
    assert_eq!(
        item(&whole(&text), "toolu_ask1:1").answers,
        ["Smoke run", "Manual review"]
    );
}

#[test]
fn picks_are_the_labels_that_fit_and_then_what_was_typed() {
    let q = Question {
        text: "Which?".into(),
        header: String::new(),
        multi: true,
        labels: ["A", "A, B", "C"].map(String::from).to_vec(),
    };
    let picks = |a: &str| q.picks(&Value::String(a.into()));
    assert_eq!(picks("A"), ["A"]);
    assert_eq!(picks("A, B"), ["A, B"], "the longest label that fits");
    assert_eq!(picks("A, C"), ["A", "C"]);
    assert_eq!(
        picks("C, my own idea, with a comma"),
        ["C", "my own idea, with a comma"]
    );
    assert_eq!(
        picks("only my own idea, with a comma"),
        ["only my own idea, with a comma"]
    );
    assert!(picks("").is_empty());
    // a question that took one pick never splits what you typed
    let single = Question { multi: false, ..q };
    assert_eq!(single.picks(&Value::String("A, C".into())), ["A, C"]);
}

#[test]
fn a_result_whose_call_this_read_never_saw_names_its_questions_itself() {
    // an answer read without its call: a session read before eye kept the carry
    let result = FIXTURE.lines().nth(3).unwrap();
    let items = whole(result);
    assert_eq!(items.len(), 4);
    let a = item(&items, "toolu_ask1:3");
    assert_eq!(a.status, AskedStatus::Answered);
    assert_eq!(a.answers, ["Next release"]);
    // the question's own time is not known: the time of the answer stands in
    assert_eq!((a.ts, a.answered_at), (at(2, 30), Some(at(2, 30))));
    // a call turned down says nothing about its questions, so none is made up
    assert!(whole(FIXTURE.lines().nth(8).unwrap()).is_empty());
}

#[test]
fn a_repeat_of_the_result_changes_nothing() {
    let lines: Vec<&str> = FIXTURE.lines().collect();
    // the real repeat (no time, no answers)
    let once = whole(&lines[..4].join("\n"));
    assert_eq!(whole(&lines[..5].join("\n")), once);
    // a repeat that has a time but no `toolUseResult`: the call still waits for the real result
    let mut echo: Value = serde_json::from_str(lines[4]).unwrap();
    echo["timestamp"] = "2026-11-02T10:01:20.000Z".into();
    let text = format!("{}\n{}\n{}", lines[1], lines[2], echo);
    assert!(whole(&text).iter().all(|a| a.status == AskedStatus::Open));
    // the real result twice: the first one settled it, with the time of the question
    let text = format!("{}\n{}\n{}\n{}", lines[1], lines[2], lines[3], lines[3]);
    let items = whole(&text);
    assert_eq!(items.len(), 4);
    assert!(items.iter().all(|a| a.ts == at(1, 10)));
}

#[test]
fn what_is_not_a_question_you_were_asked_is_left_out() {
    let lines: Vec<&str> = FIXTURE.lines().collect();
    // the call of another tool, with a result
    assert!(whole(&lines[5..7].join("\n")).is_empty());
    // a side chain (a sub-agent's) is not the session's own
    let mut call: Value = serde_json::from_str(lines[2]).unwrap();
    call["isSidechain"] = true.into();
    assert!(whole(&call.to_string()).is_empty());
    // a result of another tool that has an `answers` key and no list of questions
    let mut other: Value = serde_json::from_str(lines[3]).unwrap();
    other["message"]["content"][0]["tool_use_id"] = "toolu_other".into();
    other["toolUseResult"]
        .as_object_mut()
        .unwrap()
        .remove("questions");
    assert!(whole(&other.to_string()).is_empty());
    // a call with no questions
    let mut empty: Value = serde_json::from_str(lines[2]).unwrap();
    empty["message"]["content"][0]["input"] = serde_json::json!({"questions": []});
    assert!(whole(&empty.to_string()).is_empty());
}

#[test]
fn only_the_newest_open_calls_are_handed_on_and_every_one_is_still_reported() {
    let call = |n: usize| {
        let mut v: Value = serde_json::from_str(FIXTURE.lines().nth(2).unwrap()).unwrap();
        v["message"]["content"][0]["id"] = format!("toolu_many{n:02}").into();
        v.to_string()
    };
    let text = (0..PENDING_CAP + 8)
        .map(call)
        .collect::<Vec<_>>()
        .join("\n");
    let (items, carry) = read_lines(None, &text);
    assert_eq!(items.len(), (PENDING_CAP + 8) * 4);
    let carried = carry.unwrap();
    let carried = carried.as_array().unwrap();
    assert_eq!(carried.len(), PENDING_CAP);
    assert_eq!(carried[0][0], "toolu_many08");
}

#[test]
fn the_claude_adapter_reports_the_questions_of_a_transcript_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("s.jsonl");
    std::fs::write(&path, FIXTURE).unwrap();
    // a line still being written is left for the next read
    std::fs::write(&path, format!("{FIXTURE}{{\"type\":\"user\"")).unwrap();
    let items = Claude::new(dir.path().to_path_buf()).asked(&path).unwrap();
    assert_eq!(by_key(items), by_key(whole(FIXTURE)));
}
