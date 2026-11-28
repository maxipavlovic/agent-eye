pub use crate::config_clock::ClockCfg;
use anyhow::{Context, Result};
use serde::Deserialize;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// The config written on first run, with `{resume}` still to fill in; `docs/config.md` explains
/// every key.
const DEFAULT_TOML_TEMPLATE: &str = r#"[agents]
enabled = ["claude"]  # the agents eye follows; the first is the default. [] turns every agent off

# [agents.claude]
# dir = "~/.claude"   # where Claude Code keeps its files (the EYE_CLAUDE_DIR variable wins)
# [agents.codex]
# dir = "~/.codex"    # where Codex CLI keeps its files (else the CODEX_HOME variable)

[summary]
enabled = true
quiet_minutes = 10
model = ""         # the model that writes them; empty = the agent's own cheap one (haiku for Claude Code, gpt-6-luna for Codex CLI)
agent = ""         # which agent writes summaries; empty = the first enabled one
concurrency = 2

[board]
enabled = false    # the web board is optional: eye board on
port = 7420
resume = "{resume}"   # how Resume/Start open a session: "auto" (iTerm2 or Terminal on a Mac, your terminal on Linux, else copy), "iterm", "terminal", "copy"
done_days = 7      # Done sessions older than this leave the board for the archive view; 0 = keep them
quiet = []         # sessions a program starts, kept quiet: "app" (an app on an agent's SDK), "headless" (claude -p, codex exec); they never move to Needs you by themselves, get no summary and stay out of the steering clock

[remind]
notify = false    # a desktop notice when a "check on" reminder is due (osascript on macOS, notify-send on Linux); off until you ask: eye remind notify on

[user]
name = ""          # your name as older summaries wrote it, e.g. "Sam": lines starting "Sam:" show as "You:"

[exclude]
paths = []         # folders eye ignores completely, with their sub-folders
temp = true        # sessions started in a temp folder (/tmp, the system temp folder, Claude's scratchpads) are not indexed; false indexes them, e.g. for testing

[outputs]
jira_projects = [] # empty = learn project prefixes; or list them, e.g. ["PROJ", "ACME"]
jira_url = ""     # Jira keys link to the site seen in your links; set one for keys never linked

[hide]
trivial = true         # hide throw-away sessions ("/clear", "exit", "cd ..") from the board, archive, find and ls
max_prompts = 1
max_reply_chars = 200
commands = ["exit", "quit", "resume", "usage", "clear", "cd", "help"]  # first words that mark a trivial prompt

[backup]
enabled = true         # a daily snapshot of the database, and one before a schema upgrade; false = only `eye backup` by hand
keep_daily = 7
keep_weekly = 4
mirror = ""            # a folder that already exists (an external disk, a synced folder) to copy each snapshot into; empty = off
mirror_archive = false # also copy the transcript archive into <mirror>/archive

[night]
enabled = false        # planned runs start by themselves inside the window below; off until you switch it on (`eye night on`)
window = "01:00-07:00" # local time; a run starts only inside it (a window like 23:00-05:00 crosses midnight)
quiet_minutes = 20     # start only when no session you work in has been busy or touched for this long
parallel = 2           # runs going at once; planned runs never wait for each other
claude_permission = "auto"  # `auto`, or `acceptEdits` (then only build and test commands are allowed)
claude_model = ""      # a model for Claude night runs; empty = Claude's default
codex_model = ""       # a model for Codex night runs; empty = Codex's default
agy_model = ""         # a model for Antigravity (agy) night runs; empty = agy's default
opencode_model = ""    # a model (provider/model) for OpenCode night runs; empty = OpenCode's default
allow_unsandboxed = false # start Claude runs even where its sandbox is missing (Linux without bubblewrap and socat), and agy and OpenCode runs at all (agy: eye could not verify that its --sandbox keeps a run in its folder; OpenCode has no sandbox); Bash is then not confined
# network = ["registry.npmjs.org", "pypi.org", "files.pythonhosted.org", "crates.io", "index.crates.io", "static.crates.io", "proxy.golang.org"]  # the only hosts Bash in a sandboxed Claude run may reach (never github.com, gitlab.com, bitbucket.org); none by default, so `npm install` and `cargo build` cannot fetch anything; a package registry accepts uploads, so list one only when the run needs it

