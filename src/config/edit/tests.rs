use super::*;

#[test]
fn writing_the_board_with_a_port_keeps_the_rest_and_the_comments() {
    let t = tempfile::tempdir().unwrap();
    let p = t.path().join("config.toml");
    std::fs::write(
        &p,
        "[board]\nenabled = false # mine\nport = 7420\n\n[night]\nenabled = false\n",
    )
    .unwrap();
    write_board(&p, true, Some(7555)).unwrap();
    assert_eq!(
        std::fs::read_to_string(&p).unwrap(),
        "[board]\nenabled = true    # mine\nport = 7555\n\n[night]\nenabled = false\n"
    );
    // no port given: the one in the file stays
    write_board(&p, false, None).unwrap();
    let c = Config::load_or_create(&p).unwrap();
    assert_eq!((c.board.enabled, c.board.port), (false, 7555));
    // a file with no [board] gets the section with both
    let q = t.path().join("fresh.toml");
    std::fs::write(&q, "[night]\nenabled = false\n").unwrap();
    write_board(&q, true, Some(7600)).unwrap();
    let c = Config::load_or_create(&q).unwrap();
    assert_eq!((c.board.enabled, c.board.port), (true, 7600));
}

#[test]
fn set_enabled_key_present() {
    let t = set_board_enabled(&default_toml(), true);
    assert!(t.contains("enabled = true    # the web board is optional: eye board on\n"));
    assert_eq!(t.lines().count(), default_toml().lines().count());
    assert!(Config::parse(&t).unwrap().board.enabled);
    assert_eq!(set_board_enabled(&t, false), default_toml());
}

#[test]
fn the_notify_switch_keeps_comments_and_other_keys() {
    let on = set_remind_notify(&default_toml(), true);
    assert!(on.contains("notify = true    # a desktop notice when"));
    assert_eq!(on.lines().count(), default_toml().lines().count());
    assert!(Config::parse(&on).unwrap().remind.notify);
    assert_eq!(set_remind_notify(&on, false), default_toml());
    let old = "[board]\nport = 7500 # mine\n";
    let t = set_remind_notify(old, true);
    assert_eq!(
        t,
        "[board]\nport = 7500 # mine\n\n[remind]\nnotify = true\n"
    );
}

#[test]
fn a_table_header_is_found_with_spaces_and_a_comment() {
    for header in [
        "  [remind]",
        "[remind]  ",
        "[ remind ]",
        "[remind]  # mine",
        "\t[ remind ] # mine",
    ] {
        let old = format!("[board]\nport = 7500\n\n{header}\nnotify = false\n");
        let t = set_remind_notify(&old, true);
        assert_eq!(t.matches("remind").count(), 1, "{header}: {t}");
        assert!(Config::parse(&t).unwrap().remind.notify, "{header}: {t}");
        assert!(t.contains(header), "the header stays as it was: {t}");
    }
}

#[test]
fn a_header_with_a_comment_gets_a_missing_key_under_it() {
    let t = set_remind_notify("[remind] # mine\n", true);
    assert_eq!(t, "[remind] # mine\nnotify = true\n");
}

#[test]
fn the_agents_are_set_in_the_template_and_in_a_config_without_the_key() {
    let ids = ["claude".to_string(), "codex".to_string()];
    let t = set_agents_enabled(&default_toml(), &ids);
    assert!(t.contains("enabled = [\"claude\", \"codex\"]    # the agents eye follows;"));
    assert_eq!(t.lines().count(), default_toml().lines().count());
    assert_eq!(
        Config::parse(&t).unwrap().enabled_agent_ids(),
        ["claude", "codex"]
    );
    // only that line changes
    let back = set_agents_enabled(&t, &ids[..1]);
    assert!(back.lines().skip(2).eq(default_toml().lines().skip(2)));
    // an old file with an [agents] section and no key, and one with no section
    let t = set_agents_enabled("[agents.claude]\ndir = \"/c\"\n", &ids[1..]);
    assert_eq!(
        t,
        "[agents.claude]\ndir = \"/c\"\n\n[agents]\nenabled = [\"codex\"]\n"
    );
    let t = set_agents_enabled(
        "# mine\n[agents]\n# nothing\n[board]\nport = 1\n",
        &ids[..1],
    );
    assert_eq!(
        t,
        "# mine\n[agents]\nenabled = [\"claude\"]\n# nothing\n[board]\nport = 1\n"
    );
    let c = Config::parse(&t).unwrap();
    assert_eq!(
        (c.enabled_agent_ids(), c.board.port),
        (vec!["claude".to_string()], 1)
    );
    assert!(Config::parse(&set_agents_enabled("", &[]))
        .unwrap()
        .enabled_agent_ids()
        .is_empty());
}

