//! How much a night reads: the thirty sessions, what is left of the night's characters, a session
//! longer than one call, and an agent that cannot be asked.

use super::*;

#[test]
fn a_failing_agent_stops_the_night_and_changes_nothing_and_a_garbled_answer_fails_one_session() {
    let mut e = Env::new();
    e.write(SID, CWD, &TALK);
    e.agent.breaks(Some(Break::Fail));
    let out = e.run();
    assert_eq!((out.read, out.waiting), (0, 1));
    assert!(out.stopped.as_deref().unwrap().contains("usage limit"));
    assert_eq!(e.marker(SID), None);
    assert!(items::all(&e.db.conn).unwrap().is_empty());

    e.agent.breaks(Some(Break::Garble));
    let out = e.run();
    assert_eq!((out.read, out.failed, out.stopped), (0, 1, None));
    assert_eq!(e.marker(SID), None);

    // the next night it is read, as if nothing had happened
    e.agent.breaks(None);
    assert_eq!(e.run().read, 1);
    assert_eq!(e.marker(SID).unwrap().messages, 8);
}

pub(super) fn sessions(e: &mut Env, n: usize, lines: &[(char, &str)]) {
    for i in 0..n {
        let sid = format!("bbbbbbbb-0000-4000-8000-{i:012}");
        e.write(&sid, CWD, lines);
        // newest first is by activity: later sessions are newer
        e.db.conn
            .execute(
                "UPDATE session SET last_activity_at=?2 WHERE id=?1",
                rusqlite::params![sid, START + i as i64 * 1000],
            )
            .unwrap();
    }
}

#[test]
fn when_the_agent_cannot_be_asked_the_session_and_every_one_after_it_wait() {
    let mut e = Env::new();
    sessions(&mut e, 3, &[('u', "pick one"), ('a', "ok")]);
    e.agent.breaks(Some(Break::Fail));
    let out = e.run();
    assert_eq!((out.read, out.waiting, out.failed), (0, 3, 0));
    assert_eq!(
        e.agent.calls().len(),
        1,
        "the night stops at the first refusal"
    );
}

#[test]
fn a_night_reads_at_most_thirty_sessions_newest_first_and_the_rest_wait() {
    let mut e = Env::new();
    sessions(
        &mut e,
        NIGHTLY_SESSIONS + 2,
        &[('u', "pick one"), ('a', "ok")],
    );
    let out = e.run();
    assert_eq!((out.read, out.waiting), (NIGHTLY_SESSIONS, 2));
    let unread: Vec<String> = (0..NIGHTLY_SESSIONS + 2)
        .map(|i| format!("bbbbbbbb-0000-4000-8000-{i:012}"))
        .filter(|sid| e.marker(sid).is_none())
        .collect();
    // the two oldest wait
    assert_eq!(
        unread,
        [
            "bbbbbbbb-0000-4000-8000-000000000000",
            "bbbbbbbb-0000-4000-8000-000000000001"
        ]
    );
    let out = e.run();
    assert_eq!((out.read, out.waiting), (2, 0));
    assert_eq!(e.agent.calls().len(), NIGHTLY_SESSIONS + 2);
}

/// A session of `n` long messages and short replies: about 4,000 characters for each of yours.
pub(super) fn long_talk(n: usize) -> Vec<(char, String)> {
    (0..n)
        .flat_map(|i| {
            [
                ('u', format!("{i} {}", "w".repeat(3_990))),
                ('a', "ok".to_string()),
            ]
        })
        .collect()
}

pub(super) fn long_lines(talk: &[(char, String)]) -> Vec<(char, &str)> {
    talk.iter().map(|(c, t)| (*c, t.as_str())).collect()
}

#[test]
fn a_session_that_does_not_fit_in_what_is_left_of_the_night_waits_for_the_next() {
    let mut e = Env::new();
    // 100 messages of 4,000 characters: 400,000 for each session, and 3,000,000 for a night
    let talk = long_talk(100);
    for i in 0..8 {
        let sid = format!("cccccccc-0000-4000-8000-{i:012}");
        e.write(&sid, CWD, &long_lines(&talk));
        e.db.conn
            .execute(
                "UPDATE session SET last_activity_at=?2 WHERE id=?1",
                rusqlite::params![sid, START + i * 1000],
            )
            .unwrap();
    }
    let out = e.run();
    assert_eq!((out.read, out.waiting), (7, 1));
    assert_eq!(e.run().read, 1);
}

#[test]
fn a_session_longer_than_one_call_is_read_a_part_a_night_and_the_rest_is_still_to_read() {
    let mut e = Env::new();
    // 130 messages of 4,000 characters: more than one call takes
    let talk = long_talk(130);
    e.write(SID, CWD, &long_lines(&talk));
    let night = e.run();
    // read, and still to read: `--read all` does not say everything is read while a part waits
    assert_eq!((night.read, night.waiting), (1, 1));
    let m = e.marker(SID).unwrap();
    assert!(
        m.messages > 100 && m.messages < talk.len(),
        "{}",
        m.messages
    );
    // the session is still due: its marker keeps it so
    assert_eq!(m.at, 0);
    let night = e.run();
    assert_eq!((night.read, night.waiting), (1, 0));
    let m = e.marker(SID).unwrap();
    assert_eq!(m.messages, talk.len());
    assert_ne!(m.at, 0);
    let calls = e.agent.calls();
    assert_eq!(calls.len(), 2);
    assert!(
        calls[1].2.contains("PREVIOUS ITEMS") && calls[1].2.contains("CONVERSATION (next part)")
    );
    // every one of your messages was read once, in order
    let (decisions, _) = e.standing(SID);
    assert_eq!(decisions.len(), 130);
    assert_eq!(e.run().read, 0);
}
