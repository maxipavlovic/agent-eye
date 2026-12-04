//! A tidy from the start of a run to its report, on a made-up store.

use super::*;
use crate::memory::testing::{CANARY, NOW};
use crate::night::{iso, launch, Run};
use testing::Fx;

/// What an agent in the copy would do: retire the stale entry p01, shorten p02's line, and put the
/// last project first among the projects.
fn tidied(fx: &Fx) {
    let mut rec = fx.record();
    rec.stale = vec!["p01.md".into()];
    rec.save(&fx.paths, fx.run.id).unwrap();
    let text = fx.read_copy("MEMORY.md");
    let (mut keep, mut gone) = (vec![], vec![]);
    for l in text.lines() {
        if l.contains("(./p01.md)") {
            gone.push(l.to_string());
        } else if l.contains("(./p02.md)") {
            keep.push("- [Note p02.md](./p02.md)".to_string());
        } else {
            keep.push(l.to_string());
        }
    }
    fx.write("MEMORY.md", &(keep.join("\n") + "\n"));
    fx.write(
        &format!("archive-{}.md", rec.day),
        &(gone.join("\n") + "\n"),
    );
}

fn live_path(fx: &Fx) -> String {
    fx.w.mem.to_string_lossy().into_owned()
}

#[test]
fn the_report_counts_before_and_after_and_names_what_moved() {
    let fx = Fx::new(4);
    tidied(&fx);
    let (report, stat) = finish(&fx.paths, &fx.agents, &fx.run);
    let r = report.unwrap();
    let o = fx.record().outcome.unwrap();
    assert_eq!((o.moved, o.shortened, o.reordered), (1, 1, 0));
    assert!(
        o.problems.is_empty() && o.checked && !o.live_changed,
        "{o:?}"
    );
    assert!(o.after.lines < fx.record().before.lines, "{o:?}");
    assert_eq!(o.archive.as_deref(), Some("archive-2026-12-04.md"));
    assert!(r.starts_with("Index: 8 → 7 lines"), "{r}");
    assert!(
        r.contains("1 entry moved to archive-2026-12-04.md, 1 line shortened"),
        "{r}"
    );
    // one line per changed file, with line counts
    assert_eq!(stat.lines().count(), 2, "{stat}");
    assert!(
        stat.contains("changed  MEMORY.md") && stat.contains("new      archive-2026-12-04.md"),
        "{stat}"
    );
}

#[test]
fn the_report_the_stat_the_record_and_the_json_hold_no_memory_text_and_no_path() {
    let fx = Fx::new(4);
    tidied(&fx);
    let (report, stat) = finish(&fx.paths, &fx.agents, &fx.run);
    let (rec, st) = view(&fx.paths, &fx.agents, &fx.run).unwrap();
    let json = report::json(&fx.run, &rec, &st).to_string();
    let run_json = fx.run.to_json(NOW).to_string();
    let disk = std::fs::read_to_string(record::path(&fx.paths, fx.run.id)).unwrap();
    let all = [report.unwrap(), stat, json, run_json, disk].join("\n");
    assert!(!all.contains(CANARY), "memory text leaked: {all}");
    assert!(
        !all.contains(&live_path(&fx)),
        "the memory folder's path leaked: {all}"
    );
    // the one place that holds memory text is the diff, and only because it was asked for
    let diff = show_diff(&fx.paths, &fx.agents, &fx.run).unwrap();
    assert!(diff.contains(CANARY), "{diff}");
}

#[test]
fn what_the_run_names_in_its_notes_counts_only_for_files_that_are_there() {
    let fx = Fx::new(4);
    let notes = serde_json::json!({
        "near_duplicates": [["p03.md", "p04.md"], ["p03.md", "ghost.md"], ["p03.md", "p03.md"], "x"],
        "contradictions": [["who.md", "how.md"]],
        "free_text": "an agent's own words are never read",
    });
    std::fs::write(fx.copy.parent().unwrap().join(NOTES), notes.to_string()).unwrap();
    finish(&fx.paths, &fx.agents, &fx.run);
    let o = fx.record().outcome.unwrap();
    assert_eq!(
        o.near_duplicates,
        [["p03.md".to_string(), "p04.md".to_string()]]
    );
    assert_eq!(
        o.contradictions,
        [["how.md".to_string(), "who.md".to_string()]]
    );
}

#[test]
fn notes_that_are_not_json_or_far_too_big_are_ignored() {
    let fx = Fx::new(3);
    let notes = fx.copy.parent().unwrap().join(NOTES);
    std::fs::write(&notes, "not json").unwrap();
    finish(&fx.paths, &fx.agents, &fx.run);
    assert!(fx.record().outcome.unwrap().contradictions.is_empty());
    std::fs::write(
        &notes,
        format!(
            "{{\"contradictions\": [[\"who.md\", \"how.md\"]], \"pad\": \"{}\"}}",
            "x".repeat(70_000)
        ),
    )
    .unwrap();
    finish(&fx.paths, &fx.agents, &fx.run);
    assert!(fx.record().outcome.unwrap().contradictions.is_empty());
}

#[test]
fn eyes_own_near_duplicates_are_listed_with_the_runs() {
    let fx = Fx::new(2);
    // two files that share nearly every word
    let words: String = (0..60).map(|i| format!("word{i} ")).collect();
    let body = |extra: &str| {
        format!("---\nname: n\ndescription: d\nmetadata:\n  type: project\n---\n{words}{extra}\n")
    };
    std::fs::write(fx.w.mem.join("twin-a.md"), body("alpha")).unwrap();
    std::fs::write(fx.w.mem.join("twin-b.md"), body("beta")).unwrap();
    let fx = Fx::over(fx.w);
    finish(&fx.paths, &fx.agents, &fx.run);
    let o = fx.record().outcome.unwrap();
    assert_eq!(
        o.near_duplicates,
        [["twin-a.md".to_string(), "twin-b.md".to_string()]]
    );
}

