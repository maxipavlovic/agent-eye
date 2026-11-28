use super::*;
use crate::platform::test_support::{self, FAST};

#[test]
fn only_the_daemon_of_this_home_is_restarted() {
    for manager in MANAGERS {
        let t = tempfile::tempdir().unwrap();
        let o = opts_for(t.path(), manager);
        assert!(!o.unit_serves_home(), "{manager:?}: no unit, no daemon");
        std::fs::create_dir_all(&o.service_dir).unwrap();
        std::fs::write(o.unit(), unit_text(&o, &Agents::default())).unwrap();
        assert!(o.unit_serves_home(), "{manager:?}");
        let mut other = o.clone();
        other.eye_home = t.path().join("other");
        assert!(
            !other.unit_serves_home(),
            "{manager:?}: the unit runs another home"
        );
    }
}

#[test]
fn a_temp_service_dir_never_runs_the_service_manager() {
    for manager in MANAGERS {
        let t = tempfile::tempdir().unwrap();
        let mut o = opts_for(t.path(), manager);
        o.no_service = false;
        assert!(o.service_path().is_none(), "{manager:?}");
        let r = restart_daemon(&o);
        assert!(!r.failed);
        assert_eq!(
            daemon(&r),
            "not restarted (the service folder is not the default one); restart the daemon to apply"
        );
    }
}

#[test]
fn the_real_service_dir_runs_it_unless_told_not_to() {
    for manager in MANAGERS {
        let t = tempfile::tempdir().unwrap();
        let mut o = opts_for(t.path(), manager);
        o.service_dir = manager.default_dir(&account_home().unwrap());
        o.no_service = false;
        assert!(o.service_path().is_some(), "{manager:?}");
        o.no_service = true;
        assert!(o.service_path().is_none(), "--no-service");
        o.no_service = false;
        o.dry_run = true;
        assert!(o.service_path().is_none(), "--dry-run");
    }
}

/// Options for a service manager that has a stand-in for its program (`t/stub`): the real
/// manager is never run.
fn with_stand_in(t: &Path, manager: Manager) -> (Opts, PathBuf) {
    let stub = t.join("stub");
    std::fs::create_dir_all(&stub).unwrap();
    match manager {
        Manager::Launchd => test_support::launchd(&stub),
        Manager::Systemd => test_support::systemd(&stub),
    }
    let mut o = opts_for(t, manager);
    o.no_service = false;
    o.programs = Some(stub.clone().into_os_string());
    o.timing = FAST;
    (o, stub)
}

/// The state file that says the stand-in's service is running.
fn running(manager: Manager) -> &'static str {
    match manager {
        Manager::Launchd => "loaded",
        Manager::Systemd => "active",
    }
}

fn program(manager: Manager) -> &'static str {
    match manager {
        Manager::Launchd => "launchctl",
        Manager::Systemd => "systemctl",
    }
}

/// What the stand-in was asked since the last time, and forget it.
fn asked(stub: &Path, manager: Manager) -> Vec<String> {
    let name = program(manager);
    let got = test_support::calls(stub, name);
    let _ = std::fs::remove_file(stub.join(format!("{name}.log")));
    got
}