[loose]
enabled = true         # list what a session left behind (servers still running, commits on no remote, ...); it never changes repos or processes, it keeps what it found in eye's database
days = 30              # look at the folders of sessions active in the last this many days

[clock]
enabled = true         # the steering clock: record when you and the agent take turns, and see whether you steer worse at some hours (it keeps timings and sizes only, in eye's database)
# llm = true           # let a model judge which prompts were corrections; not set: follows [summary] enabled
hints = false          # show a hint while you are in an hour that has gone badly for you
break_minutes = 45     # a gap this long between prompts is a break (10 to 240)
idle = false           # take breaks from the machine's idle time instead of from prompt gaps
"#;

/// The keys each section of `config.toml` has in this version. `agents` (its own tables per agent)
/// and `usage` (`[usage.prices."<model>"]`) hold names the user chooses and are not listed.
const KNOWN: &[(&str, &[&str])] = &[
    (
        "summary",
        &[
            "enabled",
            "quiet_minutes",
            "model",
            "agent",
            "concurrency",
            "auto_days",
        ],
    ),
    ("user", &["name"]),
    (
        "board",
        &["enabled", "port", "resume", "done_days", "quiet"],
    ),
    ("remind", &["notify"]),
    ("exclude", &["paths", "temp"]),
    ("outputs", &["jira_projects", "jira_url"]),
    (
        "hide",
        &["trivial", "max_prompts", "max_reply_chars", "commands"],
    ),
    (
        "backup",
        &[
            "enabled",
            "keep_daily",
            "keep_weekly",
            "mirror",
            "mirror_archive",
        ],
    ),
    ("loose", &["enabled", "days"]),
    (
        "clock",
        &["enabled", "llm", "hints", "break_minutes", "idle"],
    ),
    (
        "night",
        &[
            "enabled",
            "window",
            "quiet_minutes",
            "parallel",
            "claude_permission",
            "claude_model",
            "codex_model",
            "agy_model",
            "opencode_model",
            "allow_unsandboxed",
            "network",
            "isolation",
        ],
    ),
];
/// Sections whose keys are chosen by the user.
const OPEN_SECTIONS: &[&str] = &["agents", "usage"];

/// Names this version does not know, as `[section]` or `section.key`.
fn unknown_keys(t: &toml::Table) -> Vec<String> {
    let mut out = vec![];
    for (name, v) in t {
        if OPEN_SECTIONS.contains(&name.as_str()) {
            if let (Some(a), "agents") = (v.as_table(), name.as_str()) {
                out.extend(
                    a.iter()
                        .filter(|(k, v)| *k != "enabled" && !v.is_table())
                        .map(|(k, _)| format!("agents.{k}")),
                );
            }
            continue;
        }
        let Some((_, keys)) = KNOWN.iter().find(|(n, _)| n == name) else {
            out.push(format!("[{name}]"));
            continue;
        };
        if let Some(tab) = v.as_table() {
            out.extend(
                tab.keys()
                    .filter(|k| !keys.contains(&k.as_str()))
                    .map(|k| format!("{name}.{k}")),
            );
        }
    }
    out
}

/// The config written on first run.
pub fn default_toml() -> String {
    DEFAULT_TOML_TEMPLATE.replace("{resume}", crate::platform::default_resume())
}

/// All settings, one field per `[section]`; every key has a default.
#[derive(Debug, Clone, Deserialize, Default)]
#[serde(default)]
pub struct Config {
    pub agents: AgentsCfg,
    pub summary: SummaryCfg,
    pub user: UserCfg,
    pub board: BoardCfg,
    pub remind: RemindCfg,
    pub exclude: ExcludeCfg,
    pub outputs: OutputsCfg,
    pub hide: HideCfg,
    pub backup: BackupCfg,
    pub usage: UsageCfg,
    pub loose: LooseCfg,
    pub night: NightCfg,
    pub clock: ClockCfg,
    /// The folder eye may create idea folders inside; not set: the account's home folder.
    #[serde(skip)]
    pub folder_root: Option<PathBuf>,
    /// `<eye home>/night`: set when the file is loaded from an eye home. A session whose folder is
    /// a run folder in it is a night run (see `night::is_night_folder`).
    #[serde(skip)]
    pub night_dir: Option<PathBuf>,
}