#[test]
fn a_list_written_over_several_lines_is_replaced_whole() {
    let src = "[agents]\nenabled = [\n  \"claude\",  # first\n  \"codex\",\n]  # followed\n\n\
               [board]\nquiet = [\n]\nport = 7500\n";
    let t = set_agents_enabled(src, &["claude".to_string()]);
    assert_eq!(
        t,
        "[agents]\nenabled = [\"claude\"]    # followed\n\n[board]\nquiet = [\n]\nport = 7500\n"
    );
    let t = set_key(src, "[board]", "quiet", "[\"app\"]");
    assert!(
        t.ends_with("[board]\nquiet = [\"app\"]\nport = 7500\n"),
        "{t}"
    );
    let c = Config::parse(&t).unwrap();
    assert_eq!(
        (c.board.quiet, c.board.port),
        (vec!["app".to_string()], 7500)
    );
    // a # or a bracket inside a string is part of the value, not a comment or its end
    let t = set_key(
        "[hide]\ncommands = [\"a#b\", \"]\",\n  \"c\"]  # mine\nmax_prompts = 1\n",
        "[hide]",
        "commands",
        "[\"x\"]",
    );
    assert_eq!(t, "[hide]\ncommands = [\"x\"]    # mine\nmax_prompts = 1\n");
}

#[test]
fn set_enabled_key_missing() {
    let t = set_board_enabled(
        "# top\n[board]\nport = 1  # mine\n[exclude]\npaths = []\n",
        true,
    );
    assert_eq!(
        t,
        "# top\n[board]\nenabled = true\nport = 1  # mine\n[exclude]\npaths = []\n"
    );
}

#[test]
fn set_enabled_section_missing() {
    let t = set_board_enabled("[summary]\nenabled = false\n# end", true);
    assert_eq!(
        t,
        "[summary]\nenabled = false\n# end\n\n[board]\nenabled = true\n"
    );
    let c = Config::parse(&t).unwrap();
    assert!(c.board.enabled && !c.summary.enabled);
    assert_eq!(set_board_enabled("", false), "[board]\nenabled = false\n");
}

#[test]
fn set_enabled_only_touches_the_board_section() {
    let src = "[summary]\nenabled = true\n[board]\n  enabled=false\n[hide]\nenabled = 1\n";
    assert_eq!(
        set_board_enabled(src, true),
        "[summary]\nenabled = true\n[board]\n  enabled = true\n[hide]\nenabled = 1\n"
    );
}

#[test]
fn a_value_is_replaced_to_where_its_brackets_and_strings_end() {
    for (old, new) in [
        ("a = 1", "a = 0\n"),
        ("a = 1  # one", "a = 0    # one\n"),
        ("a = [\"x\", \"y\"]  # two", "a = 0    # two\n"),
        ("a = [\n  \"x\",\n]\nb = 1", "a = 0\nb = 1\n"),
        ("a = [\n]", "a = 0\n"),
        // brackets and # inside strings, and comments between the elements
        ("a = [\"]\", '[#', \"q\\\"]\"]  # c", "a = 0    # c\n"),
        (
            "a = [\n  \"x\", # ]\n  # [\n  \"#]\",\n]  # end\nb = 2",
            "a = 0    # end\nb = 2\n",
        ),
        ("a = {\n  k = 1,\n}\nb = 2", "a = 0\nb = 2\n"),
        // a multi-line string closes on its own line
        ("a = \"\"\"x\n]\n\"\"\"\nb = 1", "a = 0\nb = 1\n"),
    ] {
        assert_eq!(
            set_key(&format!("[t]\n{old}\n"), "[t]", "a", "0"),
            format!("[t]\n{new}"),
            "{old:?}"
        );
    }
}

