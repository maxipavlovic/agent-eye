use super::*;
use crate::decisions::pass::Take;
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

/// What `--read` came out as, for `eye decisions <args>`; the error text when it was refused.
fn read_of(args: &[&str]) -> Result<Option<Take>, String> {
    let all: Vec<&str> = ["eye", "decisions"]
        .into_iter()
        .chain(args.iter().copied())
        .collect();
    match Cli::try_parse_from(all) {
        Ok(Cli {
            cmd: Some(Cmd::Decisions { read, .. }),
            ..
        }) => Ok(read),
        Ok(_) => unreachable!("decisions parses as decisions"),
        Err(e) => Err(e.to_string()),
    }
}

#[test]
fn read_alone_reads_what_it_always_read_and_takes_a_number_or_all() {
    assert_eq!(read_of(&[]), Ok(None));
    assert_eq!(
        read_of(&["--read"]),
        Ok(Some(Take::First(crate::decisions::pass::NIGHTLY_SESSIONS)))
    );
    assert_eq!(read_of(&["--read", "200"]), Ok(Some(Take::First(200))));
    assert_eq!(read_of(&["--read=1"]), Ok(Some(Take::First(1))));
    assert_eq!(read_of(&["--read", "all"]), Ok(Some(Take::All)));
}

#[test]
fn read_refuses_a_number_under_one_and_anything_that_is_not_a_number_with_the_reason() {
    for (given, reason) in [
        ("0", "0 reads nothing: use a number from 1, or all"),
        ("-3", "-3 reads nothing: use a number from 1, or all"),
        ("many", "not a number from 1, or all"),
        ("1.5", "not a number from 1, or all"),
    ] {
        let e = read_of(&["--read", given]).unwrap_err();
        assert!(e.contains(reason), "{given}: {e}");
    }
}

#[test]
fn read_still_takes_no_other_option_and_says_what_it_takes_in_its_help() {
    for other in [
        &["--json"][..],
        &["--open"],
        &["--project", "x"],
        &["--limit", "5"],
    ] {
        let args: Vec<&str> = ["--read"].iter().chain(other).copied().collect();
        assert!(read_of(&args).is_err(), "{other:?}");
    }
    assert!(read_of(&["--read", "5", "words"]).is_err());
    let h = help("decisions");
    assert!(
        h.contains("--read [<N|all>]") && h.contains("4 at a time"),
        "{h}"
    );
}

#[test]
fn decisions_everywhere_is_its_own_flag_that_a_project_or_a_read_does_not_mix_with() {
    assert!(parses(&["decisions", "--everywhere"]));
    assert!(parses(&["decisions", "--everywhere", "--open", "--json"]));
    assert!(parses(&["decisions", "login", "--everywhere"]));
    assert!(!parses(&["decisions", "--everywhere", "--project", "web"]));
    assert!(!parses(&["decisions", "--everywhere", "--read"]));
    // `--all` keeps its meaning: archived and hidden sessions too
    assert!(parses(&["decisions", "--all"]));
    let h = help("decisions");
    assert!(h.contains("--everywhere") && h.contains("--all"), "{h}");
}
