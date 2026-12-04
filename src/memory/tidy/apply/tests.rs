use super::*;
use crate::memory::testing::{touch, NOW};
use crate::memory::tidy::testing::Fx;
use crate::memory::tidy::{finish, tree};

const NOW2: i64 = NOW + 60_000;

/// A tidy that retires one stale entry and shortens another, as an agent would write it.
fn tidied(fx: &Fx) {
    let text = fx.read_copy("MEMORY.md");
    let mut keep = vec![];
    let mut archived = vec![];
    for l in text.lines() {
        if l.contains("(./p01.md)") {
            archived.push(l.to_string());
        } else if l.contains("(./p02.md)") {
            keep.push("- [Note p02.md](./p02.md)".to_string());
        } else {
            keep.push(l.to_string());
        }
    }
    fx.write("MEMORY.md", &(keep.join("\n") + "\n"));
    fx.write(
        &format!("archive-{}.md", fx.record().day),
        &(archived.join("\n") + "\n"),
    );
}

/// The record knows p01 as stale, as it would after a month of transcripts.
fn offer_p01(fx: &Fx) {
    let mut rec = fx.record();
    rec.stale = vec!["p01.md".into()];
    rec.save(&fx.paths, fx.run.id).unwrap();
}

/// A finished tidy: the copy edited, the run measured.
fn finished() -> Fx {
    let fx = Fx::new(4);
    offer_p01(&fx);
    tidied(&fx);
    let (report, _) = finish(&fx.paths, &fx.agents, &fx.run);
    assert!(report
        .unwrap()
        .contains("Nothing is changed in your memory until you apply it"));
    fx
}

fn live_bytes(fx: &Fx) -> Vec<(String, Vec<u8>)> {
    Fx::snapshot(&fx.w.mem)
}

#[test]
fn apply_makes_the_folder_what_the_copy_is_and_backs_it_up_first() {
    let fx = finished();
    let before = live_bytes(&fx);
    let a = apply(&fx.paths, &fx.agents, &fx.run, NOW2).unwrap();
    assert_eq!(live_bytes(&fx), Fx::snapshot(&fx.copy));
    assert!(fx
        .read_live("MEMORY.md")
        .contains("[Note p02.md](./p02.md)\n"));
    // the backup holds exactly what the folder held
    let held = backups_dir(&fx.paths).join(&a.backup).join("files");
    assert_eq!(Fx::snapshot(&held), before);
    assert!(a.backup.starts_with("20261204-"), "{}", a.backup);
    assert!(
        a.backup.ends_with("-run1-claude-memory-index"),
        "{}",
        a.backup
    );
    // the backup is private
    let mode = std::fs::metadata(backups_dir(&fx.paths).join(&a.backup))
        .unwrap()
        .permissions();
    assert_eq!(std::os::unix::fs::PermissionsExt::mode(&mode) & 0o077, 0);
    // and the record says so
    assert_eq!(fx.record().applied.unwrap().backup, a.backup);
}

#[test]
fn a_file_the_tidy_left_alone_is_not_written_again() {
    let fx = finished();
    let old = NOW - 90 * 86_400_000;
    touch(&fx.w.mem.join("who.md"), old);
    let md = || {
        std::fs::metadata(fx.w.mem.join("who.md"))
            .unwrap()
            .modified()
            .unwrap()
    };
    let before = md();
    apply(&fx.paths, &fx.agents, &fx.run, NOW2).unwrap();
    assert_eq!(md(), before);
}

#[test]
fn what_the_scope_leaves_out_comes_through_apply_untouched() {
    let fx = Fx::new(3);
    std::fs::create_dir_all(fx.w.mem.join(".git")).unwrap();
    std::fs::write(fx.w.mem.join(".git/HEAD"), "ref: x").unwrap();
    let elsewhere = fx.w.tmp.path().join("elsewhere");
    std::fs::create_dir_all(&elsewhere).unwrap();
    std::os::unix::fs::symlink(&elsewhere, fx.w.mem.join("linked")).unwrap();
    let fx = Fx::over(fx.w);
    offer_p01(&fx);
    tidied(&fx);
    finish(&fx.paths, &fx.agents, &fx.run);
    apply(&fx.paths, &fx.agents, &fx.run, NOW2).unwrap();
    assert_eq!(
        std::fs::read_to_string(fx.w.mem.join(".git/HEAD")).unwrap(),
        "ref: x"
    );
    assert!(std::fs::symlink_metadata(fx.w.mem.join("linked"))
        .unwrap()
        .file_type()
        .is_symlink());
    assert!(!fx.copy.join(".git").exists() && !fx.copy.join("linked").exists());
}

