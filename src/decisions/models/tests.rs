use super::*;
use crate::agents::{
    Delta, Detection, Invocation, Listing, ParseOpts, StartPlan, StartRequest, TailItem, Transcript,
};
use crate::conversation::Message;
use std::path::Path;
use std::sync::Arc;

fn cfg(t: &str) -> Config {
    Config::parse(t).unwrap()
}

/// Every adapter eye has, on a Codex folder that holds the cache of a real Codex (`dir`), and an
/// OpenCode that is not there, so no program is run.
fn all(dir: &Path) -> Agents {
    std::env::set_var("EYE_OPENCODE_BIN", "/nonexistent/eye-test-agent");
    let mut c = Config::default();
    c.override_agent_dir("codex", dir.to_path_buf());
    c.agents.enabled = Some(vec![
        "claude".into(),
        "codex".into(),
        "agy".into(),
        "opencode".into(),
    ]);
    agents::enabled(&c)
}

fn codex_home(cache: bool) -> tempfile::TempDir {
    let t = tempfile::tempdir().unwrap();
    if cache {
        std::fs::write(
            t.path().join("models_cache.json"),
            include_str!("../../../tests/fixtures/codex-models-cache.json"),
        )
        .unwrap();
    }
    t
}

fn covered(agents: &Agents, agent: &str, model: &str) -> (bool, bool, String) {
    let a = agents.get(agent).unwrap();
    let c = covers(a.as_ref(), model);
    (c.usable, c.decisions, c.line)
}

#[test]
fn the_pairs_that_passed_are_sonnet_and_terra_at_medium_effort_and_no_others() {
    let list: Vec<_> = PASSED
        .iter()
        .map(|p| (p.agent, p.model, p.effort))
        .collect();
    assert_eq!(
        list,
        [
            ("claude", "sonnet", Effort::Medium),
            ("codex", "gpt-5.6-terra", Effort::Medium),
        ]
    );
    for (agent, model) in [
        ("claude", "haiku"),
        ("claude", "opus"),
        ("codex", "gpt-6-luna"),
        ("codex", "sonnet"),
    ] {
        assert!(passed(agent, model).is_none(), "{agent} {model}");
    }
}

#[test]
fn each_pair_says_what_it_covers() {
    let home = codex_home(true);
    let a = all(home.path());
    let only = |why: &str| (true, false, format!("summaries only: {why}"));
    assert_eq!(
        covered(&a, "claude", "sonnet"),
        (true, true, "summaries and decisions".into())
    );
    assert_eq!(
        covered(&a, "codex", "gpt-5.6-terra"),
        (true, true, "summaries and decisions".into())
    );
    // checked and too weak
    assert_eq!(
        covered(&a, "claude", "haiku"),
        only("decisions need a stronger model")
    );
    assert_eq!(
        covered(&a, "codex", "gpt-6-luna"),
        only("decisions need a stronger model")
    );
    // not checked
    assert_eq!(
        covered(&a, "claude", "opus"),
        only("decisions not checked with this model yet")
    );
    assert_eq!(
        covered(&a, "codex", "gpt-5.6-luna"),
        only("decisions not checked with this model yet")
    );
    assert_eq!(
        covered(&a, "opencode", "free"),
        only("decisions not checked with this model yet")
    );
    // an agent whose locked-down run has not been checked writes summaries only, whatever the model
    assert_eq!(
        covered(&a, "agy", "gemini-3.8-flash-low"),
        only("Antigravity CLI's locked-down run has not been checked for reading sessions")
    );
}

/// An agent that is not one of the four, so nothing says it may write summaries.
#[derive(Debug)]
struct Stranger;

impl Agent for Stranger {
    fn id(&self) -> &'static str {
        "stranger"
    }
    fn name(&self) -> &'static str {
        "Stranger CLI"
    }
    fn short_name(&self) -> &'static str {
        "Stranger"
    }
    fn detect(&self) -> Detection {
        Detection {
            installed: false,
            detail: String::new(),
        }
    }
    fn transcripts(&self) -> Listing {
        Listing::new(vec![])
    }
    fn parse_transcript(&self, _: &Transcript, _: &ParseOpts) -> anyhow::Result<Delta> {
        Ok(Delta::default())
    }
    fn owns_transcript(&self, _: &Path) -> bool {
        false
    }
    fn read_conversation(&self, _: &Path) -> anyhow::Result<Vec<Message>> {
        Ok(vec![])
    }
    fn conversation_tail(&self, _: &Path) -> anyhow::Result<Vec<TailItem>> {
        Ok(vec![])
    }
    fn default_summary_model(&self) -> &'static str {
        "small"
    }
    fn executable(&self) -> String {
        "stranger".into()
    }
    fn resume(&self, _: &str) -> Invocation {
        Invocation::new("stranger", &[])
    }
    fn start(&self, _: &StartRequest) -> anyhow::Result<StartPlan> {
        anyhow::bail!("no")
    }
}

#[test]
fn an_agent_that_may_not_be_asked_is_listed_with_the_reason_and_cannot_be_picked() {
    let agents = Agents::from_vec(vec![Arc::new(Stranger)]);
    let picks = picks(&Config::default(), &agents);
    assert_eq!(picks.len(), 1);
    let p = &picks[0];
    assert_eq!(p.label(), "Stranger CLI · small");
    assert!(!p.covers.usable && !p.covers.decisions);
    assert_eq!(
        p.covers.line,
        "not used: Stranger CLI's locked-down run has not been checked, so eye sends it nothing"
    );
    // and it is no agent that writes summaries
    assert!(gate(&Config::default(), &agents)
        .unwrap_err()
        .contains("no enabled agent"));
}

