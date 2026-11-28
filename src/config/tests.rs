use super::*;

#[test]
fn board_is_off_by_default() {
    assert!(!Config::default().board.enabled);
    assert!(!Config::parse(&default_toml()).unwrap().board.enabled);
    assert!(
        Config::parse("[board]\nenabled=true")
            .unwrap()
            .board
            .enabled
    );
}

#[test]
fn desktop_notices_are_off_unless_the_config_says_on() {
    assert!(!Config::default().remind.notify);
    assert!(!Config::parse(&default_toml()).unwrap().remind.notify);
    assert!(!Config::parse("[board]\nport = 7500").unwrap().remind.notify);
    assert!(
        Config::parse("[remind]\nnotify = true")
            .unwrap()
            .remind
            .notify
    );
}

#[test]
fn done_days_defaults_to_seven() {
    assert_eq!(Config::default().board.done_days, 7);
    assert_eq!(Config::parse(&default_toml()).unwrap().board.done_days, 7);
    assert_eq!(
        Config::parse("[board]\ndone_days = 0")
            .unwrap()
            .board
            .done_days,
        0
    );
}

#[test]
fn the_user_name_is_rewritten_to_you() {
    let u = Config::parse("[user]\nname = \"Sam\"").unwrap().user;
    assert_eq!(u.as_you("Sam: review the PR"), "You: review the PR");
    assert_eq!(u.as_you("sam:review"), "You: review");
    assert_eq!(u.as_you("Samantha: review"), "Samantha: review");
    assert_eq!(u.as_you("Claude: fix it"), "Claude: fix it");
    assert_eq!(u.as_you("You: already"), "You: already");
    assert_eq!(u.without_you("Sam: review"), "review");
    assert_eq!(u.without_you("You: review"), "review");
    assert_eq!(u.without_you("Claude: fix"), "Claude: fix");
    // no name configured: nothing changes
    let none = Config::default().user;
    assert_eq!(none.as_you("Sam: review"), "Sam: review");
    assert_eq!(none.without_you("You: x"), "x");
    assert!(Config::parse(&default_toml()).unwrap().user.name.is_empty());
}

#[test]
fn agents_default_to_claude_and_read_the_config() {
    let c = Config::default();
    assert_eq!(c.enabled_agent_ids(), ["claude"]);
    assert_eq!(
        Config::parse(&default_toml()).unwrap().enabled_agent_ids(),
        ["claude"]
    );
    let c = Config::parse(
        "[agents]\nenabled = [\"fake\", \"claude\"]\n[agents.claude]\ndir = \"~/c\"\n[agents.fake]\ndir = \"/f\"",
    )
    .unwrap();
    assert_eq!(c.enabled_agent_ids(), ["fake", "claude"]);
    assert_eq!(c.agent_cfg("fake").dir.as_deref(), Some("/f"));
    assert_eq!(c.agent_cfg("claude").dir.as_deref(), Some("~/c"));
    assert!(c.agent_cfg("other").dir.is_none());
    // an empty list turns every agent off
    let off = Config::parse("[agents]\nenabled = []").unwrap();
    assert!(off.enabled_agent_ids().is_empty());
    // a table without `enabled` keeps the default list
    let only_dir = Config::parse("[agents.claude]\ndir = \"/x\"").unwrap();
    assert_eq!(only_dir.enabled_agent_ids(), ["claude"]);
    assert_eq!(Config::default().summary.agent, "");
}

#[test]
fn tilde_expands_to_home() {
    let home = std::env::var("HOME").unwrap();
    assert_eq!(expand_tilde("~/c"), PathBuf::from(&home).join("c"));
    assert_eq!(expand_tilde("~"), PathBuf::from(&home));
    assert_eq!(expand_tilde("/a/~b"), PathBuf::from("/a/~b"));
}

#[test]
fn an_excluded_folder_covers_whole_names_only() {
    let c = Config::parse("[exclude]\npaths=[\"/a/b\", \"/c/d/\"]").unwrap();
    for covered in ["/a/b", "/a/b/", "/a/b/src", "/c/d", "/c/d/e"] {
        assert!(c.is_excluded(covered), "{covered}");
    }
    for not in ["/a/bc", "/a/bc/x", "/a", "/c/dd", "/c/dd/e"] {
        assert!(!c.is_excluded(not), "{not}");
    }
}