#[test]
fn a_result_that_does_not_parse_is_refused_and_the_file_stays() {
    let t = tempfile::tempdir().unwrap();
    let p = t.path().join("config.toml");
    std::fs::write(&p, "[remind\nnotify = true\n").unwrap();
    let e = rewrite(&p, |s| s.to_string()).unwrap_err();
    assert!(format!("{e:#}").contains("does not parse"), "{e:#}");
    assert_eq!(
        std::fs::read_to_string(&p).unwrap(),
        "[remind\nnotify = true\n"
    );
}

#[test]
fn a_list_on_several_lines_is_saved_over_like_any_other() {
    // what the board's settings panel and `eye board on`, `eye night on` do to such a file
    let t = tempfile::tempdir().unwrap();
    let p = t.path().join("config.toml");
    std::fs::write(
        &p,
        "[agents]\nenabled = [\n  \"claude\",\n  \"codex\",\n]\n\n[board]\nquiet = [\n]\n",
    )
    .unwrap();
    crate::config::write_keys(
        &p,
        &[
            ("[board]", "quiet", "[\"app\"]".to_string()),
            ("[agents]", "enabled", "[\"claude\"]".to_string()),
        ],
    )
    .unwrap();
    crate::config::write_board_enabled(&p, true).unwrap();
    let c = Config::parse(&std::fs::read_to_string(&p).unwrap()).unwrap();
    assert_eq!(c.board.quiet, ["app"]);
    assert_eq!(c.enabled_agent_ids(), ["claude"]);
    assert!(c.board.enabled);
}

#[test]
fn a_missing_file_starts_from_the_defaults() {
    let t = tempfile::tempdir().unwrap();
    let p = t.path().join("home").join("config.toml");
    rewrite(&p, |s| s.replace("notify = false", "notify = true")).unwrap();
    assert!(
        Config::parse(&std::fs::read_to_string(&p).unwrap())
            .unwrap()
            .remind
            .notify
    );
}

#[test]
fn writers_at_the_same_moment_keep_every_change() {
    let t = tempfile::tempdir().unwrap();
    let p = t.path().join("config.toml");
    std::fs::write(&p, "[board]\nport = 7500\n").unwrap();
    let hands: Vec<_> = (0..8)
        .map(|i| {
            let p = p.clone();
            std::thread::spawn(move || {
                rewrite(&p, |s| format!("{s}# {i}\n")).unwrap();
            })
        })
        .collect();
    for h in hands {
        h.join().unwrap();
    }
    let text = std::fs::read_to_string(&p).unwrap();
    for i in 0..8 {
        assert!(text.contains(&format!("# {i}\n")), "{text}");
    }
}

#[test]
fn a_held_lock_makes_the_writer_give_up() {
    let t = tempfile::tempdir().unwrap();
    let p = t.path().join("config.toml");
    let held = std::fs::File::create(t.path().join("config.lock")).unwrap();
    // SAFETY: flock on a file descriptor we own.
    assert_eq!(unsafe { libc::flock(held.as_raw_fd(), libc::LOCK_EX) }, 0);
    let e = rewrite_within(&p, Duration::from_millis(200), |s| s.to_string()).unwrap_err();
    assert!(format!("{e:#}").contains("another eye"), "{e:#}");
}

#[test]
fn a_writer_that_gives_up_leaves_the_file_as_it_was() {
    let t = tempfile::tempdir().unwrap();
    let p = t.path().join("config.toml");
    std::fs::write(&p, "[board]\nport = 7500\n").unwrap();
    let held = std::fs::File::create(t.path().join("config.lock")).unwrap();
    // SAFETY: flock on a file descriptor we own.
    assert_eq!(unsafe { libc::flock(held.as_raw_fd(), libc::LOCK_EX) }, 0);
    let edit = |s: &str| s.replace("7500", "7600");
    assert!(rewrite_within(&p, Duration::from_millis(100), edit).is_err());
    assert_eq!(
        std::fs::read_to_string(&p).unwrap(),
        "[board]\nport = 7500\n"
    );
    // and once the lock is let go, the same edit goes through
    drop(held);
    rewrite_within(&p, Duration::from_millis(100), edit).unwrap();
    assert_eq!(
        std::fs::read_to_string(&p).unwrap(),
        "[board]\nport = 7600\n"
    );
}

// What a save writes. These pin the files eye wrote before the editing moved to `toml_edit`:
// each expected text is the old text with the one wanted change, built without the editor.

