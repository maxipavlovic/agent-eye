use super::*;
use crate::memory::tidy::testing::Fx;
use crate::memory::tidy::tree;

/// What the copy broke, by (file, kind).
fn found(fx: &Fx) -> (Verdict, Vec<(String, String)>) {
    let (live, copy) = (
        tree::scan(&fx.w.mem).unwrap(),
        tree::scan(&fx.copy).unwrap(),
    );
    let mut rec = fx.record();
    rec.stale = vec!["p01.md".into(), "p02.md".into()];
    let v = compare(&fx.w.mem, &fx.copy, &live, &copy, &rec);
    let p = v
        .problems
        .iter()
        .map(|p| (p.file.clone(), p.kind.clone()))
        .collect();
    (v, p)
}

fn problems(fx: &Fx) -> Vec<(String, String)> {
    found(fx).1
}

fn pair(a: &str, b: &str) -> (String, String) {
    (a.to_string(), b.to_string())
}

/// The index lines of the copy, as text.
fn lines(fx: &Fx) -> Vec<String> {
    fx.read_copy("MEMORY.md")
        .lines()
        .map(String::from)
        .collect()
}

fn set_index(fx: &Fx, lines: &[String]) {
    fx.write("MEMORY.md", &(lines.join("\n") + "\n"));
}

fn entry(l: &str, file: &str) -> bool {
    l.contains(&format!("({file})")) || l.contains(&format!("(./{file})"))
}

#[test]
fn a_copy_nobody_touched_breaks_nothing_and_moved_nothing() {
    let fx = Fx::new(4);
    let (v, p) = found(&fx);
    assert!(p.is_empty(), "{p:?}");
    assert_eq!(
        (
            v.moved,
            v.reordered,
            v.shortened,
            v.split.len(),
            v.merged.len(),
            v.archive
        ),
        (0, 0, 0, 0, 0, None)
    );
}

#[test]
fn a_stale_entry_taken_out_into_the_archive_is_a_move() {
    let fx = Fx::new(4);
    let mut idx = lines(&fx);
    let gone = idx.iter().position(|l| entry(l, "p01.md")).unwrap();
    let line = idx.remove(gone);
    set_index(&fx, &idx);
    fx.write("archive-2026-12-04.md", &format!("# Archive\n{line}\n"));
    let day = fx.record().day;
    assert_eq!(day, "2026-12-04");
    let (v, p) = found(&fx);
    assert!(p.is_empty(), "{p:?}");
    assert_eq!(
        (v.moved, v.archive.as_deref()),
        (1, Some("archive-2026-12-04.md"))
    );
}

#[test]
fn an_entry_taken_out_that_was_not_offered_as_stale_breaks_a_rule() {
    let fx = Fx::new(4);
    let mut idx = lines(&fx);
    let gone = idx.iter().position(|l| entry(l, "p03.md")).unwrap();
    let line = idx.remove(gone);
    set_index(&fx, &idx);
    fx.write("archive-2026-12-04.md", &format!("{line}\n"));
    assert_eq!(problems(&fx), [pair("p03.md", "retired_live")]);
}

#[test]
fn an_entry_that_is_nowhere_any_more_is_lost() {
    let fx = Fx::new(4);
    let mut idx = lines(&fx);
    idx.retain(|l| !entry(l, "p01.md"));
    set_index(&fx, &idx);
    assert_eq!(problems(&fx), [pair("p01.md", "lost_entry")]);
}

#[test]
fn moving_entries_around_counts_the_ones_that_left_their_place() {
    let fx = Fx::new(5);
    let mut idx = lines(&fx);
    // the last entry goes to the top: one entry moved
    let at = idx.iter().position(|l| entry(l, "p05.md")).unwrap();
    let l = idx.remove(at);
    idx.insert(1, l);
    set_index(&fx, &idx);
    let (v, p) = found(&fx);
    assert!(p.is_empty(), "{p:?}");
    assert_eq!(v.reordered, 1);
}

#[test]
fn a_shorter_index_line_is_shortened_and_a_longer_one_is_not_allowed() {
    let fx = Fx::new(3);
    let mut idx = lines(&fx);
    let at = idx.iter().position(|l| entry(l, "p01.md")).unwrap();
    idx[at] = "- [Note p01.md](./p01.md)".to_string();
    set_index(&fx, &idx);
    let (v, p) = found(&fx);
    assert!(p.is_empty(), "{p:?}");
    assert_eq!(v.shortened, 1);
    let at = idx.iter().position(|l| entry(l, "p02.md")).unwrap();
    idx[at].push_str(" and a few more words");
    set_index(&fx, &idx);
    assert_eq!(problems(&fx), [pair("p02.md", "index_text")]);
}

#[test]
fn a_memory_that_says_something_else_is_rewrote() {
    let fx = Fx::new(3);
    fx.write("p01.md", &(fx.read_copy("p01.md") + "one more line\n"));
    assert_eq!(problems(&fx), [pair("p01.md", "rewrote")]);
}

/// A file of `n` numbered lines after its front matter.
fn long(n: usize) -> String {
    let mut s =
        String::from("---\nname: long\ndescription: made up\nmetadata:\n  type: project\n---\n");
    for i in 0..n {
        s += &format!("line number {i} of the made-up history\n");
    }
    s
}

