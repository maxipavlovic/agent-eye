use super::*;
use clap::CommandFactory;

fn parses(args: &[&str]) -> bool {
    Cli::try_parse_from(std::iter::once("eye").chain(args.iter().copied())).is_ok()
}

fn help(name: &str) -> String {
    Cli::command()
        .find_subcommand(name)
        .unwrap()
        .clone()
        .render_long_help()
        .to_string()
}

#[test]
fn the_definition_is_consistent() {
    Cli::command().debug_assert();
}

#[test]
fn install_and_uninstall_each_list_only_their_own_flags() {
    assert!(parses(&["install", "--board", "--dry-run"]));
    assert!(parses(&[
        "uninstall",
        "--purge",
        "--dry-run",
        "--no-service"
    ]));
    assert!(!parses(&["uninstall", "--board"]));
    assert!(!parses(&["install", "--purge"]));
    let (install, uninstall) = (help("install"), help("uninstall"));
    assert!(install.contains("--board") && !install.contains("--purge"));
    assert!(uninstall.contains("--purge") && !uninstall.contains("--board"));
    assert!(!uninstall.contains("(install)"));
}

#[test]
fn the_old_service_flags_still_work_and_are_not_advertised() {
    assert!(parses(&["install", "--no-launchctl"]));
    assert!(parses(&["uninstall", "--launch-agents-dir", "/tmp/x"]));
    assert!(parses(&["board", "on", "--no-launchctl"]));
    assert!(parses(&["board", "off", "--no-launchctl"]));
    assert!(parses(&["restart", "--no-service"]));
    assert!(parses(&[
        "install",
        "--service-dir",
        "/tmp/x",
        "--no-service"
    ]));
    for name in ["install", "uninstall"] {
        let h = help(name);
        assert!(
            h.contains("--no-service") && h.contains("--service-dir"),
            "{h}"
        );
        assert!(
            !h.contains("launchctl --") && !h.contains("--no-launchctl"),
            "{h}"
        );
        assert!(!h.contains("--launch-agents-dir"), "{h}");
    }
}
