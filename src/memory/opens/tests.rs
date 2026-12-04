use super::*;
use crate::agents::Agent;
use crate::memory::testing::{
    read_record, shell_record, store, touch, write_record, World, DAY_MS, NOW,
};

fn stores(w: &World) -> Vec<MemoryStore> {
    w.agent().memory_stores()
}

fn read(w: &World, file: &str) -> String {
    read_record(NOW - DAY_MS, &w.mem.join(file))
}

fn refresh_at(w: &World, now: i64) -> Opens {
    refresh(&w.db, &w.agent(), &stores(w), now).unwrap()
}

fn sessions(o: &Opens, now: i64, file: &str) -> i64 {
    o.uses("memory index", now)
        .get(file)
        .map_or(0, |u| u.sessions)
}

#[test]
fn a_session_and_its_sub_agent_count_as_one_session_and_two_files() {
    let w = World::new();
    w.transcript("-p", "s1", &[read(&w, "a.md")], NOW - DAY_MS);
    w.subagent(
        "-p",
        "s1",
        "agent-1",
        &[
            shell_record(NOW - DAY_MS, &format!("cat {}/b.md", w.mem.display())),
            read(&w, "a.md"),
        ],
        NOW - DAY_MS,
    );
    w.transcript("-p", "s2", &[read(&w, "a.md")], NOW - 2 * DAY_MS);
    let o = refresh_at(&w, NOW);
    // a: opened by s1 (in both its transcript and its sub-agent's) and by s2; b: by s1's sub-agent
    assert_eq!(sessions(&o, NOW, "a.md"), 2);
    assert_eq!(sessions(&o, NOW, "b.md"), 1);
    assert_eq!(sessions(&o, NOW, "c.md"), 0);
    assert_eq!(o.uses("memory index", NOW)["a.md"].last, NOW - DAY_MS);
}

#[test]
fn a_write_is_not_a_use() {
    let w = World::new();
    w.transcript(
        "-p",
        "s1",
        &[
            write_record(NOW - DAY_MS, &w.mem.join("a.md")),
            shell_record(NOW - DAY_MS, &format!("echo x >> {}/b.md", w.mem.display())),
        ],
        NOW - DAY_MS,
    );
    assert!(refresh_at(&w, NOW).uses("memory index", NOW).is_empty());
}

#[test]
fn reading_the_same_transcripts_again_adds_nothing() {
    let w = World::new();
    w.transcript("-p", "s1", &[read(&w, "a.md")], NOW - DAY_MS);
    let first = refresh_at(&w, NOW);
    let second = refresh_at(&w, NOW + 1000);
    assert_eq!(
        first.uses("memory index", NOW),
        second.uses("memory index", NOW)
    );
    // the whole window read from scratch says the same
    w.db.meta_set(&key("claude"), "{}").unwrap();
    let again = refresh_at(&w, NOW);
    assert_eq!(
        first.uses("memory index", NOW),
        again.uses("memory index", NOW)
    );
}

#[test]
fn an_open_added_after_the_last_read_is_found_by_the_next() {
    let w = World::new();
    let p = w.transcript("-p", "s1", &[read(&w, "a.md")], NOW - 2 * DAY_MS);
    refresh_at(&w, NOW - DAY_MS);
    let mut text = std::fs::read_to_string(&p).unwrap();
    text += &read_record(NOW - 1000, &w.mem.join("b.md"));
    text.push('\n');
    std::fs::write(&p, text).unwrap();
    touch(&p, NOW - 1000);
    let o = refresh_at(&w, NOW);
    assert_eq!(
        (sessions(&o, NOW, "a.md"), sessions(&o, NOW, "b.md")),
        (1, 1)
    );
}

#[test]
fn a_transcript_that_has_not_changed_since_the_last_read_is_not_read_again() {
    let w = World::new();
    let p = w.transcript("-p", "s1", &[read(&w, "a.md")], NOW - 5 * DAY_MS);
    refresh_at(&w, NOW - DAY_MS);
    // rewritten with other content but the old time: a read would find c.md
    std::fs::write(&p, format!("{}\n", read(&w, "c.md"))).unwrap();
    touch(&p, NOW - 5 * DAY_MS);
    let o = refresh_at(&w, NOW);
    assert_eq!(
        (sessions(&o, NOW, "a.md"), sessions(&o, NOW, "c.md")),
        (1, 0)
    );
}