#[test]
fn the_real_folder_is_never_touched_by_a_run_or_its_report() {
    let fx = Fx::new(4);
    let before = Fx::snapshot(&fx.w.mem);
    tidied(&fx);
    finish(&fx.paths, &fx.agents, &fx.run);
    show_diff(&fx.paths, &fx.agents, &fx.run).unwrap();
    view(&fx.paths, &fx.agents, &fx.run).unwrap();
    assert_eq!(Fx::snapshot(&fx.w.mem), before);
}

#[test]
fn a_folder_that_changed_during_the_run_is_said_not_compared() {
    let fx = Fx::new(3);
    tidied(&fx);
    std::fs::write(
        fx.w.mem.join("who.md"),
        "written by a session in the night\n",
    )
    .unwrap();
    let (report, _) = finish(&fx.paths, &fx.agents, &fx.run);
    let o = fx.record().outcome.unwrap();
    assert!(o.live_changed && !o.checked, "{o:?}");
    let (rec, st) = view(&fx.paths, &fx.agents, &fx.run).unwrap();
    assert_eq!((st.state, st.can_apply), ("live_changed", false));
    assert!(report.unwrap().contains("changed after the run started"));
    assert!(report::lines(&fx.run, &rec, &st)
        .iter()
        .any(|l| l.contains("Not checked")));
    let diff = show_diff(&fx.paths, &fx.agents, &fx.run).unwrap();
    assert!(
        diff.starts_with("Your memory changed after the run started"),
        "{diff}"
    );
}

#[test]
fn a_run_with_no_copy_left_says_so_and_has_nothing_to_apply() {
    let fx = Fx::new(3);
    std::fs::remove_dir_all(fx.copy.parent().unwrap()).unwrap();
    let (report, stat) = finish(&fx.paths, &fx.agents, &fx.run);
    assert!(report.unwrap().contains("left no copy"));
    assert_eq!(stat, "");
}

#[test]
fn a_run_with_no_record_cannot_be_checked() {
    let fx = Fx::new(3);
    std::fs::remove_file(record::path(&fx.paths, fx.run.id)).unwrap();
    let (report, _) = finish(&fx.paths, &fx.agents, &fx.run);
    assert!(report.unwrap().contains("no record"));
    assert!(view(&fx.paths, &fx.agents, &fx.run).is_none());
}

#[test]
fn discarding_the_run_deletes_the_copy_and_nothing_else() {
    let fx = Fx::new(3);
    tidied(&fx);
    finish(&fx.paths, &fx.agents, &fx.run);
    let before = Fx::snapshot(&fx.w.mem);
    let said = iso::discard(
        &crate::loose::System::new(),
        &fx.paths.home.join("night"),
        &fx.run,
        false,
    )
    .unwrap();
    assert!(said.starts_with("removed "), "{said}");
    assert!(!fx.copy.exists());
    assert_eq!(Fx::snapshot(&fx.w.mem), before);
    let (_, st) = view(&fx.paths, &fx.agents, &fx.run).unwrap();
    assert_eq!((st.state, st.can_apply), ("discarded", false));
    // what the run reported stays
    assert!(fx.record().outcome.is_some());
}

#[test]
fn a_run_of_another_kind_is_no_tidy() {
    let fx = Fx::new(3);
    let other = Run {
        kind: "idea".into(),
        ..fx.run.clone()
    };
    assert!(view(&fx.paths, &fx.agents, &other).is_none());
}

#[test]
fn only_the_stores_own_copy_is_found_again_for_the_same_agent_name_and_folder() {
    let fx = Fx::new(3);
    let rec = fx.record();
    assert!(find_store(&fx.agents, &fx.run, &rec).is_some());
    let moved = Run {
        folder: fx
            .w
            .tmp
            .path()
            .join("somewhere-else")
            .to_string_lossy()
            .into_owned(),
        ..fx.run.clone()
    };
    assert!(find_store(&fx.agents, &moved, &rec).is_none());
    let renamed = Record {
        store: "another store".into(),
        ..rec.clone()
    };
    assert!(find_store(&fx.agents, &fx.run, &renamed).is_none());
    let other_agent = Record {
        agent: "codex".into(),
        ..rec
    };
    assert!(find_store(&fx.agents, &fx.run, &other_agent).is_none());
}

#[test]
fn a_tidy_is_told_only_its_own_prompt_and_nothing_of_a_worktree_run() {
    let fx = Fx::new(3);
    let cfg = crate::config::Config::parse("").unwrap();
    let run = Run {
        prompt: "THE PROMPT".into(),
        ..fx.run.clone()
    };
    let spec = launch::build(&cfg, &run, "claude", &fx.copy, Some("sid"), Some("{}"));
    assert_eq!(spec.args[0], "-p");
    assert_eq!(spec.args[1], "THE PROMPT");
}

#[test]
fn a_tidy_runs_with_the_agents_own_memory_off_and_nothing_else_added() {
    let before = r#"{"permissions":{"deny":["Bash(git push*)"]},"sandbox":{"enabled":true}}"#;
    let v: serde_json::Value = serde_json::from_str(&without_auto_memory(before)).unwrap();
    assert_eq!(v["autoMemoryEnabled"], false);
    let mut was: serde_json::Value = serde_json::from_str(before).unwrap();
    was["autoMemoryEnabled"] = false.into();
    assert_eq!(v, was);
    // what is not JSON is returned as it was
    assert_eq!(without_auto_memory("nonsense"), "nonsense");
}