#[test]
fn a_split_whose_two_halves_hold_exactly_the_old_lines_is_a_split() {
    let fx = Fx::new(2);
    let old = long(400);
    std::fs::write(fx.w.mem.join("p01.md"), &old).unwrap();
    // the run's copy is made again, from the changed folder
    let fx = Fx::over(fx.w);
    let lines: Vec<&str> = old.lines().collect();
    let (head, tail) = (
        lines[..6 + 40].join("\n") + "\n",
        lines[6 + 40..].join("\n") + "\n",
    );
    fx.write("p01.md", &head);
    fx.write(
        "p01-history.md",
        &format!("---\nname: history\ndescription: older\nmetadata:\n  type: project\n---\n{tail}"),
    );
    let (v, p) = found(&fx);
    assert!(p.is_empty(), "{p:?}");
    assert_eq!(v.split, ["p01.md"]);
}

#[test]
fn a_split_that_drops_a_line_is_a_rewrite() {
    let fx = Fx::new(2);
    let old = long(400);
    std::fs::write(fx.w.mem.join("p01.md"), &old).unwrap();
    let fx = Fx::over(fx.w);
    let lines: Vec<&str> = old.lines().collect();
    fx.write("p01.md", &(lines[..46].join("\n") + "\n"));
    // the tail is kept but for its last line
    fx.write(
        "p01-history.md",
        &(lines[46..lines.len() - 1].join("\n") + "\n"),
    );
    assert_eq!(problems(&fx), [pair("p01.md", "rewrote")]);
}

#[test]
fn a_file_that_says_the_same_as_one_that_stays_can_go() {
    let fx = Fx::new(3);
    // p02 gets the body of p01, so they are exact duplicates
    let body = fx.read_live("p01.md");
    std::fs::write(fx.w.mem.join("p02.md"), &body).unwrap();
    let fx = Fx::over(fx.w);
    fx.remove("p02.md");
    let mut idx = lines(&fx);
    idx.retain(|l| !entry(l, "p02.md"));
    set_index(&fx, &idx);
    let (v, p) = found(&fx);
    assert!(p.is_empty(), "{p:?}");
    assert_eq!(v.merged, ["p02.md"]);
}

#[test]
fn a_file_that_goes_without_a_twin_is_deleted() {
    let fx = Fx::new(3);
    fx.remove("p02.md");
    let mut idx = lines(&fx);
    idx.retain(|l| !entry(l, "p02.md"));
    set_index(&fx, &idx);
    let p = problems(&fx);
    assert!(p.contains(&pair("p02.md", "deleted")), "{p:?}");
}

#[test]
fn a_file_the_rules_do_not_allow_is_a_new_file() {
    let fx = Fx::new(2);
    fx.write("notes-of-the-run.md", "anything\n");
    assert_eq!(problems(&fx), [pair("notes-of-the-run.md", "new_file")]);
}

#[test]
fn an_archive_for_another_day_is_a_new_file() {
    let fx = Fx::new(2);
    fx.write("archive-2020-01-01.md", "# Archive\n");
    assert_eq!(problems(&fx), [pair("archive-2020-01-01.md", "new_file")]);
}

#[test]
fn an_entry_the_index_did_not_have_and_a_dead_link_are_found() {
    let fx = Fx::new(2);
    let mut idx = lines(&fx);
    idx.push("- [Ghost](./ghost.md) — nothing".into());
    set_index(&fx, &idx);
    fx.write("extra.md", "x\n");
    idx.push("- [Extra](./extra.md) — a file made by the run".into());
    set_index(&fx, &idx);
    let p = problems(&fx);
    assert!(p.contains(&pair("ghost.md", "new_entry")), "{p:?}");
    assert!(p.contains(&pair("extra.md", "new_entry")), "{p:?}");
    assert!(p.contains(&pair("extra.md", "new_file")), "{p:?}");
}

#[test]
fn a_heading_may_go_but_a_new_line_in_the_index_may_not_come() {
    let fx = Fx::new(2);
    let mut idx = lines(&fx);
    idx.retain(|l| !l.starts_with("## "));
    set_index(&fx, &idx);
    assert!(problems(&fx).is_empty());
    idx.insert(0, "## Archive of everything".into());
    set_index(&fx, &idx);
    assert_eq!(problems(&fx), [pair("MEMORY.md", "index_prose")]);
}

#[test]
fn an_index_that_is_gone_is_deleted() {
    let fx = Fx::new(2);
    fx.remove("MEMORY.md");
    assert_eq!(problems(&fx), [pair("MEMORY.md", "deleted")]);
}

#[test]
fn the_archive_may_hold_entries_and_headings_but_no_other_text() {
    let fx = Fx::new(3);
    let mut idx = lines(&fx);
    let at = idx.iter().position(|l| entry(l, "p01.md")).unwrap();
    let line = idx.remove(at);
    set_index(&fx, &idx);
    fx.write(
        "archive-2026-12-04.md",
        &format!("# Archive\n{line}\nsome prose of the run\n"),
    );
    assert_eq!(
        problems(&fx),
        [pair("archive-2026-12-04.md", "index_prose")]
    );
}

#[test]
fn a_store_with_no_index_freezes_every_file() {
    let fx = Fx::new(2);
    let (live, copy) = (
        tree::scan(&fx.w.mem).unwrap(),
        tree::scan(&fx.copy).unwrap(),
    );
    let mut rec = fx.record();
    rec.index_file = None;
    fx.write("MEMORY.md", "changed\n");
    let copy2 = tree::scan(&fx.copy).unwrap();
    let v = compare(&fx.w.mem, &fx.copy, &live, &copy2, &rec);
    assert_eq!(v.problems.len(), 1);
    assert_eq!(v.problems[0].kind, "rewrote");
    let _ = copy;
}