#[test]
fn apply_refuses_when_the_folder_changed_since_the_run_started() {
    let fx = finished();
    std::fs::write(fx.w.mem.join("who.md"), "a memory written in the night\n").unwrap();
    let before = live_bytes(&fx);
    let e = apply(&fx.paths, &fx.agents, &fx.run, NOW2)
        .unwrap_err()
        .to_string();
    assert!(
        e.contains("changed after the run started") && e.contains("who.md"),
        "{e}"
    );
    assert!(e.contains("nothing was changed"), "{e}");
    assert_eq!(live_bytes(&fx), before);
    // no backup was made for a refusal
    assert!(
        !backups_dir(&fx.paths).exists()
            || std::fs::read_dir(backups_dir(&fx.paths))
                .unwrap()
                .next()
                .is_none()
    );
}

#[test]
fn a_file_added_to_the_folder_since_also_counts_as_changed() {
    let fx = finished();
    std::fs::write(fx.w.mem.join("new-memory.md"), "x\n").unwrap();
    let e = apply(&fx.paths, &fx.agents, &fx.run, NOW2)
        .unwrap_err()
        .to_string();
    assert!(e.contains("new-memory.md"), "{e}");
}

#[test]
fn apply_refuses_a_copy_that_changed_what_a_memory_says() {
    let fx = finished();
    fx.write("who.md", &(fx.read_copy("who.md") + "an extra line\n"));
    let before = live_bytes(&fx);
    let e = apply(&fx.paths, &fx.agents, &fx.run, NOW2)
        .unwrap_err()
        .to_string();
    assert!(e.contains("breaks a rule") && e.contains("who.md"), "{e}");
    assert_eq!(live_bytes(&fx), before);
}

#[test]
fn apply_needs_a_run_that_finished() {
    let mut fx = finished();
    fx.run.status = "failed".into();
    let e = apply(&fx.paths, &fx.agents, &fx.run, NOW2)
        .unwrap_err()
        .to_string();
    assert!(e.contains("no result to apply"), "{e}");
}

#[test]
fn apply_needs_the_copy() {
    let fx = finished();
    std::fs::remove_dir_all(fx.copy.parent().unwrap()).unwrap();
    let e = apply(&fx.paths, &fx.agents, &fx.run, NOW2)
        .unwrap_err()
        .to_string();
    assert!(e.contains("copy is gone"), "{e}");
}

#[test]
fn apply_does_not_write_a_store_the_agent_no_longer_lists() {
    let fx = finished();
    std::fs::write(fx.w.dir.join("settings.json"), "{}").unwrap();
    let e = apply(&fx.paths, &fx.agents, &fx.run, NOW2)
        .unwrap_err()
        .to_string();
    assert!(e.contains("does not find that memory store"), "{e}");
}

#[test]
fn undo_brings_back_the_exact_bytes_and_a_second_apply_is_possible() {
    let fx = finished();
    let before = live_bytes(&fx);
    apply(&fx.paths, &fx.agents, &fx.run, NOW2).unwrap();
    assert_ne!(live_bytes(&fx), before);
    let u = undo(&fx.paths, &fx.agents, &fx.run, false, NOW2 + 1).unwrap();
    assert_eq!(live_bytes(&fx), before);
    assert_eq!(u.before_undo, None);
    assert!(fx.record().applied.unwrap().undone_at.is_some());
    // the folder is what the copy was made from again, so the result can be applied again
    apply(&fx.paths, &fx.agents, &fx.run, NOW2 + 2).unwrap();
    assert_eq!(live_bytes(&fx), Fx::snapshot(&fx.copy));
}

#[test]
fn undo_puts_back_a_file_apply_removed_and_removes_one_it_added() {
    let fx = Fx::new(3);
    let body = fx.read_live("p01.md");
    std::fs::write(fx.w.mem.join("p02.md"), &body).unwrap();
    let fx = Fx::over(fx.w);
    fx.remove("p02.md");
    let text = fx.read_copy("MEMORY.md");
    fx.write(
        "MEMORY.md",
        &text
            .lines()
            .filter(|l| !l.contains("(./p02.md)"))
            .collect::<Vec<_>>()
            .join("\n"),
    );
    let before = live_bytes(&fx);
    finish(&fx.paths, &fx.agents, &fx.run);
    apply(&fx.paths, &fx.agents, &fx.run, NOW2).unwrap();
    assert!(!fx.w.mem.join("p02.md").exists());
    undo(&fx.paths, &fx.agents, &fx.run, false, NOW2 + 1).unwrap();
    assert_eq!(live_bytes(&fx), before);
}