/// `default_toml()` with `from` replaced by `to`, which must be in it exactly once.
fn template_with(from: &str, to: &str) -> String {
    let t = default_toml();
    assert_eq!(t.matches(from).count(), 1, "{from}");
    t.replace(from, to)
}

#[test]
fn a_save_changes_only_the_line_of_its_key_and_keeps_its_comment() {
    let on = "enabled = true    # the web board is optional: eye board on\n";
    let port = "port = 7555\n";
    for (header, key, value, from, to) in [
        (
            "[board]",
            "enabled",
            "true",
            "enabled = false    # the web board is optional: eye board on\n",
            on,
        ),
        ("[board]", "port", "7555", "port = 7420\n", port),
        (
            "[board]",
            "quiet",
            "[\"app\", \"headless\"]",
            "quiet = []         # sessions a program",
            "quiet = [\"app\", \"headless\"]    # sessions a program",
        ),
        (
            "[agents]",
            "enabled",
            "[\"claude\", \"codex\"]",
            "enabled = [\"claude\"]  # the agents",
            "enabled = [\"claude\", \"codex\"]    # the agents",
        ),
        (
            "[night]",
            "window",
            "\"02:00-06:00\"",
            "window = \"01:00-07:00\" # local",
            "window = \"02:00-06:00\"    # local",
        ),
        (
            "[summary]",
            "model",
            "\"gpt-5.1\"",
            "model = \"\"         # the model",
            "model = \"gpt-5.1\"    # the model",
        ),
        (
            "[summary]",
            "concurrency",
            "4",
            "concurrency = 2\n",
            "concurrency = 4\n",
        ),
        (
            "[exclude]",
            "paths",
            "[\"/a b\", \"/c\"]",
            "paths = []         # folders",
            "paths = [\"/a b\", \"/c\"]    # folders",
        ),
    ] {
        let done = set_key(&default_toml(), header, key, value);
        assert_eq!(done, template_with(from, to), "{header} {key}");
        assert!(Config::parse(&done).is_ok(), "{header} {key}");
    }
}

#[test]
fn a_key_the_template_only_shows_in_a_comment_goes_first_under_its_header() {
    let t = set_key(&default_toml(), "[clock]", "llm", "false");
    assert_eq!(t, template_with("[clock]\n", "[clock]\nllm = false\n"));
    let t = set_key(&default_toml(), "[night]", "isolation", "\"copy\"");
    assert_eq!(
        t,
        template_with("[night]\n", "[night]\nisolation = \"copy\"\n")
    );
}

#[test]
fn a_new_key_goes_right_under_its_header_above_comments_and_keys() {
    let t = set_key(
        "[night]\n# when\nwindow = \"01:00-07:00\"\n\n[board]\nport = 1\n",
        "[night]",
        "parallel",
        "3",
    );
    assert_eq!(
        t,
        "[night]\nparallel = 3\n# when\nwindow = \"01:00-07:00\"\n\n[board]\nport = 1\n"
    );
    // the same key in the next table is not the one set
    let t = set_key(
        "[board]\nport = 1\n[hide]\nenabled = 1\n",
        "[board]",
        "enabled",
        "true",
    );
    assert_eq!(
        t,
        "[board]\nenabled = true\nport = 1\n[hide]\nenabled = 1\n"
    );
}

#[test]
fn a_missing_table_is_added_at_the_end_after_one_blank_line() {
    for (before, after) in [
        // the last line is a key, a comment, a blank line, spaces, or there is nothing at all
        ("[a]\nx = 1\n", "[a]\nx = 1\n\n[board]\nport = 9\n"),
        (
            "[a]\nx = 1\n# end\n",
            "[a]\nx = 1\n# end\n\n[board]\nport = 9\n",
        ),
        ("[a]\nx = 1\n\n", "[a]\nx = 1\n\n[board]\nport = 9\n"),
        ("[a]\nx = 1\n\n\n", "[a]\nx = 1\n\n\n[board]\nport = 9\n"),
        ("[a]\nx = 1\n  \n", "[a]\nx = 1\n  \n[board]\nport = 9\n"),
        ("[a]\nx = 1", "[a]\nx = 1\n\n[board]\nport = 9\n"),
        (
            "# only a comment\n",
            "# only a comment\n\n[board]\nport = 9\n",
        ),
        ("\n", "\n[board]\nport = 9\n"),
        ("", "[board]\nport = 9\n"),
    ] {
        assert_eq!(set_key(before, "[board]", "port", "9"), after, "{before:?}");
    }
}