/// `[usage]`: the cost estimate.
#[derive(Debug, Clone, Deserialize, Default)]
#[serde(default)]
pub struct UsageCfg {
    /// `[usage.prices."<model>"]`: USD per million tokens, to add a model or override a built-in
    /// price. A model named here is priced from this table alone.
    pub prices: BTreeMap<String, PriceCfg>,
}

/// USD per million tokens for one model.
#[derive(Debug, Clone, Copy, Deserialize, Default, PartialEq)]
#[serde(default)]
pub struct PriceCfg {
    pub input: f64,
    pub output: f64,
    pub cache_write: f64,
    pub cache_read: f64,
}

/// Which coding agents eye follows, and where each keeps its files.
#[derive(Debug, Clone, Deserialize, Default)]
#[serde(default)]
pub struct AgentsCfg {
    /// Ids of the enabled agents, in order; the first is the default. Not set: Claude Code only.
    pub enabled: Option<Vec<String>>,
    /// `[agents.<id>]` tables.
    #[serde(flatten)]
    pub each: BTreeMap<String, AgentCfg>,
}

/// Settings of one agent (`[agents.<id>]`).
#[derive(Debug, Clone, Deserialize, Default)]
#[serde(default)]
pub struct AgentCfg {
    /// Where the agent keeps its files; a leading `~` is the home folder. Not set: the agent's
    /// usual place.
    pub dir: Option<String>,
    /// A folder given on the command line; it beats the environment and `dir`.
    #[serde(skip)]
    pub dir_override: Option<PathBuf>,
    /// `<eye home>/night`, copied from the config: Codex shows a `codex exec` rollout only when it
    /// ran in a night run's folder.
    #[serde(skip)]
    pub night_dir: Option<PathBuf>,
}

/// A leading `~` or `~/` is the home folder.
pub fn expand_tilde(p: &str) -> PathBuf {
    match (p.strip_prefix("~/"), std::env::var_os("HOME")) {
        (Some(rest), Some(h)) => PathBuf::from(h).join(rest),
        (None, Some(h)) if p == "~" => PathBuf::from(h),
        _ => PathBuf::from(p),
    }
}

/// Who "you" is. Summaries name the user `You`; older ones may carry a real name.
#[derive(Debug, Clone, Deserialize, Default)]
#[serde(default)]
pub struct UserCfg {
    /// A stored next line that starts with `<name>:` is shown as `You:`.
    pub name: String,
}

impl UserCfg {
    /// `Sam: review the PR` becomes `You: review the PR` when `name` is "Sam" (any case).
    pub fn as_you(&self, line: &str) -> String {
        match self.owner_rest(line) {
            Some(rest) => format!("You: {rest}"),
            None => line.to_string(),
        }
    }

    /// The text after the owner when the line is the user's (`You:` or `<name>:`), else the line.
    pub fn without_you<'a>(&self, line: &'a str) -> &'a str {
        match line.strip_prefix("You:") {
            Some(rest) => rest.trim_start(),
            None => self.owner_rest(line).unwrap_or(line),
        }
    }

    fn owner_rest<'a>(&self, line: &'a str) -> Option<&'a str> {
        let name = self.name.trim();
        if name.is_empty() {
            return None;
        }
        let head = line.get(..name.len())?;
        let rest = line[name.len()..].strip_prefix(':')?;
        head.eq_ignore_ascii_case(name).then(|| rest.trim_start())
    }
}

