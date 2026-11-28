use super::find::finder;
use super::*;

#[test]
fn export_and_import_round_trip_through_standard_streams() {
    let (w, a, b) = finder();
    let pack = w.run(&["export", "--to", "-"], b"");
    assert!(
        pack.status.success(),
        "{}",
        String::from_utf8_lossy(&pack.stderr)
    );
    assert!(pack.stdout.len() > 100, "an empty pack");

    // into a second, empty home: the plan first, then the real thing
    let other = World::new();
    let plan = other.run(&["import", "-", "--dry-run"], &pack.stdout);
    assert!(
        plan.status.success(),
        "{}",
        String::from_utf8_lossy(&plan.stderr)
    );
    assert_eq!(
        other
            .json(&["ls", "--json", "--all"])
            .as_array()
            .unwrap()
            .len(),
        0,
        "a dry run changed something"
    );
    // without --yes and without a terminal it does not go ahead
    let asked = other.run(&["import", "-"], &pack.stdout);
    assert!(!asked.status.success());
    let done = other.run(&["import", "-", "--yes"], &pack.stdout);
    assert!(
        done.status.success(),
        "{}",
        String::from_utf8_lossy(&done.stderr)
    );
    let ids: Vec<String> = other
        .json(&["ls", "--json"])
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["id"].as_str().unwrap().to_string())
        .collect();
    assert!(ids.contains(&a) && ids.contains(&b), "{ids:?}");
    assert!(other
        .ok(&["find", "stale", "tokens"])
        .contains("Fix stale tokens"));
}

#[test]
fn export_of_one_session_writes_a_readable_page_to_standard_output() {
    let (w, a, _) = finder();
    let md = w.ok(&["export", &a, "--md", "--to", "-"]);
    assert!(md.contains("Retry failed webhook deliveries"), "{md}");
    let html = w.ok(&["export", &a, "--to", "-"]);
    assert!(
        html.contains("<html") && html.contains("Retry failed webhook deliveries"),
        "{html}"
    );
}
