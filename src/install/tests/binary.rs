use super::*;

/// Options for a Homebrew install under `t/brew`, run the way `Opts::resolve` sets it up, with
/// an older copy of the binary (and its alias) in `t/local`.
fn homebrew_opts(t: &Path) -> Opts {
    let prefix = package::tests::brew(&t.join("brew"), "0.2.0");
    let local = t.join("local");
    std::fs::create_dir_all(&local).unwrap();
    std::fs::write(local.join(BIN_NAME), "an older copy").unwrap();
    std::os::unix::fs::symlink(BIN_NAME, local.join(ALIAS_NAME)).unwrap();
    let mut o = opts(t);
    o.exe = prefix.join("bin/agent-eye");
    o.bin_dir = prefix.join("opt/agent-eye/bin");
    o.package = Some(Package::Homebrew);
    o.old_bin_dir = Some(local);
    o
}

#[test]
fn a_homebrew_binary_runs_where_it_is_and_an_older_copy_becomes_a_link_to_it() {
    let t = tempfile::tempdir().unwrap();
    let o = homebrew_opts(t.path());
    let keg = o.bin_dir.join(BIN_NAME).canonicalize().unwrap();
    let rep = install(&o, &Agents::default()).unwrap();
    let row = &rep.row("binary").unwrap().text;
    assert!(
        row.contains("agent-eye (Homebrew's), eye -> agent-eye;"),
        "{row}"
    );
    assert!(row.contains("now links to it"), "{row}");
    // Homebrew's files are as brew left them
    assert_eq!(std::fs::read_to_string(&keg).unwrap(), "0.2.0");
    assert_eq!(
        std::fs::read_link(keg.with_file_name(ALIAS_NAME)).unwrap(),
        Path::new(BIN_NAME)
    );
    // the older copy is now the current binary, and the service runs the one that upgrades
    let local = o.old_bin_dir.clone().unwrap();
    assert_eq!(
        std::fs::read_link(local.join(BIN_NAME)).unwrap(),
        o.eye_bin()
    );
    assert_eq!(
        std::fs::read_to_string(local.join(ALIAS_NAME)).unwrap(),
        "0.2.0"
    );
    let unit = std::fs::read_to_string(o.unit()).unwrap();
    assert!(unit.contains(&o.eye_bin().display().to_string()), "{unit}");

    let again = install(&o, &Agents::default()).unwrap();
    assert!(!again.row("binary").unwrap().text.contains("links"));

    let gone = uninstall(&o, &Agents::default()).unwrap();
    let row = &gone.row("binary").unwrap().text;
    assert!(
        row.contains("(`brew uninstall agent-eye` removes it); removed "),
        "{row}"
    );
    assert!(keg.is_file() && keg.with_file_name(ALIAS_NAME).exists());
    assert!(local.join(BIN_NAME).symlink_metadata().is_err());
    assert!(local.join(ALIAS_NAME).symlink_metadata().is_err());
}

#[test]
fn a_dry_run_says_it_would_link_the_older_copy_and_leaves_it() {
    let t = tempfile::tempdir().unwrap();
    let mut o = homebrew_opts(t.path());
    o.dry_run = true;
    let rep = install(&o, &Agents::default()).unwrap();
    assert!(rep.row("binary").unwrap().text.contains("would link to it"));
    let old = o.old_bin_dir.unwrap().join(BIN_NAME);
    assert_eq!(std::fs::read_to_string(old).unwrap(), "an older copy");
}

#[test]
fn an_eye_that_already_runs_the_binary_is_left_as_it_is() {
    // `--bin-dir /opt/homebrew/bin`: brew's own `eye` link must survive, or the next
    // `brew upgrade` cannot link the new version
    let t = tempfile::tempdir().unwrap();
    let prefix = package::tests::brew(t.path(), "0.2.0");
    let mut o = opts(t.path());
    o.exe = prefix.join("bin/agent-eye");
    o.bin_dir = prefix.join("bin");
    let brews = std::fs::read_link(o.alias_bin()).unwrap();
    let rep = install(&o, &Agents::default()).unwrap();
    let row = &rep.row("binary").unwrap().text;
    assert!(!row.contains("linked"), "{row}");
    assert_eq!(std::fs::read_link(o.alias_bin()).unwrap(), brews);

    let gone = uninstall(&o, &Agents::default()).unwrap();
    assert!(gone.row("binary").unwrap().text.starts_with("kept "));
    assert_eq!(std::fs::read_link(o.alias_bin()).unwrap(), brews);
    assert!(o.eye_bin().exists());
}

#[test]
fn purge_refuses_a_folder_that_holds_the_home_folder() {
    let t = tempfile::tempdir().unwrap();
    let (agents, _) = claude(t.path());
    for bad in [PathBuf::from("/"), account_home().unwrap()] {
        let mut o = opts(t.path());
        o.eye_home = bad;
        o.purge = true;
        o.dry_run = true;
        assert!(uninstall(&o, &agents).is_err());
    }
    let mut o = opts(t.path());
    o.purge = true;
    assert!(uninstall(&o, &agents).is_ok());
}

#[test]
fn purge_refuses_a_folder_that_is_not_eyes() {
    let t = tempfile::tempdir().unwrap();
    let (agents, _) = claude(t.path());
    let project = t.path().join("code");
    std::fs::create_dir_all(project.join("src")).unwrap();
    std::fs::write(project.join("src/main.rs"), "fn main() {}").unwrap();
    let mut o = opts(t.path());
    o.eye_home = project.clone();
    o.purge = true;
    let e = uninstall(&o, &agents).unwrap_err();
    assert!(
        format!("{e:#}").contains("neither eye.db nor config.toml"),
        "{e:#}"
    );
    assert!(project.join("src/main.rs").exists());
    // eye's own folder, by either file, goes; a folder that is not there is nothing to refuse
    for file in ["eye.db", "config.toml"] {
        let mine = t.path().join(format!("mine-{file}"));
        std::fs::create_dir_all(&mine).unwrap();
        std::fs::write(mine.join(file), "").unwrap();
        o.eye_home = mine.clone();
        uninstall(&o, &agents).unwrap();
        assert!(!mine.exists(), "{file}");
    }
    o.eye_home = t.path().join("never-made");
    assert!(uninstall(&o, &agents).is_ok());
}