#[test]
fn defaults_parse() {
    let c = Config::parse(&default_toml()).unwrap();
    assert_eq!(c.board.port, 7420);
    assert_eq!(c.summary.model, "", "the agent's own default");
    assert!(!c.is_excluded("/x"));
    let c = Config::parse("[exclude]\npaths=[\"/x\"]").unwrap();
    assert!(c.is_excluded("/x/y"));
    // temp folders are left out unless `temp = false`
    let tmp = std::env::temp_dir().join("eye-x");
    for p in [
        "/tmp/x",
        "/private/tmp/claude-501/p/s/scratchpad",
        tmp.to_str().unwrap(),
    ] {
        assert!(c.is_excluded(p), "{p}");
    }
    assert!(!c.is_excluded("/tmpfoo/x") && !c.is_excluded("/Users/me/code/x"));
    let c = Config::parse("[exclude]\ntemp = false").unwrap();
    assert!(!c.is_excluded("/tmp/x") && !c.is_excluded(tmp.to_str().unwrap()));
    assert!(c.summary.enabled);
    assert!(c.hide.trivial);
    assert_eq!(c.hide.max_reply_chars, 200);
    assert!(c.hide.commands.contains(&"cd".to_string()));
    let d = Config::default();
    assert_eq!(d.hide.commands, c.hide.commands);
    let c = Config::parse("[hide]\ntrivial=false").unwrap();
    assert!(!c.hide.trivial && c.hide.max_prompts == 1);
}

#[test]
fn a_newer_config_loads_and_what_is_unknown_is_listed() {
    let t = format!(
        "{}\n[future]\nx = 1\n[night]\nnew_key = true\n[agents]\nnew_scalar = 3\n",
        "[board]\nport = 7500"
    );
    let (c, unknown) = Config::parse_noting(&t).unwrap();
    assert_eq!(c.board.port, 7500);
    assert_eq!(
        unknown,
        vec!["[future]", "agents.new_scalar", "night.new_key"]
    );
    // text that is not TOML is still refused
    assert!(Config::parse("[board\nport =").is_err());
}

#[test]
fn every_key_the_config_doc_names_is_known() {
    // docs/config.md lists each section as "## `[name]`" and each key as a "| `key` |" row
    let doc = include_str!("../../docs/config.md");
    let mut section = String::new();
    let mut missing = vec![];
    for line in doc.lines() {
        if let Some(name) = line
            .strip_prefix("## `[")
            .and_then(|l| l.strip_suffix("]`"))
        {
            section = name.to_string();
        } else if let Some(key) = line
            .strip_prefix("| `")
            .and_then(|l| l.split_once('`'))
            .map(|(k, _)| k)
        {
            if section.is_empty() || OPEN_SECTIONS.contains(&section.as_str()) {
                continue;
            }
            let known = KNOWN
                .iter()
                .find(|(n, _)| *n == section)
                .is_some_and(|(_, keys)| keys.contains(&key));
            if !known {
                missing.push(format!("{section}.{key}"));
            }
        }
    }
    assert!(missing.is_empty(), "documented but unknown: {missing:?}");
}

#[test]
fn the_default_file_has_no_unknown_names() {
    let (_, unknown) = Config::parse_noting(&default_toml()).unwrap();
    assert!(unknown.is_empty(), "{unknown:?}");
    // every key of the default file is listed, so a new key is not reported as unknown
    let t: toml::Table = default_toml().parse().unwrap();
    for (sec, v) in &t {
        if OPEN_SECTIONS.contains(&sec.as_str()) {
            continue;
        }
        let keys = KNOWN.iter().find(|(n, _)| n == sec).unwrap().1;
        for k in v.as_table().unwrap().keys() {
            assert!(keys.contains(&k.as_str()), "{sec}.{k}");
        }
    }
}

#[test]
fn a_missing_config_that_cannot_be_written_is_the_defaults_for_a_command_that_reads() {
    if crate::locked::as_root() {
        return;
    }
    let tmp = tempfile::tempdir().unwrap();
    let p = tmp.path().join("config.toml");
    let _locked = crate::locked::Locked::new(tmp.path());
    assert!(Config::load_or_create(&p).is_err());
    let cfg = Config::load_reading(&p).unwrap();
    assert_eq!(cfg.board.port, Config::default().board.port);
    assert_eq!(cfg.night_dir, Some(tmp.path().join("night")));
    assert!(!p.exists());
}

#[test]
fn load_or_create_warns_and_goes_on_with_a_future_section() {
    let tmp = tempfile::tempdir().unwrap();
    let p = tmp.path().join("config.toml");
    std::fs::write(&p, "[future]\nx = 1\n[board]\nport = 7501\n").unwrap();
    assert_eq!(Config::load_or_create(&p).unwrap().board.port, 7501);
    std::fs::write(&p, "this is = not [toml").unwrap();
    assert!(Config::load_or_create(&p).is_err());
}