/// A session is trivial (and hidden) when it has at most `max_prompts` prompts, no outputs or
/// children, a last reply of at most `max_reply_chars`, and a first prompt that is a slash command,
/// starts with one of `commands`, or is a single short word. `eye hide` / `eye unhide` override it.
#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct HideCfg {
    pub trivial: bool,
    pub max_prompts: i64,
    pub max_reply_chars: usize,
    pub commands: Vec<String>,
}
impl Default for HideCfg {
    fn default() -> Self {
        Self {
            trivial: true,
            max_prompts: 1,
            max_reply_chars: 200,
            commands: ["exit", "quit", "resume", "usage", "clear", "cd", "help"]
                .map(String::from)
                .to_vec(),
        }
    }
}

/// `[backup]`: snapshots of the database, how many to keep, and the optional mirror folder.
#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct BackupCfg {
    /// Automatic snapshots (daily, and before a schema upgrade). `eye backup` always works.
    pub enabled: bool,
    pub keep_daily: usize,
    pub keep_weekly: usize,
    /// A folder to copy each snapshot into; it must exist already. Empty is off.
    pub mirror: String,
    /// Also copy the transcript archive into `<mirror>/archive`.
    pub mirror_archive: bool,
}
impl Default for BackupCfg {
    fn default() -> Self {
        Self {
            enabled: true,
            keep_daily: 7,
            keep_weekly: 4,
            mirror: String::new(),
            mirror_archive: false,
        }
    }
}
impl BackupCfg {
    /// The mirror folder, with a leading `~` as the home folder; None when it is off. A relative
    /// path is refused with the reason: the daemon's folder is `/` under launchd, so it would
    /// name a place nobody meant.
    pub fn mirror_dir(&self) -> Result<Option<PathBuf>, String> {
        let m = self.mirror.trim();
        if m.is_empty() {
            return Ok(None);
        }
        let dir = expand_tilde(m);
        if !dir.is_absolute() {
            return Err(format!(
                "the mirror folder \"{m}\" must be an absolute path or start with ~"
            ));
        }
        Ok(Some(dir))
    }
}

/// `[outputs]`: which Jira projects and site to link.
#[derive(Debug, Clone, Deserialize, Default)]
#[serde(default)]
pub struct OutputsCfg {
    pub jira_projects: Vec<String>,
    /// Jira site for keys whose site eye has not seen in a link, e.g. "https://acme.atlassian.net".
    pub jira_url: String,
}

/// `[summary]`: when, by whom and how summaries are written.
#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct SummaryCfg {
    pub enabled: bool,
    pub quiet_minutes: u32,
    /// The model handed to the summary agent; empty is that agent's own default
    /// (`Agent::default_summary_model`), whichever agent it is.
    pub model: String,
    /// The agent that writes summaries; empty is the first enabled one.
    pub agent: String,
    pub concurrency: u32,
    /// The daemon only summarizes sessions active within this many days.
    pub auto_days: u32,
}
impl Default for SummaryCfg {
    fn default() -> Self {
        Self {
            enabled: true,
            quiet_minutes: 10,
            model: String::new(),
            agent: String::new(),
            concurrency: 2,
            auto_days: 3,
        }
    }
}

/// `[board]`: the optional web board and how Resume opens a session.
#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct BoardCfg {
    /// The daemon serves the web board only when this is true.
    pub enabled: bool,
    pub port: u16,
    pub resume: String,
    /// Done sessions idle for longer than this many days leave the board (0 = no limit).
    pub done_days: u32,
    /// Origins whose sessions are quiet (see `quiet`), in lower case: a word that names neither
    /// `app` nor `headless` is left out when the file is read.
    pub quiet: Vec<String>,
}
impl Default for BoardCfg {
    fn default() -> Self {
        Self {
            enabled: false,
            port: 7420,
            resume: crate::platform::default_resume().into(),
            done_days: 7,
            quiet: vec![],
        }
    }
}

/// `[night]`: runs that start by themselves while you are away. See `docs/night.md`.
/// How many night runs may go at once.
pub const PARALLEL_RANGE: std::ops::RangeInclusive<u32> = 1..=8;

