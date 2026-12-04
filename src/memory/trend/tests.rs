use super::*;
use crate::memory::testing::LIMIT;
use crate::util::DAY_MS;
use crate::worked::summary::day_name;

/// A day of November 2026 (the 1st is day 20,758 since 1970).
fn day(n: i64) -> String {
    day_name(20_758 + n)
}

/// One reading a day from day 0 on, the bytes and lines given.
fn run(values: &[(i64, i64)]) -> Vec<Reading> {
    values
        .iter()
        .enumerate()
        .map(|(i, (lines, bytes))| Reading {
            day: day(i as i64),
            lines: *lines,
            bytes: *bytes,
        })
        .collect()
}

fn weeks(t: &Trend) -> f64 {
    match t {
        Trend::Growing {
            weeks_left: Some(w),
            ..
        } => *w,
        other => panic!("not growing toward a limit: {other:?}"),
    }
}

#[test]
fn six_readings_are_too_few_for_a_pace() {
    let r = run(&[(100, 18_000); 6]);
    assert_eq!(trend(&r, Some(LIMIT)), Trend::TooShort { days: 6 });
}

#[test]
fn seven_readings_give_the_pace_and_the_weeks_left() {
    // 200 bytes a day up to 19,200: 5,800 bytes of room is 29 days
    let r = run(&(0..7).map(|i| (100, 18_000 + 200 * i)).collect::<Vec<_>>());
    let t = trend(&r, Some(LIMIT));
    assert!(
        matches!(t, Trend::Growing { days: 7, bytes_per_day, .. } if (bytes_per_day - 200.0).abs() < 0.5)
    );
    assert!((weeks(&t) - 29.0 / 7.0).abs() < 0.01);
}

#[test]
fn the_line_limit_counts_when_it_comes_first() {
    // lines grow by 5 a day to 130: 14 days to 200; the bytes have months
    let r = run(&(0..7)
        .map(|i| (100 + 5 * i, 10_000 + 10 * i))
        .collect::<Vec<_>>());
    assert!((weeks(&trend(&r, Some(LIMIT))) - 2.0).abs() < 0.01);
}

#[test]
fn a_trim_starts_the_pace_over() {
    // 4 readings growing fast, a trim of 25%, then 8 readings growing 100 bytes a day
    let mut v: Vec<(i64, i64)> = (0..4).map(|i| (150, 20_000 + 1_500 * i)).collect();
    v.extend((0..8).map(|i| (120, 17_000 + 100 * i)));
    let t = trend(&run(&v), Some(LIMIT));
    assert!(
        matches!(t, Trend::Growing { days: 8, bytes_per_day, .. } if (bytes_per_day - 100.0).abs() < 0.5)
    );
}

#[test]
fn too_few_readings_since_a_trim_give_no_pace() {
    let mut v: Vec<(i64, i64)> = (0..8).map(|i| (150, 20_000 + 500 * i)).collect();
    v.extend((0..3).map(|i| (120, 17_000 + 100 * i)));
    assert_eq!(trend(&run(&v), Some(LIMIT)), Trend::TooShort { days: 3 });
}

#[test]
fn a_small_dip_is_not_a_trim() {
    // an entry made shorter: 2% less on one day
    let mut v: Vec<(i64, i64)> = (0..10).map(|i| (100, 18_000 + 200 * i)).collect();
    v[5].1 -= 400;
    assert!(matches!(
        trend(&run(&v), Some(LIMIT)),
        Trend::Growing { days: 10, .. }
    ));
}

#[test]
fn an_index_that_does_not_grow_is_flat() {
    let r = run(&[(100, 18_000); 9]);
    assert_eq!(trend(&r, Some(LIMIT)), Trend::Flat { days: 9 });
    let shrinking = run(&(0..8)
        .map(|i| (100 - i, 18_000 - 50 * i))
        .collect::<Vec<_>>());
    assert_eq!(trend(&shrinking, Some(LIMIT)), Trend::Flat { days: 8 });
}

#[test]
fn an_agent_with_no_limit_has_a_pace_and_no_weeks_left() {
    let r = run(&(0..7).map(|i| (100, 18_000 + 200 * i)).collect::<Vec<_>>());
    assert!(matches!(
        trend(&r, None),
        Trend::Growing {
            weeks_left: None,
            ..
        }
    ));
}

#[test]
fn an_index_over_its_limit_has_no_weeks_left() {
    let r = run(&(0..7).map(|i| (210, 26_000 + 100 * i)).collect::<Vec<_>>());
    assert_eq!(weeks(&trend(&r, Some(LIMIT))), 0.0);
}

#[test]
fn readings_are_stored_once_a_day_per_store_and_read_back_from_a_day_on() {
    let t = tempfile::tempdir().unwrap();
    let db = Db::open(&t.path().join("eye.db")).unwrap();
    record(&db, &day(0), ("claude", "memory index"), (100, 18_000, 130)).unwrap();
    record(&db, &day(1), ("claude", "memory index"), (101, 18_100, 131)).unwrap();
    // a later look the same day replaces the reading
    record(&db, &day(1), ("claude", "memory index"), (102, 18_200, 131)).unwrap();
    record(&db, &day(1), ("claude", "memory of app"), (5, 400, 3)).unwrap();
    record(&db, &day(1), ("codex", "memory index"), (7, 900, 4)).unwrap();
    let all = readings(&db, "claude", "memory index", &day(0)).unwrap();
    assert_eq!(all.len(), 2);
    assert_eq!((all[1].lines, all[1].bytes), (102, 18_200));
    let later = readings(&db, "claude", "memory index", &day(1)).unwrap();
    assert_eq!(later.len(), 1);
    assert_eq!(
        readings(&db, "claude", "memory of app", &day(0))
            .unwrap()
            .len(),
        1
    );
}

#[test]
fn the_pace_looks_at_the_last_14_days() {
    let now = 1_700_000_000_000;
    let start = window_start(now, &|t| day_name(t.div_euclid(DAY_MS)));
    let today = day_name(now.div_euclid(DAY_MS));
    let a: jiff::civil::Date = start.parse().unwrap();
    let b: jiff::civil::Date = today.parse().unwrap();
    assert_eq!(b.since(a).unwrap().get_days(), 13);
}
