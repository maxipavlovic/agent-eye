use super::*;

#[test]
fn doctor_finds_eye_on_path_under_either_name() {
    let t = tempfile::tempdir().unwrap();
    let bin = t.path().join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    let search = std::env::join_paths([&bin]).unwrap();
    let check = |p: Option<&std::ffi::OsStr>| path_check(&t.path().join("home-bin"), p);
    // neither: the one warning, naming both
    let c = check(Some(&search));
    assert!(
        !c.ok && c.msg.contains("neither agent-eye nor eye"),
        "{}",
        c.msg
    );
    assert!(!check(None).ok);
    // only the alias (what a user who runs `eye` has): fine, and says what is missing
    std::fs::write(bin.join(ALIAS_NAME), "").unwrap();
    let c = check(Some(&search));
    assert!(c.ok && c.msg.starts_with("eye is on PATH") && c.msg.ends_with("agent-eye is not"));
    // only the long name
    std::fs::remove_file(bin.join(ALIAS_NAME)).unwrap();
    std::fs::write(bin.join(BIN_NAME), "").unwrap();
    let c = check(Some(&search));
    assert!(c.ok && c.msg.starts_with("agent-eye is on PATH") && c.msg.ends_with("eye is not"));
    // both
    std::fs::write(bin.join(ALIAS_NAME), "").unwrap();
    let c = check(Some(&search));
    assert!(
        c.ok && c.msg.starts_with("agent-eye and eye are on PATH"),
        "{}",
        c.msg
    );
}

#[test]
fn doctor_says_whether_the_service_is_active() {
    let t = tempfile::tempdir().unwrap();
    let o = opts_for(t.path(), Manager::Systemd);
    let ask =
        |path: Option<&Path>, there: bool| service_check(&o, there, path.map(Path::as_os_str));
    crate::platform::test_support::script(t.path(), "systemctl", "echo active");
    let c = ask(Some(t.path()), true).unwrap();
    assert!(c.ok && c.msg == "the systemd unit is active", "{}", c.msg);
    crate::platform::test_support::script(t.path(), "systemctl", "echo inactive\nexit 3");
    let c = ask(Some(t.path()), true).unwrap();
    assert!(
        !c.ok
            && c.msg.contains("is inactive")
            && c.msg
                .contains("systemctl --user is-active agent-eye.service"),
        "{}",
        c.msg
    );
    crate::platform::test_support::script(t.path(), "systemctl", "exit 1");
    assert!(ask(Some(t.path()), true)
        .unwrap()
        .msg
        .contains("not reachable"));
    assert!(
        ask(Some(t.path()), false).is_none(),
        "no unit file, nothing to ask"
    );
    assert!(ask(None, true).is_none(), "not allowed to run it");
    let empty = tempfile::tempdir().unwrap();
    assert!(ask(Some(empty.path()), true).is_none(), "no systemctl here");
    let launchd = opts_for(t.path(), Manager::Launchd);
    assert!(service_check(&launchd, true, Some(t.path().as_os_str())).is_none());
}

#[test]
fn doctor_names_the_service_file_of_its_manager() {
    for (manager, what) in [
        (Manager::Launchd, "launch agent"),
        (Manager::Systemd, "systemd unit"),
    ] {
        let t = tempfile::tempdir().unwrap();
        let o = opts_for(t.path(), manager);
        let paths = Paths {
            home: o.eye_home.clone(),
        };
        let r = doctor(&o, &paths, &Config::default(), &Agents::default());
        assert!(
            r.iter()
                .any(|c| !c.ok && c.msg.starts_with(&format!("{what} file missing"))),
            "{manager:?}"
        );
        assert!(
            r.iter()
                .any(|c| c.msg.contains("daemon not running")
                    && c.msg.contains(manager.start_hint())),
            "{manager:?}"
        );
    }
}

#[test]
fn doctor_says_whether_due_reminders_show_a_desktop_notice() {
    let t = tempfile::tempdir().unwrap();
    let o = opts(t.path());
    let paths = Paths {
        home: o.eye_home.clone(),
    };
    let (agents, _) = claude(t.path());
    let line = |cfg: &Config| {
        let r = doctor(&o, &paths, cfg, &agents);
        let l: Vec<_> = r
            .iter()
            .filter(|c| c.msg.contains("desktop notices"))
            .collect();
        assert_eq!(l.len(), 1);
        l[0].msg.clone()
    };
    assert!(line(&Config::default()).contains("off"));
    let mut on = Config::default();
    on.remind.notify = true;
    assert!(line(&on).contains(": on"));
}

#[test]
fn doctor_runs_on_empty_dirs() {
    let t = tempfile::tempdir().unwrap();
    let o = opts(t.path());
    let paths = Paths {
        home: o.eye_home.clone(),
    };
    let (agents, _) = claude(t.path());
    let r = doctor(&o, &paths, &Config::default(), &agents);
    assert!(r.iter().any(|c| !c.ok && c.msg.contains("hooks missing")));
    // no agent enabled: a clear line, no crash
    let none = doctor(&o, &paths, &Config::default(), &Agents::default());
    assert!(none
        .iter()
        .any(|c| !c.ok && c.msg.contains("no agent is enabled")));
}
