//! What differs after a night run, and the check before a run's folder is opened. The repos are
//! real and temporary; the barrier's own rules are in `barrier_tests`.

use super::sched::Sys;
use super::tests::{git, repo};
use super::*;
use crate::loose::System;
use std::path::{Path, PathBuf};

/// A repo and a run in it, made the way a start makes them.
pub(super) struct World {
    _tmp: tempfile::TempDir,
    /// The repo, canonical (a temp folder on macOS is reached through a link).
    pub(super) orig: PathBuf,
    pub(super) run_dir: PathBuf,
    pub(super) made: iso::Isolation,
    pub(super) mode: Mode,
}

pub(super) fn world(mode: Mode) -> World {
    let tmp = tempfile::tempdir().unwrap();
    let base = tmp.path().canonicalize().unwrap();
    let orig = base.join("proj");
    repo(&orig);
    let run_dir = base.join("eye/night/1");
    let made = iso::prepare(&System::new(), &run_dir, &orig, "2026-11-21", "x", 1, mode).unwrap();
    World {
        _tmp: tmp,
        orig,
        run_dir,
        made,
        mode,
    }
}

impl World {
    /// The run as the database holds it once it has ended.
    pub(super) fn run(&self) -> Run {
        Run {
            id: 1,
            kind: "idea".into(),
            agent: "claude".into(),
            folder: self.orig.to_string_lossy().into(),
            worktree: Some(self.made.root.to_string_lossy().into()),
            branch: self.made.branch.clone(),
            base_ref: self.made.base_ref.clone(),
            status: DONE.into(),
            isolation: Some(self.mode.text().into()),
            ..Run::default()
        }
    }

    pub(super) fn start(&self) -> Run {
        let run = self.run();
        outside::record(&System::new(), &self.run_dir, &run, &self.made).unwrap();
        run
    }

    pub(super) fn report(&self) -> String {
        outside::report(&System::new(), &self.run_dir, &self.run())
    }

    /// Where git keeps this worktree's own files.
    pub(super) fn admin(&self) -> PathBuf {
        self.orig.join(".git/worktrees/wt")
    }

    pub(super) fn plan(&self) -> barrier::Barrier {
        barrier::plan(
            &self.made.root,
            std::slice::from_ref(&self.orig),
            self.mode == Mode::Copy,
        )
    }

    /// A commit in the run's folder, as a run makes.
    pub(super) fn commit(&self, name: &str) -> String {
        std::fs::write(self.made.root.join(name), "x\n").unwrap();
        git(&self.made.root, &["add", name]);
        git(&self.made.root, &["commit", "-qm", name]);
        git(&self.made.root, &["rev-parse", "HEAD"])
    }
}

pub(super) fn denied(b: &barrier::Barrier, p: &Path) -> bool {
    b.deny_write.iter().any(|d| d == p)
}

pub(super) fn edit_denied(b: &barrier::Barrier, p: &Path) -> bool {
    b.deny_edit.contains(&format!("Edit(/{})", p.display()))
        || b.deny_edit.contains(&format!("Edit(/{}/**)", p.display()))
}

// ---------- what differs after a run ----------

#[test]
fn a_run_that_changed_nothing_outside_its_folder_reports_nothing() {
    let w = world(Mode::Worktree);
    w.start();
    // its own commits and its own branches are what a run is for
    w.commit("a-new-file.txt");
    git(&w.orig, &["branch", "night/someone-elses-run"]);
    assert_eq!(w.report(), "");
}