#[test]
fn the_gear_offers_every_pair_of_every_followed_agent_the_default_first() {
    let home = codex_home(true);
    let a = all(home.path());
    let p = picks(&Config::default(), &a);
    let labels: Vec<String> = p.iter().map(Pick::label).collect();
    assert_eq!(
        labels,
        [
            // Claude Code's three aliases, its default first
            "Claude Code · haiku",
            "Claude Code · sonnet",
            "Claude Code · opus",
            // Codex: its default, the models its own list has, then the pair that passed, which
            // its list hides
            "Codex CLI · gpt-6-luna",
            "Codex CLI · gpt-5.6-luna",
            "Codex CLI · gpt-5.6-terra",
            "Antigravity CLI · gemini-3.8-flash-low",
            // OpenCode lists none here: its default alone
            "OpenCode · free",
        ]
    );
    // the default is marked, and writes an empty model: the agent's own
    let defaults: Vec<(&str, &str)> = p
        .iter()
        .filter(|x| x.default)
        .map(|x| (x.agent.as_str(), x.value.as_str()))
        .collect();
    assert_eq!(
        defaults,
        [("claude", ""), ("codex", ""), ("agy", ""), ("opencode", "")]
    );
    assert_eq!(p[1].value, "sonnet");
    // with nothing set, the pair in use is Claude's default
    assert_eq!(
        p.iter()
            .filter(|x| x.selected)
            .map(Pick::label)
            .collect::<Vec<_>>(),
        ["Claude Code · haiku"]
    );
    // every name is one the settings take
    assert!(p.iter().all(|x| x.model.is_empty() || plain_name(&x.model)));
}

#[test]
fn without_codexs_list_it_offers_its_default_and_the_pair_that_passed() {
    let home = codex_home(false);
    let p = picks(&Config::default(), &all(home.path()));
    let codex: Vec<String> = p
        .iter()
        .filter(|x| x.agent == "codex")
        .map(Pick::label)
        .collect();
    assert_eq!(
        codex,
        ["Codex CLI · gpt-6-luna", "Codex CLI · gpt-5.6-terra"]
    );
}

#[test]
fn the_pair_in_use_is_marked_and_one_the_lists_lack_is_added() {
    let home = codex_home(true);
    let a = all(home.path());
    let used = |t: &str| -> Vec<String> {
        picks(&cfg(t), &a)
            .iter()
            .filter(|x| x.selected)
            .map(Pick::label)
            .collect()
    };
    assert_eq!(
        used("[summary]\nmodel = \"sonnet\"\n"),
        ["Claude Code · sonnet"]
    );
    // naming the default is the default
    assert_eq!(
        used("[summary]\nmodel = \"haiku\"\n"),
        ["Claude Code · haiku"]
    );
    assert_eq!(
        used("[summary]\nagent = \"codex\"\nmodel = \"gpt-5.6-terra\"\n"),
        ["Codex CLI · gpt-5.6-terra"]
    );
    assert_eq!(
        used("[summary]\nagent = \"codex\"\n"),
        ["Codex CLI · gpt-6-luna"]
    );
    // a name nobody lists is offered too, as it was typed, and says what it covers
    let p = picks(&cfg("[summary]\nmodel = \"claude-small-2\"\n"), &a);
    let mine = p.iter().find(|x| x.selected).unwrap();
    assert_eq!(
        (mine.label().as_str(), mine.value.as_str()),
        ("Claude Code · claude-small-2", "claude-small-2")
    );
    assert_eq!(
        mine.covers.line,
        "summaries only: decisions not checked with this model yet"
    );
    // an agent that is not followed is not offered
    let only_claude = agents::enabled(&Config::default());
    assert!(picks(&Config::default(), &only_claude)
        .iter()
        .all(|x| x.agent == "claude"));
}

#[test]
fn the_pass_is_off_with_the_defaults_and_with_anything_that_has_not_passed() {
    let a = agents::enabled(&Config::default());
    for (t, why) in [
        ("", "decisions need a stronger model"),
        (
            "[summary]\nmodel = \"opus\"\n",
            "decisions not checked with this model yet",
        ),
        (
            "[summary]\nenabled = false\nmodel = \"sonnet\"\n",
            "summaries are off",
        ),
        (
            "[summary]\nagent = \"codex\"\nmodel = \"sonnet\"\n",
            "no enabled agent writes summaries",
        ),
    ] {
        let c = cfg(t);
        let e = gate(&c, &a).err().unwrap();
        assert!(e.contains(why), "{t}: {e}");
        assert!(!wanted(&c), "{t}");
    }
    let sonnet = cfg("[summary]\nmodel = \"sonnet\"\n");
    let run = gate(&sonnet, &a).ok().unwrap();
    assert_eq!(
        (run.agent.id(), run.model.as_str(), run.effort),
        ("claude", "sonnet", Effort::Medium)
    );
    assert!(wanted(&sonnet));
}

#[test]
fn the_line_says_whether_the_pass_is_on_and_why_not() {
    let a = agents::enabled(&Config::default());
    let (on, text) = line(&Config::default(), &a);
    assert!(!on);
    assert_eq!(
        text,
        "Off: Claude Code · haiku is not a pair that reads sessions for decisions (summaries only: decisions need a stronger model)."
    );
    let (on, text) = line(&cfg("[summary]\nmodel = \"sonnet\"\n"), &a);
    assert!(on && text.starts_with("On: "), "{text}");
}

#[test]
fn a_name_is_plain_when_the_settings_take_it() {
    for ok in ["haiku", "gpt-5.6-terra", "opencode/big-free", "a:b@c_d.e"] {
        assert!(plain_name(ok), "{ok}");
    }
    for bad in ["", "has space", "semi;colon", &"x".repeat(65)] {
        assert!(!plain_name(bad), "{bad}");
    }
}