#[test]
fn a_file_is_saved_with_plain_line_endings_and_a_final_newline() {
    assert_eq!(
        set_key(
            "[board]\r\nenabled = false # mine\r\nport = 1\r\n",
            "[board]",
            "enabled",
            "true"
        ),
        "[board]\nenabled = true    # mine\nport = 1\n"
    );
    assert_eq!(
        set_key("[board]\nport = 1", "[board]", "port", "2"),
        "[board]\nport = 2\n"
    );
}

#[test]
fn a_key_is_replaced_whatever_its_spacing_and_the_comment_gets_four_spaces() {
    for (old, new) in [
        ("port=1", "port = 7"),
        ("port =1", "port = 7"),
        ("port   =   1", "port = 7"),
        ("  port = 1", "  port = 7"),
        ("\tport = 1", "\tport = 7"),
        ("port = 1   ", "port = 7"),
        ("port = 1# tight", "port = 7    # tight"),
        ("port = 1 # one", "port = 7    # one"),
        ("port = 1\t\t# tabs  ", "port = 7    # tabs  "),
        ("port = 1  #", "port = 7    #"),
    ] {
        assert_eq!(
            set_key(
                &format!("[board]\n{old}\nquiet = []\n"),
                "[board]",
                "port",
                "7"
            ),
            format!("[board]\n{new}\nquiet = []\n"),
            "{old:?}"
        );
    }
}

#[test]
fn strings_with_brackets_hashes_and_quotes_survive_a_save_of_the_key_beside_them() {
    let busy = "[hide]\ncommands = [\"a#b\", '[x', \"q\\\"]\"]  # keep # this\n\
                note = 'it is # not a comment'\n\
                text = \"\"\"\nline ] # one\n\"\"\"\n\
                lit = '''\na [hide] # inside\n'''\n\
                max_prompts = 1\n";
    let t = set_key(busy, "[hide]", "max_prompts", "5");
    assert_eq!(t, busy.replace("max_prompts = 1", "max_prompts = 5"));
    // and a value that is such a string is replaced whole, to its last line
    let t = set_key(busy, "[hide]", "text", "\"x\"");
    assert_eq!(
        t,
        "[hide]\ncommands = [\"a#b\", '[x', \"q\\\"]\"]  # keep # this\n\
         note = 'it is # not a comment'\n\
         text = \"x\"\n\
         lit = '''\na [hide] # inside\n'''\n\
         max_prompts = 1\n"
    );
    let t = set_key(busy, "[hide]", "lit", "true");
    assert!(
        t.contains("text = \"\"\"\nline ] # one\n\"\"\"\nlit = true\nmax_prompts = 1\n"),
        "{t}"
    );
}

#[test]
fn a_list_on_several_lines_with_comments_inside_is_replaced_to_its_closing_bracket() {
    let src = "[agents]\nenabled = [  # open\n  \"claude\",  # a ]\n  # \"codex\",\n  \"agy\",\n  ]   # shut\n\n[board]\nport = 1\n";
    assert_eq!(
        set_key(src, "[agents]", "enabled", "[\"codex\"]"),
        "[agents]\nenabled = [\"codex\"]    # shut\n\n[board]\nport = 1\n"
    );
    // a value that never closes is not TOML, and text that is not TOML is not edited
    assert_eq!(
        set_key("[a]\nx = [\n  1,\n", "[a]", "x", "2"),
        "[a]\nx = [\n  1,\n"
    );
    // an inline table over several lines
    assert_eq!(
        set_key("[a]\nx = {\n  k = 1,\n}\ny = 2\n", "[a]", "x", "3"),
        "[a]\nx = 3\ny = 2\n"
    );
    // a closing bracket on a line of its own, then the next key
    assert_eq!(
        set_key("[a]\nx = [\n]\nb = 1\n", "[a]", "x", "[1]"),
        "[a]\nx = [1]\nb = 1\n"
    );
}

