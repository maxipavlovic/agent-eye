use super::*;
use std::os::unix::process::CommandExt;
use std::os::unix::process::ExitStatusExt;
use std::process::{Child, Command};
use std::time::{Duration, Instant};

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

fn is_noted(group: libc::pid_t) -> bool {
    GROUPS.iter().any(|g| g.load(SeqCst) == group)
}

/// Wait up to `secs` for `done`, and fail with `what` when it does not come true.
fn wait_for(what: &str, secs: u64, mut done: impl FnMut() -> bool) {
    let since = Instant::now();
    while !done() {
        assert!(since.elapsed() < Duration::from_secs(secs), "{what}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn a_run_leaves_the_table_when_its_child_is_reaped_not_when_its_pipes_close() {
    // A job the shell starts with job control gets a group of its own, out of reach of the group
    // kill, and holds the pipes open, so the run cannot return for a while. (Where there is no
    // job control the job dies with the group and the run is over at once: the test holds too.)
    let dir = tempfile::tempdir().unwrap();
    let pids = dir.path().join("pids");
    let mut cmd = Command::new("sh");
    cmd.args([
        "-c",
        r#"echo $$ > "$0"; (set -m; sleep 5 & echo $! >> "$0"); exit 0"#,
    ])
    .arg(&pids);
    let run = std::thread::spawn(move || {
        crate::agents::headless::run(cmd, None, Duration::from_secs(60))
    });
    let written = || -> Vec<libc::pid_t> {
        std::fs::read_to_string(&pids)
            .unwrap_or_default()
            .split_whitespace()
            .filter_map(|w| w.parse().ok())
            .collect()
    };
    wait_for("the child never started", 30, || !written().is_empty());
    let group = written()[0];
    wait_for("the child was never reaped", 30, || {
        // SAFETY: signal 0 only asks whether the process exists.
        unsafe { libc::kill(group, 0) != 0 }
    });
    wait_for(
        "the run still holds the table's slot of a child that is reaped",
        2,
        || !is_noted(group),
    );
    for helper in written().into_iter().skip(1) {
        // SAFETY: a signal to the job this test started.
        unsafe { libc::kill(helper, libc::SIGKILL) };
    }
    assert!(run.join().unwrap().unwrap().is_some());
}

/// What a runtime's handler does with a signal once the runtime is gone: nothing anyone sees.
extern "C" fn swallow(_: libc::c_int) {}

#[test]
fn after_serving_a_stop_signal_ends_the_daemon_and_an_ignored_hangup_stays_ignored() {
    const NAME: &str =
        "after_serving_a_stop_signal_ends_the_daemon_and_an_ignored_hangup_stays_ignored";
    const ALONE: &str = "EYE_TEST_SIGNALS_AFTER_SERVING";
    if std::env::var_os(ALONE).is_some() {
        // SAFETY: setting signal actions in a process that runs this test alone
        unsafe {
            libc::signal(libc::SIGHUP, libc::SIG_IGN);
            libc::signal(
                libc::SIGTERM,
                swallow as extern "C" fn(libc::c_int) as libc::sighandler_t,
            );
            end_runs_with_eye_after_serving();
            libc::raise(libc::SIGHUP);
            libc::raise(libc::SIGTERM);
        }
        // reached only when the SIGTERM was swallowed
        return;
    }
    // In a process of its own: a fork of this one would hold the files other tests have open
    // (the decisions lock among them) until it died, and change their signal actions.
    let module = module_path!().split_once("::").unwrap().1;
    let status = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", &format!("{module}::{NAME}"), "--nocapture"])
        .env(ALONE, "1")
        .status()
        .unwrap();
    assert_eq!(
        status.signal(),
        Some(libc::SIGTERM),
        "the hangup was ignored and the SIGTERM ended it, not {status:?}"
    );
}