#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct NightCfg {
    /// Off until switched on: nothing runs unless this is true and a run is planned.
    pub enabled: bool,
    /// `HH:MM-HH:MM` in local time.
    pub window: String,
    pub quiet_minutes: u32,
    pub parallel: u32,
    /// Claude's permission mode for headless runs.
    pub claude_permission: String,
    pub claude_model: String,
    pub codex_model: String,
    /// A model for Antigravity (agy) night runs; empty = agy's default.
    pub agy_model: String,
    /// A model (`provider/model`) for OpenCode night runs.
    pub opencode_model: String,
    /// Start Claude runs even where its sandbox is not available, and agy and OpenCode runs at
    /// all (eye cannot confine them): Bash is then not confined.
    pub allow_unsandboxed: bool,
    /// The hosts Bash in a sandboxed Claude run may reach; empty = none.
    pub network: Vec<String>,
    /// `worktree` (a git worktree of the repo, the default) or `copy` (a separate local copy, the
    /// original folder fully locked). A run can choose its own.
    pub isolation: String,
}
impl NightCfg {
    /// The hosts Bash in a sandboxed run may reach: the configured list, which is empty unless the
    /// user wrote one.
    pub fn network_list(&self) -> Vec<String> {
        self.network.clone()
    }
}
impl Default for NightCfg {
    fn default() -> Self {
        Self {
            enabled: false,
            window: "01:00-07:00".into(),
            quiet_minutes: 20,
            parallel: 2,
            claude_permission: "auto".into(),
            claude_model: String::new(),
            codex_model: String::new(),
            agy_model: String::new(),
            opencode_model: String::new(),
            allow_unsandboxed: false,
            network: vec![],
            isolation: "worktree".into(),
        }
    }
}

/// `[loose]`: finding what a session left behind.
#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct LooseCfg {
    /// Look for loose ends at all. It never changes repos or processes (it keeps what it found in eye's database), so it is on by default.
    pub enabled: bool,
    /// Only repos and folders of sessions active in the last this many days are looked at.
    pub days: u32,
}
impl Default for LooseCfg {
    fn default() -> Self {
        Self {
            enabled: true,
            days: 30,
        }
    }
}

/// `[remind]`: what happens when a reminder falls due.
#[derive(Debug, Clone, Deserialize, Default)]
#[serde(default)]
pub struct RemindCfg {
    /// Show a desktop notice, once per reminder. Off until the user turns it on.
    pub notify: bool,
}

/// `[exclude]`: folders that are never indexed.
#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct ExcludeCfg {
    pub paths: Vec<String>,
    /// Sessions started in a temp folder (test runs, scratch work) are not indexed. True by default.
    pub temp: bool,
}

impl Default for ExcludeCfg {
    fn default() -> Self {
        ExcludeCfg {
            paths: vec![],
            temp: true,
        }
    }
}

impl Config {
    /// Parse the text of a `config.toml`.
    pub fn parse(s: &str) -> Result<Config> {
        Ok(Self::parse_noting(s)?.0)
    }

    /// Parse the text, and list what this version does not know: sections, keys, and entries of
    /// `[agents]` that are neither `enabled` nor a table. A file written by a newer eye must still
    /// load, so those are left out and reported, never fatal. Text that is not TOML at all, or a
    /// known key with the wrong type, is still an error.
    pub fn parse_noting(s: &str) -> Result<(Config, Vec<String>)> {
        let mut table: toml::Table = s.parse().context("parsing config.toml")?;
        let mut unknown = unknown_keys(&table);
        if let Some(toml::Value::Table(a)) = table.get_mut("agents") {
            a.retain(|k, v| k == "enabled" || v.is_table());
        }
        let mut cfg = Config::deserialize(table).context("parsing config.toml")?;
        let (quiet, others) = crate::quiet::sort_out(&cfg.board.quiet);
        cfg.board.quiet = quiet;
        unknown.extend(others.iter().map(|w| format!("board.quiet {w:?}")));
        cfg.clock = cfg.clock.normalized();
        unknown.sort();
        Ok((cfg, unknown))
    }

