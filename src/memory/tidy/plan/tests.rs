use super::*;
use crate::memory::testing::{store, write_store, World, CANARY, NOW};
use crate::memory::tidy::testing::Fx;
use crate::night;
use crate::util::DAY_MS;
use std::sync::Arc;

fn cfg() -> Config {
    Config::parse("[night]\nenabled = true\nallow_unsandboxed = true\n").unwrap()
}

fn opts(store: Option<&str>) -> PlanOpts {
    PlanOpts {
        store: store.map(String::from),
        ..PlanOpts::default()
    }
}

#[test]
fn the_only_store_is_planned_for_tonight_as_a_run_of_kind_memory() {
    let fx = Fx::new(3);
    let (run, _) = plan(&fx.w.db, &cfg(), &fx.agents, &opts(None)).unwrap();
    assert_eq!(run.kind, "memory");
    assert_eq!(run.status, "planned");
    assert_eq!(run.agent, "claude");
    assert_eq!(run.isolation.as_deref(), Some("copy"));
    assert_eq!(run.prompt, "Tidy memory: Claude · memory index (global)");
    assert_eq!(run.folder, fx.w.mem.to_string_lossy());
    assert!(run.idea_id.is_none() && run.session_id.is_none());
    // it is in the night shift's list like any run
    assert_eq!(night::planned_count(&fx.w.db).unwrap(), 1);
}

#[test]
fn the_json_of_a_tidy_shows_its_label_where_a_folder_would_be() {
    let fx = Fx::new(3);
    let (run, _) = plan(&fx.w.db, &cfg(), &fx.agents, &opts(None)).unwrap();
    let v = run.to_json(NOW);
    assert_eq!(v["folder"], "Tidy memory: Claude · memory index (global)");
    assert!(
        !v.to_string()
            .contains(&fx.w.mem.to_string_lossy().to_string()),
        "{v}"
    );
}

#[test]
fn a_store_that_is_planned_is_not_planned_twice() {
    let fx = Fx::new(3);
    let (first, _) = plan(&fx.w.db, &cfg(), &fx.agents, &opts(None)).unwrap();
    let e = plan(&fx.w.db, &cfg(), &fx.agents, &opts(Some("memory index")))
        .unwrap_err()
        .to_string();
    assert_eq!(
        e,
        format!(
            "a tidy of Claude · memory index (global) is already planned (run {})",
            first.id
        )
    );
    // once it is over, it can be planned again
    night::cancel(&fx.w.db, first.id).unwrap();
    plan(&fx.w.db, &cfg(), &fx.agents, &opts(None)).unwrap();
}

#[test]
fn a_store_that_is_not_there_and_an_agent_that_is_off_are_refused() {
    let fx = Fx::new(3);
    let e = plan(&fx.w.db, &cfg(), &fx.agents, &opts(Some("nothing")))
        .unwrap_err()
        .to_string();
    assert!(
        e.contains("no memory store is called 'nothing'") && e.contains("claude:memory index"),
        "{e}"
    );
    let o = PlanOpts {
        agent: Some("codex".into()),
        ..PlanOpts::default()
    };
    let e = plan(&fx.w.db, &cfg(), &fx.agents, &o)
        .unwrap_err()
        .to_string();
    assert!(e.contains("'codex' is not enabled"), "{e}");
}

#[test]
fn a_weekly_limit_that_cannot_be_checked_is_refused_like_for_any_run() {
    let fx = Fx::new(3);
    let o = PlanOpts {
        limit: Some(Limit::WeeklyPercent(30)),
        ..PlanOpts::default()
    };
    let e = plan(&fx.w.db, &cfg(), &fx.agents, &o)
        .unwrap_err()
        .to_string();
    assert!(e.contains("no weekly plan data"), "{e}");
    let o = PlanOpts {
        limit: Some(Limit::Minutes(90)),
        ..PlanOpts::default()
    };
    let (run, _) = plan(&fx.w.db, &cfg(), &fx.agents, &o).unwrap();
    assert_eq!(
        (run.limit_kind.as_deref(), run.limit_value),
        (Some("minutes"), Some(90))
    );
}

#[test]
fn an_agent_with_no_store_has_nothing_to_tidy() {
    let w = World::new();
    std::fs::write(w.dir.join("settings.json"), "{}").unwrap();
    let agents = Agents::from_vec(vec![Arc::new(w.agent())]);
    let e = plan(&w.db, &cfg(), &agents, &opts(None))
        .unwrap_err()
        .to_string();
    assert!(e.contains("finds no memory store"), "{e}");
}

fn two(w: &World) -> Vec<(AgentRef, MemoryStore)> {
    let a: AgentRef = Arc::new(w.agent());
    let mut other = store(&w.mem);
    other.store = "memory of connect".into();
    other.from = "project".into();
    vec![(a.clone(), store(&w.mem)), (a, other)]
}