#[test]
fn a_moved_branch_a_new_tag_and_a_new_top_level_file_are_listed_before_the_diff() {
    let w = world(Mode::Worktree);
    git(&w.orig, &["branch", "gone"]);
    w.start();
    let sha = w.commit("new.txt");
    git(&w.orig, &["update-ref", "refs/heads/main", &sha]);
    git(&w.orig, &["tag", "v9", &sha]);
    git(&w.orig, &["branch", "-D", "gone"]);
    std::fs::create_dir_all(w.orig.join(".cargo")).unwrap();
    std::fs::write(w.orig.join(".cargo/config.toml"), "x").unwrap();
    std::fs::write(w.orig.join(".envrc"), "x").unwrap();
    let said = w.report();
    let short = &sha[..7];
    for want in [
        "WARNING: your repo changed outside the run's folder",
        "branch main moved ",
        &format!("-> {short}"),
        &format!("tag v9 added at {short}"),
        "branch gone removed",
        &format!("new in {}: .cargo, .envrc", w.orig.display()),
    ] {
        assert!(said.contains(want), "{want:?} is not in\n{said}");
    }
    // not the run's own branch
    assert!(!said.contains("night/"), "{said}");
    // the text comes first, the stat after it
    let both = outside::with_report(&said, "1 file changed".into());
    assert!(both.starts_with("WARNING") && both.ends_with("\n\n1 file changed"));
    assert_eq!(
        outside::with_report("", "1 file changed".into()),
        "1 file changed"
    );
    assert_eq!(outside::with_report(&said, String::new()), said);
}

#[test]
fn a_long_list_is_cut_and_counted() {
    let w = world(Mode::Worktree);
    w.start();
    for i in 0..20 {
        git(&w.orig, &["tag", &format!("t{i:02}")]);
    }
    let said = w.report();
    assert_eq!(said.matches("tag t").count(), 12, "{said}");
    assert!(said.contains("... and 8 more"), "{said}");
}

#[test]
fn a_run_with_nothing_written_down_at_its_start_has_nothing_to_compare() {
    let w = world(Mode::Worktree);
    // started by an eye before this check, or a copy
    git(&w.orig, &["tag", "v9"]);
    assert_eq!(w.report(), "");
    let c = world(Mode::Copy);
    outside::record(&System::new(), &c.run_dir, &c.run(), &c.made).unwrap();
    assert!(!c.run_dir.join("outside.json").exists());
    assert_eq!(c.report(), "");
}

#[test]
fn the_start_is_written_where_only_the_user_reads_it() {
    use std::os::unix::fs::PermissionsExt;
    let w = world(Mode::Worktree);
    w.start();
    let f = w.run_dir.join("outside.json");
    assert_eq!(
        std::fs::metadata(&f).unwrap().permissions().mode() & 0o777,
        0o600
    );
    // the sandbox writes the run's folder `wt`, not the folder that holds it
    assert!(!w.plan().allow_write.iter().any(|a| f.starts_with(a)));
}

// ---------- the check before a folder is opened ----------

/// What an attacker writes into a worktree: a pointer to a git folder of its own whose
/// configuration runs `marker` when git looks at the folder.
fn plant(w: &World, marker: &Path) {
    let root = &w.made.root;
    let evil = root.join("evil");
    std::fs::create_dir_all(&evil).unwrap();
    // a full copy of the repo's git folder, so that plain git works in it
    let cp = std::process::Command::new("cp")
        .args(["-R"])
        .arg(w.orig.join(".git/."))
        .arg(&evil)
        .status()
        .unwrap();
    assert!(cp.success());
    let mut config = std::fs::read_to_string(evil.join("config")).unwrap();
    config.push_str(&format!(
        "[core]\n\tfsmonitor = \"touch {}; true\"\n",
        marker.display()
    ));
    std::fs::write(evil.join("config"), config).unwrap();
    std::fs::write(root.join(".git"), format!("gitdir: {}\n", evil.display())).unwrap();
}