    /// Load the config, writing the defaults first when the file is missing.
    pub fn load_or_create(path: &Path) -> Result<Config> {
        if !path.exists() {
            crate::files::write_private(path, &default_toml())
                .with_context(|| format!("writing {}", path.display()))?;
        }
        Self::load(path)
    }

    /// Like [`Config::load_or_create`] for a command that only reads: a missing file that cannot
    /// be written (a night run's sandbox) means the defaults.
    pub fn load_reading(path: &Path) -> Result<Config> {
        if !path.exists() && crate::files::write_private(path, &default_toml()).is_err() {
            let mut cfg = Config::parse(&default_toml())?;
            cfg.night_dir = path.parent().map(|p| p.join("night"));
            return Ok(cfg);
        }
        Self::load(path)
    }

    fn load(path: &Path) -> Result<Config> {
        crate::files::make_private(path);
        let s =
            std::fs::read_to_string(path).with_context(|| format!("reading {}", path.display()))?;
        let (cfg, unknown) = Config::parse_noting(&s)?;
        if !unknown.is_empty() {
            static ONCE: std::sync::Once = std::sync::Once::new();
            ONCE.call_once(|| {
                eprintln!(
                    "eye: {} has settings this version does not know ({}); they are ignored",
                    path.display(),
                    unknown.join(", ")
                );
            });
        }
        let mut cfg = cfg;
        cfg.night_dir = path.parent().map(|p| p.join("night"));
        Ok(cfg)
    }

    /// The ids in `[agents] enabled`; Claude Code when the key is not set.
    pub fn enabled_agent_ids(&self) -> Vec<String> {
        self.agents
            .enabled
            .clone()
            .unwrap_or_else(|| vec![crate::agents::LEGACY_ID.to_string()])
    }

    /// The folder eye may create idea folders inside.
    pub fn folder_root(&self) -> Option<PathBuf> {
        self.folder_root
            .clone()
            .or_else(crate::platform::account_home)
    }

    /// The settings of one agent (the defaults when it has no table).
    pub fn agent_cfg(&self, id: &str) -> AgentCfg {
        let mut c = self.agents.each.get(id).cloned().unwrap_or_default();
        c.night_dir.clone_from(&self.night_dir);
        c
    }

    /// Point an agent at a folder for this run only (the `--claude-dir` flag).
    pub fn override_agent_dir(&mut self, id: &str, dir: PathBuf) {
        self.agents
            .each
            .entry(id.to_string())
            .or_default()
            .dir_override = Some(dir);
    }

    /// Settings for tests and embedders: Claude Code reads its files from `dir`.
    pub fn with_claude_dir(dir: &Path) -> Config {
        let mut c = Config::default();
        c.override_agent_dir("claude", dir.to_path_buf());
        c
    }

    /// Is `cwd` inside an excluded folder, or (with `[exclude] temp`, the default) a temp folder?
    /// A folder covers itself and what is below it, by whole names: `/a/b` does not cover `/a/bc`.
    pub fn is_excluded(&self, cwd: &str) -> bool {
        self.exclude
            .paths
            .iter()
            .any(|p| !p.is_empty() && Path::new(cwd).starts_with(p))
            || (self.exclude.temp && crate::util::is_temp_folder(cwd))
    }
}

/// Is this line the table header `header` (`[remind]`)? Spaces around and inside the brackets and a
/// trailing `# comment` do not matter, as in TOML.
fn is_header(line: &str, header: &str) -> bool {
    let code = line.split('#').next().unwrap_or_default();
    code.split_whitespace().collect::<String>() == header
}