#[test]
fn an_install_starts_a_daemon_that_is_not_running_and_restarts_one_that_is() {
    for manager in MANAGERS {
        let t = tempfile::tempdir().unwrap();
        let (o, stub) = with_stand_in(t.path(), manager);
        let none = Agents::default();
        let run = |o: &Opts| install(o, &none).unwrap();

        let first = run(&o);
        let text = daemon(&first);
        assert!(!first.failed, "{manager:?}: {text}");
        assert!(text.starts_with("started ("), "{manager:?}: {text}");
        assert!(text.contains(", file added"), "{manager:?}: {text}");
        assert!(has_pid(text) == (manager == Manager::Launchd), "{text}");
        let want: &[&str] = match manager {
            Manager::Launchd => &["print", "bootstrap", "print"],
            Manager::Systemd => &["is-active", "daemon-reload", "enable", "is-active"],
        };
        assert_eq!(asked(&stub, manager), want, "{manager:?}: not running");

        // running, file as it was: restarted in place, never unloaded
        let again = run(&o);
        let text = daemon(&again);
        assert!(!again.failed, "{text}");
        assert!(
            text.starts_with("restarted on the new binary ("),
            "{manager:?}: {text}"
        );
        let want: &[&str] = match manager {
            Manager::Launchd => &["print", "kickstart", "print"],
            Manager::Systemd => &["is-active", "restart", "is-active"],
        };
        assert_eq!(
            asked(&stub, manager),
            want,
            "{manager:?}: running, unchanged"
        );

        // running, the file changes: loaded again from the new one
        let mut text = std::fs::read_to_string(o.unit()).unwrap();
        text.push('\n');
        std::fs::write(o.unit(), text).unwrap();
        let changed = run(&o);
        assert!(!changed.failed, "{:?}", changed.rows);
        assert!(
            daemon(&changed).starts_with("restarted with its new "),
            "{manager:?}: {:?}",
            changed.rows
        );
        let calls = asked(&stub, manager);
        match manager {
            Manager::Launchd => {
                let at = |w: &str| calls.iter().position(|c| c == w).unwrap();
                assert!(at("bootout") < at("bootstrap"), "{calls:?}");
                assert_eq!(calls.iter().filter(|c| *c == "bootstrap").count(), 1);
                assert!(!calls.contains(&"kickstart".into()), "{calls:?}");
            }
            Manager::Systemd => assert_eq!(
                calls,
                [
                    "is-active",
                    "daemon-reload",
                    "enable",
                    "restart",
                    "is-active"
                ]
            ),
        }
        assert!(test_support::has(&stub, running(manager)));
    }
}

fn has_pid(text: &str) -> bool {
    text.contains(", pid 4242)")
}

#[test]
fn an_install_that_cannot_start_the_daemon_says_so_and_fails() {
    for manager in MANAGERS {
        let t = tempfile::tempdir().unwrap();
        let (o, stub) = with_stand_in(t.path(), manager);
        match manager {
            Manager::Launchd => test_support::set(&stub, "bootstrap_fails", "99"),
            Manager::Systemd => test_support::set(&stub, "no_session", ""),
        }
        let done = install(&o, &Agents::default()).unwrap();
        let line = daemon(&done);
        assert!(done.failed, "{manager:?}: {line}");
        assert!(
            line.starts_with("could not start (")
                && line.ends_with("doctor`, or start it with `agent-eye daemon`."),
            "{line}"
        );
        match manager {
            Manager::Launchd => assert!(
                line.contains("(launchctl bootstrap failed: Input/output error)"),
                "{line}"
            ),
            Manager::Systemd => assert!(line.contains("Failed to connect to bus"), "{line}"),
        }
        // the manager's own words are not passed on
        let all = done.body(true);
        for raw in ["Try re-running", "Bootstrap failed: 5"] {
            assert!(!all.contains(raw), "{raw}: {all}");
        }
        assert!(o.unit().is_file(), "the file is written all the same");
    }
}

#[test]
fn an_uninstall_waits_until_the_service_is_gone_before_it_removes_anything() {
    for manager in MANAGERS {
        let t = tempfile::tempdir().unwrap();
        let (o, stub) = with_stand_in(t.path(), manager);
        install(&o, &Agents::default()).unwrap();
        assert!(test_support::has(&stub, running(manager)));
        asked(&stub, manager);
        test_support::set(&stub, "unloading", "3");
        let done = uninstall(&o, &Agents::default()).unwrap();
        let text = daemon(&done);
        assert!(!done.failed, "{text}");
        assert!(text.starts_with("stopped ("), "{manager:?}: {text}");
        assert!(text.contains(", removed "), "{manager:?}: {text}");
        assert!(!test_support::has(&stub, running(manager)), "{manager:?}");
        assert!(!o.unit().exists());
        let calls = asked(&stub, manager);
        match manager {
            Manager::Launchd => {
                let out = calls.iter().position(|c| c == "bootout").unwrap();
                let looks = calls[out..].iter().filter(|c| *c == "print").count();
                assert!(
                    looks >= 3,
                    "it looked until the service was gone: {calls:?}"
                );
            }
            Manager::Systemd => assert_eq!(
                calls,
                ["is-active", "disable", "daemon-reload"],
                "{manager:?}"
            ),
        }
        // nothing running: said, and not an error
        let again = uninstall(&o, &Agents::default()).unwrap();
        assert!(!again.failed);
        assert!(daemon(&again).starts_with("was not running"));
    }
}