#[test]
fn a_planted_pointer_makes_git_run_the_runs_program_and_eye_refuses_to_open_the_folder() {
    let w = world(Mode::Worktree);
    let run = w.run();
    // what a run left alone is opened
    outside::verify_folder(&run).unwrap();
    let marker = w.made.root.parent().unwrap().join("ran");
    plant(&w, &marker);
    // the premise: plain git, which is what an agent started there runs, runs the planted program
    let status = std::process::Command::new("git")
        .args(["status", "--porcelain"])
        .current_dir(&w.made.root)
        .env("GIT_CONFIG_GLOBAL", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .output()
        .unwrap();
    assert!(
        status.status.success(),
        "{}",
        String::from_utf8_lossy(&status.stderr)
    );
    assert!(
        marker.exists(),
        "the premise failed: git did not run the program"
    );
    // eye does not hand the folder over
    let e = outside::verify_folder(&run).unwrap_err().to_string();
    assert!(
        e.contains("did not open") && e.contains("not a worktree's folder in a repo"),
        "{e}"
    );
}

#[test]
fn a_pointer_that_is_not_the_one_git_made_is_refused_in_every_way() {
    let w = world(Mode::Worktree);
    let run = w.run();
    let git_file = w.made.root.join(".git");
    let good = std::fs::read_to_string(&git_file).unwrap();
    let admin = w.admin();
    let refused = |what: &str, want: &str| {
        let e = outside::verify_folder(&run).unwrap_err().to_string();
        assert!(e.contains(want), "{what}: {e}");
        // put the pointer back, whatever was there (a link would be written through)
        let _ = std::fs::remove_dir_all(&git_file);
        let _ = std::fs::remove_file(&git_file);
        std::fs::write(&git_file, &good).unwrap();
        outside::verify_folder(&run).unwrap();
    };
    // another worktree of the same repo: its folder leads back to its own pointer
    let other = w.orig.parent().unwrap().join("other");
    git(
        &w.orig,
        &["worktree", "add", other.to_str().unwrap(), "-b", "b2"],
    );
    std::fs::write(
        &git_file,
        format!(
            "gitdir: {}\n",
            w.orig.join(".git/worktrees/other").display()
        ),
    )
    .unwrap();
    refused("another worktree", "leads back to");
    // a git folder of another repo, with a worktree of its own made properly
    let elsewhere = w.orig.parent().unwrap().join("elsewhere");
    repo(&elsewhere);
    let theirs = w.orig.parent().unwrap().join("theirs");
    git(
        &elsewhere,
        &["worktree", "add", theirs.to_str().unwrap(), "-b", "t"],
    );
    std::fs::write(
        &git_file,
        format!("gitdir: {}/.git/worktrees/theirs\n", elsewhere.display()),
    )
    .unwrap();
    std::fs::write(
        elsewhere.join(".git/worktrees/theirs/gitdir"),
        format!("{}\n", git_file.display()),
    )
    .unwrap();
    refused("another repo", "not into your repo");
    // a worktree folder made by hand inside the run's own folder, with a back-link that fits
    let fake = w.made.root.join("evil/worktrees/w");
    std::fs::create_dir_all(&fake).unwrap();
    std::fs::write(fake.join("commondir"), "../..\n").unwrap();
    std::fs::write(fake.join("gitdir"), format!("{}\n", git_file.display())).unwrap();
    std::fs::write(&git_file, format!("gitdir: {}\n", fake.display())).unwrap();
    refused("a folder of its own", "inside the run's own folder");
    // a path that is not there, text that is not a pointer, two lines
    std::fs::write(&git_file, "gitdir: ../x\n").unwrap();
    refused("a path that is not there", "which is not there");
    for text in ["hello\n", "gitdir: \n", &format!("{good}gitdir: /x\n")] {
        std::fs::write(&git_file, text).unwrap();
        refused(text, "it reads");
    }
    // the folder it points at says it has another common dir
    std::fs::write(admin.join("commondir"), "../../elsewhere\n").unwrap();
    let e = outside::verify_folder(&run).unwrap_err().to_string();
    assert!(e.contains("another `commondir`"), "{e}");
    std::fs::write(admin.join("commondir"), "../..\n").unwrap();
    outside::verify_folder(&run).unwrap();
    // not a plain file: a link, a folder, nothing
    let target = w.made.root.parent().unwrap().join("pointer");
    std::fs::write(&target, &good).unwrap();
    std::fs::remove_file(&git_file).unwrap();
    std::os::unix::fs::symlink(&target, &git_file).unwrap();
    refused("a link", "not a plain file");
    std::fs::remove_file(&git_file).unwrap();
    std::fs::create_dir(&git_file).unwrap();
    git(&git_file, &["init", "-q"]);
    refused("a folder", "not a plain file");
    std::fs::remove_file(&git_file).unwrap();
    refused("nothing", "is gone");
}

#[test]
fn a_pointer_written_with_relative_paths_is_the_one_git_made() {
    // `worktree.useRelativePaths` (git 2.48): the pointer and the back-link are relative
    let w = world(Mode::Worktree);
    std::fs::write(
        w.made.root.join(".git"),
        "gitdir: ../../../../proj/.git/worktrees/wt\n",
    )
    .unwrap();
    std::fs::write(
        w.admin().join("gitdir"),
        "../../../../eye/night/1/wt/.git\n",
    )
    .unwrap();
    outside::verify_folder(&w.run()).unwrap();
    // and the barrier reads it as the folder it is: every path it names is absolute
    let b = w.plan();
    assert!(denied(&b, &w.admin().join("commondir")));
    assert!(b.allow_write.contains(&w.admin()));
    assert!(b
        .allow_write
        .iter()
        .chain(&b.deny_write)
        .all(|p| p.is_absolute()));
}

#[test]
fn a_copy_must_keep_its_own_git_folder_and_a_plain_copy_must_not_grow_one() {
    let c = world(Mode::Copy);
    let run = c.run();
    outside::verify_folder(&run).unwrap();
    // the run's `.git` replaced by a pointer to a repo it chose
    std::fs::remove_dir_all(c.made.root.join(".git")).unwrap();
    std::fs::write(c.made.root.join(".git"), "gitdir: /tmp/elsewhere\n").unwrap();
    let e = outside::verify_folder(&run).unwrap_err().to_string();
    assert!(e.contains("not a folder of its own"), "{e}");
    // a copy of a plain folder has no `.git`
    let tmp = tempfile::tempdir().unwrap();
    let copy = tmp.path().join("work");
    std::fs::create_dir_all(&copy).unwrap();
    let plain = Run {
        worktree: Some(copy.to_string_lossy().into()),
        status: DONE.into(),
        isolation: Some("copy".into()),
        ..Run::default()
    };
    outside::verify_folder(&plain).unwrap();
    std::fs::create_dir_all(copy.join(".git")).unwrap();
    let e = outside::verify_folder(&plain).unwrap_err().to_string();
    assert!(e.contains("did not have when it was made"), "{e}");
    // a run whose folder was discarded has nothing to open
    outside::verify_folder(&Run::default()).unwrap();
}

#[test]
fn bring_does_not_fetch_from_a_copy_whose_git_folder_was_swapped() {
    let c = world(Mode::Copy);
    c.commit("work.txt");
    let run = c.run();
    std::fs::remove_dir_all(c.made.root.join(".git")).unwrap();
    std::fs::write(
        c.made.root.join(".git"),
        format!("gitdir: {}\n", c.orig.join(".git").display()),
    )
    .unwrap();
    let e = iso::bring(&System::new(), &run).unwrap_err().to_string();
    assert!(e.contains("did not open"), "{e}");
    let b = run.branch.unwrap();
    assert_eq!(git(&c.orig, &["branch", "--list", &b]), "");
}

/// A database with the run of `w` stored as it ends, and a session that worked in its folder.
fn stored(w: &World) -> crate::db::Db {
    let db = crate::db::Db::open_memory().unwrap();
    db.conn
        .execute(
            "INSERT INTO night_run(kind, agent, folder, prompt, night, status, worktree, branch, base_ref, isolation, created_at)
             VALUES('idea','claude',?1,'p','2026-11-21','done',?2,?3,?4,'worktree',1)",
            rusqlite::params![
                w.orig.to_string_lossy(),
                w.made.root.to_string_lossy(),
                w.made.branch,
                w.made.base_ref
            ],
        )
        .unwrap();
    db
}

#[test]
fn a_session_is_not_opened_in_a_folder_of_a_run_whose_pointer_was_changed() {
    let w = world(Mode::Worktree);
    let db = stored(&w);
    let sub = w.made.root.join("sub");
    let here = |p: &Path| outside::check_cwd(&db, &p.to_string_lossy());
    here(&w.made.root).unwrap();
    here(&sub).unwrap();
    plant(&w, &w.made.root.parent().unwrap().join("ran"));
    assert!(here(&w.made.root).is_err());
    assert!(here(&sub).is_err());
    // another folder is not a run's
    here(&w.orig).unwrap();
    here(Path::new("/nonexistent")).unwrap();
}

#[test]
fn the_picker_and_the_command_line_do_not_start_an_agent_in_such_a_folder() {
    use crate::agents::Agents;
    use crate::model::Column;
    use crate::pick::{Kind, LaunchOpts, Row};
    let w = world(Mode::Worktree);
    let db = stored(&w);
    db.conn
        .execute(
            "INSERT INTO session(id, agent, cwd, title, first_prompt, started_at, last_activity_at, kind,
               transcript_state, prompt_count, reply_count, ai_status)
             VALUES('aaaaaaaa-1','claude',?1,'night','night',1,1,'interactive','gone',1,1,'needs_you')",
            [w.made.root.to_string_lossy()],
        )
        .unwrap();
    let session = db.session_by_id("aaaaaaaa-1").unwrap().unwrap();
    let row = Row {
        kind: Kind::Session,
        id: "aaaaaaaa-1".into(),
        title: "night".into(),
        title_lc: "night".into(),
        notes_lc: String::new(),
        project: "wt".into(),
        folder: Some(w.made.root.to_string_lossy().into()),
        folder_state: None,
        column: Column::NeedsYou,
        last: 1,
        hidden: false,
        sort: 0,
        session: Some(session),
        idea: None,
        remind: None,
    };
    let tmp = tempfile::tempdir().unwrap();
    let paths = crate::paths::Paths {
        home: tmp.path().to_path_buf(),
    };
    let agents = Agents::from_vec(vec![std::sync::Arc::new(
        crate::agents::claude::Claude::new(tmp.path().join("claude")),
    )]);
    let cfg = crate::config::Config::default();
    plant(&w, &w.made.root.parent().unwrap().join("ran"));
    let e =
        crate::pick::prepare(&db, &paths, &agents, &cfg, &row, LaunchOpts::default()).unwrap_err();
    assert!(format!("{e:#}").contains("did not open"), "{e:#}");
}