#[test]
fn one_store_per_run_so_two_stores_need_a_name() {
    let w = World::new();
    let stores = two(&w);
    let e = pick(&stores, None).unwrap_err().to_string();
    assert!(
        e.contains("a tidy covers one") && e.contains("claude:memory of connect"),
        "{e}"
    );
    assert_eq!(
        pick(&stores, Some("memory of connect")).unwrap().1.store,
        "memory of connect"
    );
    assert_eq!(
        pick(&stores, Some(" Claude:Memory Index "))
            .unwrap()
            .1
            .store,
        "memory index"
    );
    assert!(pick(&stores, Some("codex:memory index")).is_err());
    let mut same = stores;
    same[1].1.store = "memory index".into();
    let e = pick(&same, Some("memory index")).unwrap_err().to_string();
    assert!(e.contains("more than one memory store is called"), "{e}");
}

#[test]
fn a_store_that_needs_little_says_so_and_one_that_needs_work_does_not() {
    let fx = Fx::new(3);
    let (_, note) = plan(&fx.w.db, &cfg(), &fx.agents, &opts(None)).unwrap();
    assert!(
        note.unwrap().contains("needs little"),
        "a small store needs little"
    );
    // a store that is 80% full needs work
    let w = World::new();
    let many: Vec<(String, &str)> = (1..=170)
        .map(|i| (format!("n{i:03}.md"), "project"))
        .collect();
    let refs: Vec<(&str, &str)> = many.iter().map(|(f, k)| (f.as_str(), *k)).collect();
    write_store(&w.mem, &[("Notes", &refs)]);
    let fx = Fx::over(w);
    let (_, note) = plan(&fx.w.db, &cfg(), &fx.agents, &opts(None)).unwrap();
    assert_eq!(note, None);
}

#[test]
fn prepare_copies_the_store_and_leaves_the_real_one_exactly_as_it_was() {
    let w = World::new();
    write_store(
        &w.mem,
        &[("Notes", &[("a.md", "user"), ("b.md", "project")])],
    );
    std::fs::create_dir_all(w.mem.join(".git")).unwrap();
    std::fs::write(w.mem.join(".git/HEAD"), "x").unwrap();
    crate::memory::testing::touch(&w.mem.join("a.md"), NOW - 40 * DAY_MS);
    let before = Fx::snapshot(&w.mem);
    let when = std::fs::metadata(w.mem.join("a.md"))
        .unwrap()
        .modified()
        .unwrap();
    let fx = Fx::over(w);
    assert_eq!(Fx::snapshot(&fx.w.mem), before);
    assert_eq!(
        std::fs::metadata(fx.w.mem.join("a.md"))
            .unwrap()
            .modified()
            .unwrap(),
        when
    );
    // the copy holds the files in scope, with the same times
    let names: Vec<_> = Fx::snapshot(&fx.copy).into_iter().map(|f| f.0).collect();
    assert_eq!(names, ["MEMORY.md", "a.md", "b.md"]);
    assert_eq!(
        std::fs::metadata(fx.copy.join("a.md"))
            .unwrap()
            .modified()
            .unwrap(),
        when
    );
    // the run is told where it works, and the folder is the run's own, not the memory's
    let rec = fx.record();
    assert_eq!(
        (rec.agent.as_str(), rec.store.as_str()),
        ("claude", "memory index")
    );
    assert_eq!(rec.day, "2026-12-04");
    assert_eq!(rec.before.entries, 2);
    assert_eq!(rec.index_file.as_deref(), Some("MEMORY.md"));
    assert!(fx.run.base_ref.as_deref().is_some_and(|h| h.len() == 64));
    assert_eq!(rec.files.len(), 3);
}

#[test]
fn the_prompt_made_at_the_start_holds_names_and_numbers_and_no_text_of_a_memory() {
    let fx = Fx::new(3);
    let p = prepare(&fx.w.db, &fx.paths, &fx.agents, &fx.run, NOW)
        .unwrap()
        .prompt;
    assert!(p.contains("MEMORY.md is the index"), "{p}");
    assert!(p.contains("archive-2026-12-04.md"), "{p}");
    assert!(!p.contains(CANARY), "{p}");
    assert!(!p.contains(&fx.w.mem.to_string_lossy().to_string()), "{p}");
}

#[test]
fn a_run_whose_store_is_gone_does_not_start() {
    let fx = Fx::new(3);
    std::fs::write(fx.w.dir.join("settings.json"), "{}").unwrap();
    let e = prepare(&fx.w.db, &fx.paths, &fx.agents, &fx.run, NOW)
        .unwrap_err()
        .to_string();
    assert!(e.contains("does not find that memory store"), "{e}");
}

#[test]
fn a_run_started_again_makes_its_copy_again_from_the_folder_as_it_is() {
    let fx = Fx::new(3);
    fx.write("who.md", "scribbled by an earlier start\n");
    std::fs::write(fx.w.mem.join("who.md"), "changed since\n").unwrap();
    let p = prepare(&fx.w.db, &fx.paths, &fx.agents, &fx.run, NOW).unwrap();
    assert_eq!(fx.read_copy("who.md"), "changed since\n");
    assert_eq!(p.iso.base_ref, Some(tree::scan(&fx.copy).unwrap().hash()));
}
