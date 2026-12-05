use super::tests::{cfg, found, log, opts, world, NOW};
use super::*;

fn everywhere(words: &[&str]) -> Options {
    Options {
        everywhere: true,
        ..opts(words)
    }
}

#[test]
fn everywhere_lists_every_project_with_no_words_wherever_the_command_runs() {
    let db = found();
    // from alpha's folder, no words is alpha alone ...
    let alpha = log(&db, opts(&[]), "/work/alpha");
    assert_eq!(alpha.header, "alpha · 5 decisions, 2 open questions");
    // ... and `everywhere` is every project, from the same folder
    let all = log(&db, everywhere(&[]), "/work/alpha");
    assert_eq!(all.header, "all projects · 7 decisions, 2 open questions");
    assert_eq!(all.project, None);
    let projects: HashSet<&str> = all.items.iter().map(|i| i.from.project.as_str()).collect();
    assert_eq!(projects, HashSet::from(["alpha", "beta"]));
    // a folder that is no project of its own sees the same
    assert_eq!(log(&db, everywhere(&[]), "/work/gamma").items.len(), 9);
    // the JSON says the log is about no project
    assert_eq!(all.to_json()["project"], Value::Null);
}

#[test]
fn everywhere_keeps_the_other_options_and_a_named_project_still_narrows_it() {
    let db = found();
    let open = log(
        &db,
        Options {
            open: true,
            ..everywhere(&[])
        },
        "/work/gamma",
    );
    assert_eq!(open.header, "all projects · 2 open questions");
    let named = log(
        &db,
        Options {
            project: Some("beta".into()),
            ..everywhere(&[])
        },
        "/work/alpha",
    );
    assert_eq!(named.header, "beta · 2 decisions, 0 open questions");
    // with words it is every project, as it always was
    assert_eq!(
        log(&db, everywhere(&["tokens"]), "/work/gamma").header,
        log(&db, opts(&["tokens"]), "/work/gamma").header
    );
}

#[test]
fn everywhere_with_nothing_logged_says_so_and_never_blames_a_folder() {
    let db = Db::open_memory().unwrap();
    let l = build(&db, &cfg(), &everywhere(&[]), None, NOW).unwrap();
    assert_eq!(l.header, "all projects · 0 decisions, 0 open questions");
    assert_eq!(l.lines().last().unwrap(), "Nothing logged yet.");
    let l = log(&world(), everywhere(&["zzzz"]), "/work/alpha");
    assert_eq!(l.lines().last().unwrap(), "Nothing matches.");
}

#[test]
fn the_json_words_each_status_so_the_board_writes_none() {
    let l = log(&found(), everywhere(&[]), "/work/alpha");
    let label_of = |text: &str| l.items.iter().find(|i| i.text.contains(text)).unwrap();
    assert_eq!(label_of("Where do tokens live?").label, "picked");
    assert_eq!(label_of("No password fallback").label, "accepted");
    assert_eq!(label_of("Single sign-on").label, "deferred");
    assert_eq!(label_of("Make params required").label, "rejected");
    // a question is only ever open as of a day: a later session may have settled it
    assert_eq!(label_of("Who owns the rotation").label, "open as of 17 Nov");
    assert_eq!(label_of("Who owns the rotation").date, "17 Nov");
    let v = l.to_json();
    assert_eq!(v["items"][0]["label"], l.items[0].label.as_str());
}
