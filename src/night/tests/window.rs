//! The night window: its edges, a night that crosses midnight, a run kept for a later night.

use super::*;

#[test]
fn runs_start_only_inside_the_window_edges() {
    let cfg = cfg_with("");
    for (hm, starts) in [
        ("00:59", false),
        ("01:00", true),
        ("06:59", true),
        ("07:00", false),
        ("12:00", false),
    ] {
        let mut db = db_with(1, "2026-11-21");
        let f = Fake::new("2026-11-21", hm);
        assert_eq!(!tick(&mut db, &f, &cfg).started.is_empty(), starts, "{hm}");
    }
}

#[test]
fn a_window_that_crosses_midnight_works_on_both_sides() {
    let cfg = cfg_with("window = \"23:00-05:00\"");
    for (day, hm, starts) in [
        ("2026-11-21", "22:59", false),
        ("2026-11-21", "23:00", true),
        ("2026-11-22", "02:00", true),
        ("2026-11-22", "04:59", true),
        ("2026-11-22", "05:00", false),
    ] {
        let mut db = db_with(1, "2026-11-21");
        let f = Fake::new(day, hm);
        assert_eq!(
            !tick(&mut db, &f, &cfg).started.is_empty(),
            starts,
            "{day} {hm}"
        );
    }
    // a run planned for the coming night waits for it
    let mut db = db_with(1, "2026-11-22");
    let f = Fake::new("2026-11-21", "23:30");
    assert!(tick(&mut db, &f, &cfg).started.is_empty());
}

#[test]
fn a_run_for_a_later_night_waits_and_one_missed_runs_in_the_next_window() {
    let cfg = cfg_with("");
    let mut db = db_with(1, "2026-11-22");
    let f = Fake::new("2026-11-21", "03:00");
    assert!(tick(&mut db, &f, &cfg).started.is_empty());
    f.at("2026-11-22", "03:00");
    assert_eq!(tick(&mut db, &f, &cfg).started, vec![1]);
}

#[test]
fn the_window_default_is_one_to_seven() {
    assert_eq!(Window::default().text(), "01:00-07:00");
}
