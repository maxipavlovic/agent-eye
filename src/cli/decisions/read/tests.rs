use super::*;

#[test]
fn the_line_says_what_was_read_and_what_waits() {
    let o = |read, written, waiting, failed| pass::Outcome {
        read,
        written,
        waiting,
        failed,
        unchanged: 0,
        stopped: None,
    };
    assert_eq!(
        outcome_line(&o(0, 0, 0, 0)),
        "Nothing new to read: every session is read to its end."
    );
    assert_eq!(
        outcome_line(&o(1, 1, 0, 0)),
        "1 session read, 1 item stored"
    );
    assert_eq!(
        outcome_line(&o(30, 212, 41, 2)),
        "30 sessions read, 212 items stored, 2 failed; 41 sessions still to read: run it again, or the night reads them"
    );
}

#[test]
fn the_line_counts_the_sessions_that_had_nothing_new_so_the_count_adds_up() {
    // 104 waited: 83 were read and 21 had activity but no new words, so no model was asked
    let o = |read, unchanged, waiting| pass::Outcome {
        read,
        written: 667,
        waiting,
        failed: 0,
        unchanged,
        stopped: None,
    };
    assert_eq!(
        outcome_line(&o(83, 21, 0)),
        "83 sessions read, 667 items stored; 21 sessions had nothing new to read"
    );
    assert_eq!(
        outcome_line(&o(83, 1, 20)),
        "83 sessions read, 667 items stored; 1 session had nothing new to read; 20 sessions still to read: run it again, or the night reads them"
    );
    assert_eq!(
        outcome_line(&o(0, 21, 0)),
        "Nothing new to read: every session is read to its end."
    );
}

fn session<'a>(n: usize, title: &'a str, items: Result<usize, &'a str>) -> Progress<'a> {
    Progress::Session {
        n: Some(n),
        of: 30,
        id: "abcd1234",
        project: "billing",
        title,
        items,
    }
}

#[test]
fn a_session_line_is_the_count_the_project_the_title_and_the_items() {
    assert_eq!(
        progress_line(&session(3, "Fix the invoice rounding", Ok(21)), 100),
        "[3/30] billing · Fix the invoice rounding · 21 items"
    );
    assert_eq!(
        progress_line(&session(10, "Rounding", Ok(1)), 100),
        "[10/30] billing · Rounding · 1 item"
    );
    assert_eq!(
        progress_line(&session(4, "Rounding", Err("no transcript")), 100),
        "[4/30] billing · Rounding · failed: no transcript"
    );
}

#[test]
fn the_start_line_says_how_many_wait_how_many_are_read_and_how_many_at_a_time() {
    let start = |waiting, takes, parallel| Progress::Start {
        waiting,
        takes,
        parallel,
    };
    assert_eq!(
        progress_line(&start(37, 30, 4), 100),
        "37 sessions wait; reading up to 30, newest first, 4 at a time"
    );
    assert_eq!(
        progress_line(&start(1, 1, 1), 100),
        "1 session waits; reading up to 1, newest first, 1 at a time"
    );
}

#[test]
fn a_long_title_is_cut_to_the_line_and_a_short_terminal_still_shows_the_rest() {
    let title = "w".repeat(200);
    for width in [40, 80, 100, 200] {
        let line = progress_line(&session(3, &title, Ok(21)), width);
        assert!(line.width() <= width, "{width}: {line}");
        assert!(line.starts_with("[3/30] billing · w") && line.ends_with("… · 21 items"));
    }
    // no room at all: the title keeps what makes it recognisable, the count and the items stay
    let line = progress_line(&session(3, &title, Ok(21)), 10);
    assert_eq!(line, "[3/30] billing · wwwwwwwwwww… · 21 items");
    // wide characters count for their columns
    let wide = "漢".repeat(50);
    let line = progress_line(&session(3, &wide, Ok(2)), 60);
    assert!(line.width() <= 60, "{line}");
}

#[test]
fn a_title_or_reason_with_line_breaks_or_escape_codes_stays_on_one_plain_line() {
    let line = progress_line(
        &session(1, "two\nlines\t\u{1b}[31mred", Err("bad\nthing")),
        100,
    );
    assert_eq!(
        line,
        "[1/30] billing · two lines [31mred · failed: bad thing"
    );
    assert!(!line.contains('\u{1b}') && !line.contains('\n'));
}

#[test]
fn a_session_that_failed_before_a_call_is_not_one_of_the_count() {
    let p = Progress::Session {
        n: None,
        of: 30,
        id: "abcd1234",
        project: "billing",
        title: "Gone",
        items: Err("no transcript"),
    };
    assert_eq!(
        progress_line(&p, 100),
        "[-/30] billing · Gone · failed: no transcript"
    );
}