#[test]
fn undo_refuses_when_the_folder_changed_since_apply_unless_told_to_go_on() {
    let fx = finished();
    apply(&fx.paths, &fx.agents, &fx.run, NOW2).unwrap();
    std::fs::write(fx.w.mem.join("added-later.md"), "later\n").unwrap();
    let after = live_bytes(&fx);
    let e = undo(&fx.paths, &fx.agents, &fx.run, false, NOW2 + 1)
        .unwrap_err()
        .to_string();
    assert!(
        e.contains("changed after the tidy was applied") && e.contains("added-later.md"),
        "{e}"
    );
    assert!(e.contains("--even-if-changed"), "{e}");
    assert_eq!(live_bytes(&fx), after);
    // going on keeps the memory as it is now, in a backup of its own
    let u = undo(&fx.paths, &fx.agents, &fx.run, true, NOW2 + 2).unwrap();
    let kept = backups_dir(&fx.paths)
        .join(u.before_undo.unwrap())
        .join("files");
    assert_eq!(Fx::snapshot(&kept), after);
    assert!(!fx.w.mem.join("added-later.md").exists());
}

#[test]
fn undo_without_an_apply_and_apply_twice_are_refused() {
    let fx = finished();
    let e = undo(&fx.paths, &fx.agents, &fx.run, false, NOW2)
        .unwrap_err()
        .to_string();
    assert!(e.contains("not applied"), "{e}");
    apply(&fx.paths, &fx.agents, &fx.run, NOW2).unwrap();
    let e = apply(&fx.paths, &fx.agents, &fx.run, NOW2)
        .unwrap_err()
        .to_string();
    assert!(e.contains("applied already"), "{e}");
}

#[test]
fn undo_will_not_use_a_backup_that_was_changed() {
    let fx = finished();
    let a = apply(&fx.paths, &fx.agents, &fx.run, NOW2).unwrap();
    std::fs::write(
        backups_dir(&fx.paths).join(&a.backup).join("files/who.md"),
        "tampered\n",
    )
    .unwrap();
    let e = undo(&fx.paths, &fx.agents, &fx.run, false, NOW2 + 1)
        .unwrap_err()
        .to_string();
    assert!(e.contains("backup has changed"), "{e}");
}

#[test]
fn a_write_that_fails_halfway_puts_the_folder_back() {
    // the user may be root, for whom no folder is read-only
    if unsafe { libc::geteuid() } == 0 {
        return;
    }
    let t = tempfile::tempdir().unwrap();
    let (live, src, held) = (
        t.path().join("live"),
        t.path().join("src"),
        t.path().join("held"),
    );
    for (dir, a) in [(&live, "old a"), (&src, "new a"), (&held, "old a")] {
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        std::fs::write(dir.join("a.md"), a).unwrap();
        std::fs::write(dir.join("sub/keep.md"), "kept").unwrap();
    }
    std::fs::write(src.join("sub/new.md"), "new").unwrap();
    let (before, after, kept) = (
        tree::scan(&live).unwrap(),
        tree::scan(&src).unwrap(),
        tree::scan(&held).unwrap(),
    );
    // a.md is written first; the folder `sub` then refuses the new file
    let sub = live.join("sub");
    std::fs::set_permissions(&sub, std::os::unix::fs::PermissionsExt::from_mode(0o555)).unwrap();
    let r = sync_checked(&live, &before, &src, &after, (&held, &kept));
    std::fs::set_permissions(&sub, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    let e = r.unwrap_err().to_string();
    assert!(e.contains("your memory was put back as it was"), "{e}");
    assert_eq!(Fx::snapshot(&live), Fx::snapshot(&held));
}

#[test]
fn nothing_is_written_through_a_link() {
    let fx = Fx::new(2);
    let elsewhere = fx.w.tmp.path().join("elsewhere");
    std::fs::create_dir_all(&elsewhere).unwrap();
    std::os::unix::fs::symlink(&elsewhere, fx.w.mem.join("d")).unwrap();
    let fx = Fx::over(fx.w);
    fx.write("d/x.md", "x\n");
    let live = tree::scan(&fx.w.mem).unwrap();
    let copy = tree::scan(&fx.copy).unwrap();
    let e = sync(&fx.w.mem, &live, &fx.copy, &copy)
        .unwrap_err()
        .to_string();
    assert!(e.contains("link"), "{e}");
    assert!(std::fs::read_dir(&elsewhere).unwrap().next().is_none());
}
