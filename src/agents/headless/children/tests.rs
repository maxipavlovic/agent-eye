use super::*;
use std::os::unix::process::CommandExt;
use std::os::unix::process::ExitStatusExt;
use std::process::{Child, Command};

/// A shell that sleeps, leading a group of its own, as a run's child does.
fn sleeper() -> Child {
    Command::new("sh")
        .args(["-c", "exec sleep 60"])
        .process_group(0)
        .spawn()
        .unwrap()
}

#[test]
fn a_full_table_refuses_and_a_freed_slot_is_used_again() {
    let table = [AtomicI32::new(0), AtomicI32::new(0)];
    assert_eq!(take(&table, 100), Some(0));
    assert_eq!(take(&table, 101), Some(1));
    assert_eq!(take(&table, 102), None, "no free slot");
    table[0].store(0, SeqCst);
    assert_eq!(take(&table, 103), Some(0), "the slot a finished run left");
}

#[test]
fn ending_the_table_kills_the_groups_in_it_and_no_other() {
    let (mut noted, mut other) = (sleeper(), sleeper());
    let table = [AtomicI32::new(0), AtomicI32::new(0), AtomicI32::new(0)];
    take(&table, noted.id() as libc::pid_t).unwrap();
    // the empty slots hold 0, which killpg would read as this very process's group
    end(&table);
    let status = noted.wait().unwrap();
    assert_eq!(status.signal(), Some(libc::SIGKILL));
    assert!(other.try_wait().unwrap().is_none(), "not noted, not ended");
    other.kill().unwrap();
    other.wait().unwrap();
}

#[test]
fn a_run_is_noted_until_it_is_dropped() {
    let slot = |n: &Noted| GROUPS[n.0].load(SeqCst);
    let noted = Noted::new(std::process::id()).unwrap();
    assert_eq!(slot(&noted), std::process::id() as libc::pid_t);
    let index = noted.0;
    drop(noted);
    assert_eq!(GROUPS[index].load(SeqCst), 0);
}