#[test]
fn a_table_that_is_only_a_prefix_of_other_tables_gets_its_own_header_at_the_end() {
    let t = set_key(
        "[agents.claude]\ndir = \"/c\"\n",
        "[agents]",
        "enabled",
        "[\"codex\"]",
    );
    assert_eq!(
        t,
        "[agents.claude]\ndir = \"/c\"\n\n[agents]\nenabled = [\"codex\"]\n"
    );
    // and it is the table of that name from then on
    let t = set_key(&t, "[agents]", "enabled", "[\"claude\"]");
    assert_eq!(
        t,
        "[agents.claude]\ndir = \"/c\"\n\n[agents]\nenabled = [\"claude\"]\n"
    );
    assert_eq!(
        Config::parse(&t).unwrap().agents.each["claude"]
            .dir
            .as_deref(),
        Some("/c")
    );
}

#[test]
fn a_key_is_set_in_the_table_of_its_name_and_in_no_other() {
    let src =
        "[board]\nenabled = false\n[agents]\nenabled = [\"claude\"]\n[night]\nenabled = false\n";
    assert_eq!(
        set_key(src, "[night]", "enabled", "true"),
        "[board]\nenabled = false\n[agents]\nenabled = [\"claude\"]\n[night]\nenabled = true\n"
    );
    assert_eq!(
        set_key(src, "[agents]", "enabled", "[]"),
        "[board]\nenabled = false\n[agents]\nenabled = []\n[night]\nenabled = false\n"
    );
}

#[test]
fn several_keys_saved_together_land_as_they_would_one_by_one() {
    let t = tempfile::tempdir().unwrap();
    let p = t.path().join("config.toml");
    std::fs::write(&p, default_toml()).unwrap();
    write_keys(
        &p,
        &[
            ("[night]", "parallel", "4".to_string()),
            ("[night]", "isolation", "\"copy\"".to_string()),
            ("[board]", "quiet", "[\"app\"]".to_string()),
            ("[summary]", "enabled", "false".to_string()),
        ],
    )
    .unwrap();
    let want = {
        let t = set_key(&default_toml(), "[night]", "parallel", "4");
        let t = set_key(&t, "[night]", "isolation", "\"copy\"");
        let t = set_key(&t, "[board]", "quiet", "[\"app\"]");
        set_key(&t, "[summary]", "enabled", "false")
    };
    let got = std::fs::read_to_string(&p).unwrap();
    assert_eq!(got, want);
    assert!(
        got.contains("[night]\nisolation = \"copy\"\nenabled = false"),
        "{got}"
    );
    assert!(
        got.contains("parallel = 4    # runs going at once"),
        "{got}"
    );
}

#[test]
fn a_file_that_does_not_parse_is_refused_and_stays_as_it_was() {
    let t = tempfile::tempdir().unwrap();
    let p = t.path().join("config.toml");
    std::fs::write(&p, "[board\nenabled = false\n").unwrap();
    let e = write_board_enabled(&p, true).unwrap_err();
    assert!(format!("{e:#}").contains("does not parse"), "{e:#}");
    assert_eq!(
        std::fs::read_to_string(&p).unwrap(),
        "[board\nenabled = false\n"
    );
}

#[test]
fn a_value_that_never_closes_is_left_alone_and_the_save_is_refused() {
    // 0.5.0 took such a value to run to the last line and saved `a = 0` over it; now the file is not TOML
    let text = "[t]\na = [\n  \"x\"\n";
    assert_eq!(set_key(text, "[t]", "a", "0"), text);
    let t = tempfile::tempdir().unwrap();
    let p = t.path().join("config.toml");
    std::fs::write(&p, text).unwrap();
    let e = write_keys(&p, &[("[t]", "a", "0".to_string())]).unwrap_err();
    assert!(format!("{e:#}").contains("does not parse"), "{e:#}");
    assert_eq!(std::fs::read_to_string(&p).unwrap(), text);
}

#[test]
fn a_value_that_is_not_toml_is_refused_and_the_file_stays_as_it_was() {
    let t = tempfile::tempdir().unwrap();
    let p = t.path().join("config.toml");
    std::fs::write(&p, "[board]\nport = 1\n").unwrap();
    let e = write_keys(&p, &[("[board]", "port", "seven".to_string())]).unwrap_err();
    assert!(format!("{e:#}").contains("does not parse"), "{e:#}");
    assert_eq!(std::fs::read_to_string(&p).unwrap(), "[board]\nport = 1\n");
}