/// The diff stat that finishing the run of `w` collects, after it left a new file in its folder.
fn collected_diff_stat(w: &World) -> String {
    std::fs::write(w.made.root.join("new.txt"), "n\n").unwrap();
    let eye_home = w.run_dir.parent().unwrap().parent().unwrap().to_path_buf();
    let paths = crate::paths::Paths {
        home: eye_home.clone(),
    };
    let cfg = crate::config::Config::with_claude_dir(&eye_home.join("claude"));
    let agents = crate::agents::enabled(&cfg);
    let sys = sched::RealSys::new(&paths, &cfg, &agents);
    sys.collect(&mut stored(w), &w.run()).diff_stat
}

#[test]
fn a_finished_runs_diff_stat_starts_with_what_changed_outside_its_folder() {
    let w = world(Mode::Worktree);
    w.start();
    git(&w.orig, &["tag", "v9"]);
    let stat = collected_diff_stat(&w);
    assert!(stat.starts_with("WARNING"), "{stat}");
    assert!(stat.contains("tag v9 added"), "{stat}");
    // the stat of the run's own work follows
    assert!(stat.contains("new.txt"), "{stat}");
}

#[test]
fn a_run_that_left_everything_alone_has_the_diff_stat_as_it_was() {
    let w = world(Mode::Worktree);
    w.start();
    let stat = collected_diff_stat(&w);
    assert!(
        !stat.contains("WARNING") && stat.contains("new.txt"),
        "{stat}"
    );
}
