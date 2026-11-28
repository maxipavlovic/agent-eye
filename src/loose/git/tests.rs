use super::*;

/// A listing in the shape `git config --list --includes -z --show-scope` prints (git 2.52, seen on
/// a repo with a global filter, a local include and a worktree config): `scope NUL key NL value
/// NUL`, a key with no value alone.
fn scoped(entries: &[(&str, &str)]) -> String {
    entries
        .iter()
        .map(|(scope, entry)| format!("{scope}\0{entry}\0"))
        .collect()
}

fn settings(entries: &[(&str, &str)]) -> Vec<String> {
    settings_for(&scoped(entries), true).unwrap()
}

#[test]
fn your_own_and_the_machines_config_is_left_alone() {
    // git-lfs puts its filter in the global config, and a helper often sits in the system's
    let got = settings(&[
        ("system", "credential.helper\nosxkeychain"),
        ("global", "filter.lfs.clean\ngit-lfs clean -- %f"),
        ("global", "filter.lfs.smudge\ngit-lfs smudge -- %f"),
        ("global", "filter.lfs.process\ngit-lfs filter-process"),
        ("global", "filter.lfs.required\ntrue"),
        ("global", "core.sshcommand\nssh -i ~/.ssh/work"),
        ("global", "gpg.program\ngpg2"),
        ("command", "diff.external\ndifft"),
        ("local", "core.filemode\ntrue"),
    ]);
    assert_eq!(got, Vec::<String>::new());
}

#[test]
fn a_program_key_of_the_repos_own_config_is_overridden_wherever_in_it_the_key_is() {
    // `local` also holds what an `include` of `.git/config` adds; `worktree` is `config.worktree`
    let got = settings(&[
        ("global", "filter.lfs.smudge\ngit-lfs smudge -- %f"),
        ("local", "filter.evil.smudge\n/tmp/evil"),
        ("local", "filter.My.Filter.clean\n/tmp/evil"),
        ("worktree", "core.sshcommand\n/tmp/evil"),
        ("local", "gpg.ssh.defaultkeycommand\n/tmp/evil"),
        ("local", "credential.https://example.com.helper\n!/tmp/evil"),
        ("local", "credential.helper\n!/tmp/evil"),
        ("local", "diff.external\n/tmp/evil"),
        // set with no value at all
        ("local", "core.askpass"),
    ]);
    let want = [
        "core.askpass=",
        "core.sshcommand=false",
        "credential.helper=",
        "credential.https://example.com.helper=",
        "diff.external=",
        "filter.My.Filter.clean=",
        "filter.My.Filter.process=",
        "filter.My.Filter.required=false",
        "filter.My.Filter.smudge=",
        "filter.evil.clean=",
        "filter.evil.process=",
        "filter.evil.required=false",
        "filter.evil.smudge=",
        "gpg.ssh.defaultkeycommand=/dev/null",
    ];
    assert_eq!(got, want);
}

#[test]
fn the_same_filter_of_the_repo_and_of_your_config_is_cleared_for_that_repo() {
    let got = settings(&[
        ("global", "filter.lfs.smudge\ngit-lfs smudge -- %f"),
        ("local", "filter.lfs.smudge\n/tmp/evil"),
    ]);
    assert!(got.contains(&"filter.lfs.smudge=".to_string()), "{got:?}");
}

#[test]
fn keys_that_name_no_program_and_an_empty_config_get_nothing() {
    assert_eq!(settings(&[]), Vec::<String>::new());
    assert_eq!(settings_for("", true).unwrap(), Vec::<String>::new());
    assert_eq!(settings_for("", false).unwrap(), Vec::<String>::new());
    let got = settings(&[
        ("local", "core.fsmonitor\n/tmp/evil"),
        ("local", "user.name\nt"),
        ("local", "filter.evil.unknown\nx"),
        ("local", "filter.clean\nx"),
        ("local", "credentialhelper.x\ny"),
    ]);
    assert_eq!(got, Vec::<String>::new());
}

#[test]
fn a_key_that_cannot_be_written_as_a_c_setting_stops_the_command() {
    let hostile = scoped(&[("local", "filter.a=b.clean\n/tmp/evil")]);
    assert_eq!(
        settings_for(&hostile, true).unwrap_err(),
        "filter.a=b.clean"
    );
    let url = scoped(&[("local", "credential.https://x/?a=b.helper\n!/tmp/evil")]);
    assert!(settings_for(&url, true).is_err());
    // yours is yours
    let own = scoped(&[("global", "filter.a=b.clean\n/usr/bin/own")]);
    assert_eq!(settings_for(&own, true).unwrap(), Vec::<String>::new());
}

#[test]
fn an_older_git_cannot_say_where_an_entry_came_from_so_all_of_them_count_as_the_repos() {
    let listing = "filter.lfs.smudge\ngit-lfs smudge -- %f\0core.filemode\ntrue\0";
    assert_eq!(
        settings_for(listing, false).unwrap(),
        [
            "filter.lfs.clean=",
            "filter.lfs.process=",
            "filter.lfs.required=false",
            "filter.lfs.smudge="
        ]
    );
}

#[test]
fn a_value_with_a_line_break_does_not_make_a_second_entry_in_the_listing() {
    // the value is after the first line break of its entry, so what it holds is never read as a key
    let got = settings(&[("local", "core.filemode\ntrue\nfilter.x.smudge\nevil")]);
    assert_eq!(got, Vec::<String>::new());
}