#[test]
fn an_uninstall_that_cannot_stop_the_daemon_says_so_and_fails() {
    let t = tempfile::tempdir().unwrap();
    let (o, stub) = with_stand_in(t.path(), Manager::Launchd);
    install(&o, &Agents::default()).unwrap();
    test_support::set(&stub, "unloading", "100000");
    let done = uninstall(&o, &Agents::default()).unwrap();
    let text = daemon(&done);
    assert!(done.failed, "{text}");
    assert!(
        text.starts_with("could not stop (launchctl bootout did not finish"),
        "{text}"
    );
    assert!(text.contains("`launchctl bootout gui/"), "by hand: {text}");
}

#[test]
fn an_older_launch_agent_is_stopped_waited_for_and_removed_before_the_new_one_starts() {
    let t = tempfile::tempdir().unwrap();
    let (o, stub) = with_stand_in(t.path(), Manager::Launchd);
    let old = o.service_dir.join("dev.claude-eye.daemon.plist");
    std::fs::create_dir_all(&o.service_dir).unwrap();
    std::fs::write(&old, "old").unwrap();
    test_support::set(&stub, "loaded", "");
    test_support::set(&stub, "unloading", "3");
    let done = install(&o, &Agents::default()).unwrap();
    assert!(!done.failed, "{:?}", done.rows);
    assert!(!old.exists());
    assert!(
        daemon(&done).ends_with("; removed the older dev.claude-eye.daemon.plist")
            || daemon(&done).contains("; removed the older "),
        "{}",
        daemon(&done)
    );
    let calls = asked(&stub, Manager::Launchd);
    let at = |w: &str| calls.iter().position(|c| c == w).unwrap();
    assert!(at("bootout") < at("bootstrap"), "{calls:?}");
    assert_eq!(
        calls.iter().filter(|c| *c == "bootstrap").count(),
        1,
        "no bootstrap came before the old one was gone: {calls:?}"
    );
    // a unit has no older service
    assert!(opts_for(t.path(), Manager::Systemd).old_units().is_empty());
}

#[test]
fn without_permission_to_run_the_manager_the_commands_are_said() {
    let t = tempfile::tempdir().unwrap();
    let (agents, _) = claude(t.path());
    let mut o = opts_for(t.path(), Manager::Systemd);
    o.dry_run = true;
    let rep = install(&o, &agents).unwrap();
    let unit = o.unit().display().to_string();
    assert!(unit.ends_with("agents/agent-eye.service"), "{unit}");
    assert_eq!(
        daemon(&rep),
        format!("would add {unit}, then start the daemon (systemd unit agent-eye.service)")
    );
    let rep = uninstall(&o, &agents).unwrap();
    assert_eq!(
        daemon(&rep),
        "would stop (systemd unit agent-eye.service), systemd unit file not there"
    );
    assert!(!o.service_dir.exists(), "dry runs write nothing");

    // --no-service: what to run by hand, for each manager
    o.dry_run = false;
    let rep = install(&o, &agents).unwrap();
    assert_eq!(
        daemon(&rep),
        format!("added {unit}; not started (--no-service). To start it run `systemctl --user daemon-reload`, then `systemctl --user enable --now agent-eye.service`")
    );
    let rep = install(&o, &agents).unwrap();
    assert!(
        daemon(&rep).starts_with(&format!("{unit} unchanged; not started (--no-service)")),
        "{}",
        daemon(&rep)
    );
    let mut o = opts_for(t.path(), Manager::Launchd);
    o.dry_run = true;
    let rep = uninstall(&o, &agents).unwrap();
    assert_eq!(
        daemon(&rep),
        "would stop (launch agent dev.agent-eye.daemon), launch agent file not there"
    );
    o.dry_run = false;
    let rep = uninstall(&o, &agents).unwrap();
    assert!(
        daemon(&rep)
            .starts_with("not stopped (--no-service). To stop it run `launchctl bootout gui/"),
        "{}",
        daemon(&rep)
    );
    // a service folder that is not the real one is not run either, and the line says why
    o.no_service = false;
    let rep = install(&o, &agents).unwrap();
    assert!(
        daemon(&rep).contains(
            "; not started (the service folder is not the default one). To start it run `launchctl bootstrap gui/"
        ),
        "{}",
        daemon(&rep)
    );
}