/// Set `key = value` in the section with this header (`[board]`) of a config.toml text, keeping every
/// other line and comment: a key that is there is replaced (its comment stays), one that is not is
/// added under the header, and a section that is not there is added at the end.
fn set_key(text: &str, header: &str, key: &str, value: &str) -> String {
    let lines: Vec<&str> = text.lines().collect();
    let line = format!("{key} = {value}");
    let at = lines.iter().position(|l| is_header(l, header));
    let mut out: Vec<String> = lines.iter().map(|l| l.to_string()).collect();
    match at {
        Some(h) => {
            let end = lines[h + 1..]
                .iter()
                .position(|l| l.trim_start().starts_with('['))
                .map_or(lines.len(), |i| h + 1 + i);
            let found = (h + 1..end).find(|&i| {
                let t = lines[i].trim_start();
                t.strip_prefix(key)
                    .is_some_and(|r| r.trim_start().starts_with('='))
            });
            match found {
                Some(i) => {
                    let indent = &lines[i][..lines[i].len() - lines[i].trim_start().len()];
                    // the old value may run over several lines (a list written one name per line)
                    let from = lines[i].find('=').map_or(0, |e| e + 1);
                    let (last, comment) = crate::config_edit::value_end(&lines, i, from);
                    let new = match comment {
                        Some(c) => format!("{indent}{line}    {c}"),
                        None => format!("{indent}{line}"),
                    };
                    out.splice(i..=last, [new]);
                }
                None => out.insert(h + 1, line),
            }
        }
        None => {
            if out.last().is_some_and(|l| !l.trim().is_empty()) {
                out.push(String::new());
            }
            out.push(header.into());
            out.push(line);
        }
    }
    out.join("\n") + "\n"
}

/// Set `enabled` in the `[board]` section of a config.toml text, keeping every other line and comment.
pub fn set_board_enabled(text: &str, on: bool) -> String {
    set_key(text, "[board]", "enabled", &on.to_string())
}

/// Set `notify` in the `[remind]` section of a config.toml text, keeping every other line and comment.
pub fn set_remind_notify(text: &str, on: bool) -> String {
    set_key(text, "[remind]", "notify", &on.to_string())
}

/// A list of words as TOML: `["claude", "codex"]`.
pub fn toml_list(ids: &[String]) -> String {
    let list: Vec<String> = ids.iter().map(|i| format!("{i:?}")).collect();
    format!("[{}]", list.join(", "))
}

/// Set `enabled` in the `[agents]` section of a config.toml text to these agent ids.
pub fn set_agents_enabled(text: &str, ids: &[String]) -> String {
    set_key(text, "[agents]", "enabled", &toml_list(ids))
}

/// Write one `[night]` key into the config file (created from the defaults when missing).
pub fn write_night(path: &Path, key: &str, value: &str) -> Result<()> {
    crate::config_edit::rewrite(path, |t| set_key(t, "[night]", key, value))
}

/// Write `[board] enabled` into the config file (created from the defaults when missing).
pub fn write_board_enabled(path: &Path, on: bool) -> Result<()> {
    write_board(path, on, None)
}

/// Write `[board] enabled`, and `[board] port` when one is given, in one go: the daemon serves the
/// port the file names, so `eye board on --port N` has to put it there.
pub fn write_board(path: &Path, on: bool, port: Option<u16>) -> Result<()> {
    crate::config_edit::rewrite(path, |t| {
        let t = set_board_enabled(t, on);
        match port {
            Some(p) => set_key(&t, "[board]", "port", &p.to_string()),
            None => t,
        }
    })
}

/// Write `[remind] notify` into the config file (created from the defaults when missing).
pub fn write_remind_notify(path: &Path, on: bool) -> Result<()> {
    crate::config_edit::rewrite(path, |t| set_remind_notify(t, on))
}

/// Write several keys (`(header, key, value)`, a value already in TOML form) in one go, under one
/// lock, so the board's settings panel never leaves a half-saved file.
pub fn write_keys(path: &Path, keys: &[(&str, &str, String)]) -> Result<()> {
    crate::config_edit::rewrite(path, |t| {
        keys.iter()
            .fold(t.to_string(), |t, (h, k, v)| set_key(&t, h, k, v))
    })
}

/// Write `[agents] enabled` into the config file (created from the defaults when missing).
pub fn write_agents_enabled(path: &Path, ids: &[String]) -> Result<()> {
    crate::config_edit::rewrite(path, |t| set_agents_enabled(t, ids))
}

#[cfg(test)]
mod tests;