#[test]
fn an_open_older_than_the_window_is_dropped() {
    let w = World::new();
    w.transcript(
        "-p",
        "s1",
        &[
            read_record(NOW - 31 * DAY_MS, &w.mem.join("old.md")),
            read(&w, "new.md"),
        ],
        NOW - DAY_MS,
    );
    let o = refresh_at(&w, NOW);
    assert_eq!(
        (sessions(&o, NOW, "old.md"), sessions(&o, NOW, "new.md")),
        (0, 1)
    );
    // and a file opened yesterday is out of the window a month on
    assert_eq!(sessions(&o, NOW + 20 * DAY_MS, "new.md"), 1);
    assert_eq!(sessions(&o, NOW + 30 * DAY_MS, "new.md"), 0);
}

#[test]
fn the_oldest_transcript_says_how_far_back_the_opens_reach() {
    let w = World::new();
    w.transcript("-p", "s1", &[read(&w, "a.md")], NOW - 12 * DAY_MS);
    w.transcript("-p", "s2", &[read(&w, "a.md")], NOW - DAY_MS);
    assert_eq!(refresh_at(&w, NOW).covered_days(NOW), 12);
    w.transcript("-p", "s0", &[read(&w, "a.md")], NOW - 80 * DAY_MS);
    assert_eq!(refresh_at(&w, NOW).covered_days(NOW), 30);
}

#[test]
fn no_transcripts_cover_no_days() {
    let w = World::new();
    assert_eq!(refresh_at(&w, NOW).covered_days(NOW), 0);
}

#[test]
fn a_session_in_a_temp_or_other_left_out_folder_counts() {
    // memory is global: opens do not go through the session list or its gates
    let w = World::new();
    w.transcript(
        "-private-tmp-scratch",
        "s1",
        &[read(&w, "a.md")],
        NOW - DAY_MS,
    );
    assert_eq!(sessions(&refresh_at(&w, NOW), NOW, "a.md"), 1);
}

#[test]
fn a_store_added_later_is_read_over_the_whole_window() {
    let w = World::new();
    let other = w.tmp.path().join("other-memory");
    std::fs::create_dir_all(&other).unwrap();
    w.transcript(
        "-p",
        "s1",
        &[read_record(NOW - 10 * DAY_MS, &other.join("x.md"))],
        NOW - 10 * DAY_MS,
    );
    refresh_at(&w, NOW - 5 * DAY_MS);
    let mut both = stores(&w);
    let mut second = store(&other);
    second.store = "second".into();
    both.push(second);
    let o = refresh(&w.db, &w.agent(), &both, NOW).unwrap();
    assert_eq!(o.uses("second", NOW)["x.md"].sessions, 1);
}

#[test]
fn what_is_kept_holds_no_session_id_path_or_text() {
    let w = World::new();
    w.transcript("-p", "session-abc123", &[read(&w, "a.md")], NOW - DAY_MS);
    refresh_at(&w, NOW);
    let kept = w.db.meta_get(&key("claude")).unwrap().unwrap();
    assert!(!kept.contains("session-abc123"), "{kept}");
    assert!(
        !kept.contains(&w.mem.to_string_lossy().into_owned()),
        "{kept}"
    );
    assert!(kept.contains("a.md"));
    assert_eq!(Opens::load(&w.db, "claude").unwrap().stores.len(), 1);
}

#[test]
fn nothing_kept_is_no_opens() {
    let w = World::new();
    assert!(Opens::load(&w.db, "claude").is_none());
}

#[test]
fn a_transcript_that_cannot_be_read_does_not_stop_the_others() {
    let w = World::new();
    w.transcript("-p", "s1", &[read(&w, "a.md")], NOW - DAY_MS);
    let broken = w.transcript("-p", "s2", &[read(&w, "b.md")], NOW - DAY_MS);
    std::fs::write(&broken, [0xff, 0xfe, b'\n']).unwrap();
    touch(&broken, NOW - DAY_MS);
    assert_eq!(sessions(&refresh_at(&w, NOW), NOW, "a.md"), 1);
}