#[test]
fn board_on_and_off_start_or_restart_the_daemon_and_say_when_they_cannot() {
    for manager in MANAGERS {
        let t = tempfile::tempdir().unwrap();
        let (o, stub) = with_stand_in(t.path(), manager);
        // no service file for this home: nothing to restart
        let r = restart_daemon(&o);
        assert!(!r.failed);
        assert_eq!(
            daemon(&r),
            format!(
                "not restarted (no {} file for this eye home); restart the daemon to apply",
                manager.what()
            )
        );
        std::fs::create_dir_all(&o.service_dir).unwrap();
        std::fs::write(o.unit(), unit_text(&o, &Agents::default())).unwrap();
        let r = restart_daemon(&o);
        assert!(
            !r.failed && daemon(&r).starts_with("started ("),
            "{manager:?}: {}",
            daemon(&r)
        );
        asked(&stub, manager);
        let r = restart_daemon(&o);
        assert!(
            !r.failed && daemon(&r).starts_with("restarted ("),
            "{manager:?}: {}",
            daemon(&r)
        );
        assert!(!daemon(&r).contains("new binary"), "{}", daemon(&r));
        let want: &[&str] = match manager {
            Manager::Launchd => &["print", "kickstart", "print"],
            Manager::Systemd => &["is-active", "restart", "is-active"],
        };
        assert_eq!(asked(&stub, manager), want);
        match manager {
            Manager::Launchd => test_support::set(&stub, "kickstart_fails", ""),
            Manager::Systemd => test_support::set(&stub, "no_session", ""),
        }
        test_support::set(&stub, "bootstrap_fails", "99");
        let r = restart_daemon(&o);
        assert!(
            r.failed && daemon(&r).starts_with("could not restart ("),
            "{manager:?}: {}",
            daemon(&r)
        );
    }
}

#[test]
fn an_older_launch_agent_is_removed_on_install_and_a_unit_has_none() {
    let t = tempfile::tempdir().unwrap();
    let o = opts_for(t.path(), Manager::Launchd);
    let old = o.service_dir.join("dev.claude-eye.daemon.plist");
    std::fs::create_dir_all(&o.service_dir).unwrap();
    std::fs::write(&old, "old").unwrap();
    let rep = install(&o, &Agents::default()).unwrap();
    assert!(
        daemon(&rep).ends_with("; removed the older dev.claude-eye.daemon.plist")
            || daemon(&rep).contains("; removed the older "),
        "{}",
        daemon(&rep)
    );
    assert!(!old.exists());
    let o = opts_for(t.path(), Manager::Systemd);
    assert!(o.old_units().is_empty());
}

#[test]
fn the_daemon_gets_a_path_that_finds_the_agent_and_eye() {
    let t = tempfile::tempdir().unwrap();
    let o = opts(t.path());
    let (agents, _) = claude(t.path());
    let env = daemon_env(&o, &agents);
    assert_eq!(env[0].0, "PATH");
    let dirs: Vec<&str> = env[0].1.split(':').collect();
    let bin = o.bin_dir.to_string_lossy().into_owned();
    assert!(dirs.contains(&bin.as_str()), "{dirs:?}");
    assert!(
        dirs.contains(&"/usr/bin") && dirs.contains(&"/bin"),
        "{dirs:?}"
    );
    assert_eq!(
        dirs.contains(&"/opt/homebrew/bin"),
        cfg!(target_os = "macos"),
        "Homebrew's folder on a Mac"
    );
    let unique: HashSet<_> = dirs.iter().collect();
    assert_eq!(unique.len(), dirs.len(), "no folder twice");
    // the eye home is named because it is not ~/.agent-eye; Claude Code's folder because it is not ~/.claude
    let keys: Vec<&str> = env.iter().map(|(k, _)| k.as_str()).collect();
    assert!(
        keys.contains(&"EYE_HOME") && keys.contains(&"EYE_CLAUDE_DIR"),
        "{keys:?}"
    );
}
