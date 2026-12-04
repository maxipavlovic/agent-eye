//! The command line: every subcommand and flag.

use clap::{Args, Parser, Subcommand};
use std::path::PathBuf;

#[derive(Parser)]
#[command(
    version,
    about = "Index, search and resume coding-agent sessions",
    after_help = "Run with no arguments to open the interactive picker: type to search, Enter to resume.\nPut `eval \"$(<this-command> init zsh)\"` in ~/.zshrc for the Ctrl-G key (see docs/terminal.md)."
)]
pub struct Cli {
    /// Claude Code's folder for this run (default ~/.claude; also `[agents.claude] dir`)
    #[arg(long, global = true, env = "EYE_CLAUDE_DIR", hide = true)]
    pub claude_dir: Option<PathBuf>,
    /// eye home (default ~/.agent-eye)
    #[arg(long, global = true, env = "EYE_HOME")]
    pub home: Option<PathBuf>,
    #[command(subcommand)]
    pub cmd: Option<Cmd>,
}

#[derive(Args)]
pub struct PickArgs {
    /// Start the search with these words
    pub words: Vec<String>,
    /// Print the command (`cd <dir> && <agent> --resume <id>`) instead of running it
    #[arg(long)]
    pub print: bool,
    /// No screen: print the ranked list for these words
    #[arg(long)]
    pub filter: Option<String>,
    /// No screen: take the first hit (with --print, print its command; without, run it)
    #[arg(long)]
    pub first: bool,
    /// Include hidden sessions and the archive
    #[arg(long)]
    pub all: bool,
    /// Rows to print without a screen
    #[arg(long, default_value_t = 30)]
    pub limit: usize,
    /// Skip the quick rescan before searching
    #[arg(long)]
    pub no_scan: bool,
    /// With --first: fork the session (resume it as a new one that branches from it)
    #[arg(long)]
    pub fork: bool,
}

#[derive(Subcommand)]
pub enum IdeaCmd {
    /// Park an idea in the Ideas column
    Add {
        title: String,
        /// Your notes; never sent to the agent
        #[arg(long)]
        notes: Option<String>,
        /// First message the agent gets when the idea starts (none: the agent opens and waits for you)
        #[arg(long)]
        prompt: Option<String>,
        /// Folder to start it in (default: the current folder)
        #[arg(long)]
        dir: Option<PathBuf>,
        /// Session this idea came from (id or prefix)
        #[arg(long)]
        from_session: Option<String>,
        /// Agent to start it in (default: the first enabled one)
        #[arg(long)]
        agent: Option<String>,
    },
    /// Change an idea; an empty value clears notes or prompt
    Edit {
        id: i64,
        #[arg(long)]
        title: Option<String>,
        /// Your notes; never sent to the agent
        #[arg(long)]
        notes: Option<String>,
        /// First message the agent gets when the idea starts
        #[arg(long)]
        prompt: Option<String>,
        /// Folder to start it in
        #[arg(long)]
        dir: Option<PathBuf>,
        /// Agent to start it in (an empty value goes back to the default)
        #[arg(long)]
        agent: Option<String>,
    },
    /// List ideas
    Ls {
        #[arg(long)]
        json: bool,
    },
    /// Start an idea in a new session
    Start {
        id: i64,
        /// Run in the background
        #[arg(long)]
        bg: bool,
        /// Make the idea's folder first when it does not exist (without it, a terminal asks)
        #[arg(long)]
        create_folder: bool,
        /// Show what would run, start nothing
        #[arg(long)]
        dry_run: bool,
    },
}

/// Where `install` and `uninstall` work, and whether they change anything.
#[derive(Args)]
pub struct SetupArgs {
    /// Show what would change, write nothing
    #[arg(long)]
    pub dry_run: bool,
    /// Show the changes to each file (a dry run always does)
    #[arg(long)]
    pub verbose: bool,
    /// Where the binary goes (default ~/.local/bin; Homebrew's or cargo's folder, with nothing copied, when eye came from there)
    #[arg(long)]
    pub bin_dir: Option<PathBuf>,
    /// Where the service file goes (default ~/Library/LaunchAgents on macOS, ~/.config/systemd/user on Linux)
    #[arg(long, alias = "launch-agents-dir")]
    pub service_dir: Option<PathBuf>,
    /// Never run launchctl or systemctl; print the commands instead
    #[arg(long, alias = "no-launchctl")]
    pub no_service: bool,
}

#[derive(Subcommand)]
pub enum ClockCmd {
    /// Ask the model which prompts since the last pass were corrections (what the daemon does at night)
    Detect,
}

#[derive(Subcommand)]
pub enum MemoryCmd {
    /// Tidy one memory store: a night run proposes, you read what it did, and eye applies it only when you say, after a backup
    Tidy {
        /// Plan a tidy for tonight (the night shift runs it)
        #[arg(long)]
        tonight: bool,
        /// Which store, by name (`memory index`), or `agent:name` when two agents have one of that name
        #[arg(long)]
        store: Option<String>,
        /// The agent that does the tidying: claude, codex, agy or opencode (default: the store's own)
        #[arg(long)]
        agent: Option<String>,
        /// One optional limit: 30% (weekly plan), 2M or 500k (tokens), 90m or 2h (time)
        #[arg(long)]
        limit: Option<String>,
        #[command(subcommand)]
        sub: Option<TidyCmd>,
    },
}

#[derive(Subcommand)]
pub enum TidyCmd {
    /// What a tidy run did, by counts and file names (no memory text)
    Show {
        run: i64,
        #[arg(long)]
        json: bool,
    },
    /// The diff of what the run changed: this is memory text
    Diff { run: i64 },
    /// Back up your memory, then replace it with the run's result
    Apply {
        run: i64,
        /// Do not ask first
        #[arg(long)]
        yes: bool,
    },
    /// Put back the backup that APPLY made
    Undo {
        run: i64,
        /// Do not ask first
        #[arg(long)]
        yes: bool,
        /// Undo even when your memory changed since APPLY (it is backed up first)
        #[arg(long)]
        even_if_changed: bool,
    },
}

#[derive(Subcommand)]
pub enum NightCmd {
    /// Switch the night shift on (`[night] enabled = true`)
    On,
    /// Switch the night shift off
    Off,
    /// Plan a run for tonight: `idea:<n>` or a session to continue (with --prompt)
    Add {
        /// `idea:<n>`, or a session id (or its first 6 characters)
        target: String,
        /// What a continued session should do tonight (required for a session)
        #[arg(long)]
        prompt: Option<String>,
        /// One optional limit: 30% (weekly plan), 2M or 500k (tokens), 90m or 2h (time)
        #[arg(long)]
        limit: Option<String>,
        /// claude, codex, agy or opencode (default: the idea's agent)
        #[arg(long)]
        agent: Option<String>,
        /// Start again on the other agent when this one's plan runs out (ideas only)
        #[arg(long)]
        switch: bool,
        /// worktree (a git worktree of the repo, the default) or copy (a separate copy: your folder is fully locked)
        #[arg(long)]
        isolation: Option<String>,
    },
    /// Planned and finished runs (the default)
    Ls {
        #[arg(long)]
        json: bool,
    },
    /// Cancel a planned run
    Cancel { run: i64 },
    /// Print the log of a run
    Log { run: i64 },
    /// Set the window, e.g. 01:00-07:00 (local time; 23:00-05:00 crosses midnight)
    Window { window: String },
    /// Set how many runs go at once
    Parallel { n: u32 },
    /// Start a planned run at once, ignoring the window and the quiet rule (to try it out)
    RunNow {
        run: i64,
        /// Confirm: this starts an agent that edits files in a worktree
        #[arg(long)]
        yes: bool,
        /// Stay until the run has ended and print what it did (without the daemon watching it)
        #[arg(long)]
        wait: bool,
    },
    /// One pass of the scheduler, as the daemon does it every minute (to try it out)
    #[command(hide = true)]
    Tick,
    /// Bring the night branch of a repo copy into your repo after asking
    Bring {
        run: i64,
        /// Do not ask first
        #[arg(long)]
        yes: bool,
    },
    /// Remove a finished run's worktree and branch (or copy) after asking
    Discard {
        run: i64,
        /// Do not ask first
        #[arg(long)]
        yes: bool,
        /// Also discard uncommitted changes
        #[arg(long)]
        lose_changes: bool,
    },
}

#[derive(Subcommand)]
pub enum LooseCmd {
    /// Stop a server or a container (SIGTERM, or `docker stop`) after asking
    Stop {
        /// The key `eye loose` prints under the item
        key: String,
        /// Do not ask first
        #[arg(long)]
        yes: bool,
    },
    /// Remove a worktree with `git worktree remove` (no --force) after asking
    Remove {
        key: String,
        /// Do not ask first
        #[arg(long)]
        yes: bool,
    },
    /// Stop listing an item
    Ignore { key: String },
    /// Resume the session with a first message that lists what it left behind
    Send {
        /// Session id or its first 6 characters
        session: String,
        /// Do not ask first
        #[arg(long)]
        yes: bool,
        /// Show the command, run nothing
        #[arg(long)]
        dry_run: bool,
    },
}

#[derive(Subcommand)]
pub enum BackupCmd {
    /// List the snapshots, newest first
    Ls,
    /// Put a snapshot back as the database (`latest`, or a name from `eye backup ls`)
    Restore {
        name: String,
        /// Do not ask first (needed in a script)
        #[arg(long)]
        yes: bool,
    },
}

#[derive(Subcommand)]
pub enum BoardCmd {
    /// Turn the web board on and restart the daemon
    On {
        /// Serve on this port from now on (written to `[board] port`)
        #[arg(long)]
        port: Option<u16>,
        /// Open it in the browser
        #[arg(long)]
        open: bool,
        /// Do not restart the daemon through launchctl or systemctl
        #[arg(long, alias = "no-launchctl")]
        no_service: bool,
    },
    /// Turn the web board off and restart the daemon
    Off {
        /// Do not restart the daemon through launchctl or systemctl
        #[arg(long, alias = "no-launchctl")]
        no_service: bool,
    },
}

#[derive(Subcommand)]
pub enum Cmd {
    /// Interactive picker: type to search, Enter to resume (also what running with no arguments does)
    Pick(PickArgs),
    /// Print the shell widget (Ctrl-G picker): eval "$(<this-command> init zsh)"
    Init {
        /// zsh or bash
        shell: String,
        /// Key that opens the picker
        #[arg(long, default_value = "ctrl-g")]
        key: String,
    },
    /// Index transcripts, history, jobs and live sessions
    Scan {
        /// Re-read everything from the start
        #[arg(long)]
        full: bool,
        #[arg(long)]
        json: bool,
    },
    /// Cost and tokens by day, project, agent, model or session, with the plan limits
    Usage {
        /// The last N days, today included
        #[arg(long, conflicts_with_all = ["week", "month"])]
        days: Option<i64>,
        /// The last 7 days (the default)
        #[arg(long, conflicts_with = "month")]
        week: bool,
        /// The last 30 days
        #[arg(long)]
        month: bool,
        /// Group rows by project, folder, agent, model or session; or count tool calls by tool, shell programs by program, what agents load by carried
        #[arg(long, default_value = "project")]
        by: String,
        /// One row per day instead of per group
        #[arg(long = "by-day")]
        by_day: bool,
        #[arg(long)]
        json: bool,
    },
    /// Status line command for Claude Code that keeps its plan limits (opt in, see docs/usage.md)
    Statusline {
        /// A status line command to run too: it gets the same input and its output is printed
        #[arg(long)]
        wrap: Option<String>,
    },
    /// Search sessions
    Find {
        #[arg(required = true)]
        words: Vec<String>,
        #[arg(long, default_value_t = 10)]
        limit: usize,
        /// Include archived and hidden sessions
        #[arg(long)]
        all: bool,
        #[arg(long)]
        json: bool,
    },
    /// What was decided and what is still open: your answers to the agent's multiple-choice questions and what the nightly pass found
    Decisions {
        /// Words to look for in every project (none: the project of the current folder)
        words: Vec<String>,
        /// Only this project, by name
        #[arg(long)]
        project: Option<String>,
        /// Only the questions still open
        #[arg(long)]
        open: bool,
        /// Include archived and hidden sessions
        #[arg(long)]
        all: bool,
        #[arg(long, default_value_t = 30)]
        limit: usize,
        #[arg(long)]
        json: bool,
    },
    /// How full your agents' memory is, what a cut would drop, and what in it is unused or stale
    Memory {
        #[arg(long)]
        json: bool,
        #[command(subcommand)]
        sub: Option<MemoryCmd>,
    },
    /// List sessions
    Ls {
        #[arg(long)]
        column: Option<String>,
        /// Only sessions started from here: terminal, headless, app, desktop, ide, web or night
        #[arg(long)]
        origin: Option<String>,
        /// Include hidden (trivial) sessions
        #[arg(long)]
        all: bool,
        #[arg(long, default_value_t = 100)]
        limit: usize,
        #[arg(long)]
        json: bool,
    },
    /// Hide a session from the board, archive, find and ls (until `eye unhide`)
    Hide { id: String },
    /// Show a hidden session again, and keep it shown even if it looks trivial
    Unhide { id: String },
    /// Show one session
    Show {
        id: String,
        #[arg(long)]
        json: bool,
        /// Print the conversation (your prompts and the agent's replies) instead
        #[arg(long)]
        conversation: bool,
        /// With --conversation: how many of the latest messages
        #[arg(short = 'n', default_value_t = 10)]
        n: usize,
    },
    /// Resume a session in a new terminal tab or window, or copy its command (`[board] resume`)
    Resume {
        id: String,
        /// Only print the command
        #[arg(long)]
        dry_run: bool,
        /// Branch a new session from this one (the original stays untouched)
        #[arg(long)]
        fork: bool,
    },
    /// Ask the summary agent where a session stands (status, state, next step, topics)
    Summarize {
        ids: Vec<String>,
        /// Every session that needs one, but for those `[board] quiet` keeps quiet (an id still works)
        #[arg(long)]
        all: bool,
        /// Show what would run, call nothing
        #[arg(long)]
        dry_run: bool,
        #[arg(long)]
        max: Option<usize>,
        /// Ignore the unchanged-input check
        #[arg(long)]
        force: bool,
        /// Print the masked excerpt that is sent
        #[arg(long)]
        print_excerpt: bool,
        #[arg(long)]
        json: bool,
    },
    /// Run the board on 127.0.0.1
    Serve {
        /// Port (default from config.toml, 7420)
        #[arg(long)]
        port: Option<u16>,
        /// Open the board in the browser once it is up
        #[arg(long)]
        open: bool,
    },
    /// Print a link that opens the web board, with a code that works once (the board is optional: `board on` / `board off`)
    Board {
        #[command(subcommand)]
        sub: Option<BoardCmd>,
        /// Print the link for this port (a board `serve` runs elsewhere); `board on --port` sets it
        #[arg(long)]
        port: Option<u16>,
        /// Open it in the browser
        #[arg(long)]
        open: bool,
    },
    /// Ideas: add, edit, list, start
    #[command(subcommand)]
    Idea(IdeaCmd),
    /// Put a session in a column: mark <id> done | mark --current done
    Mark {
        /// `<id> <status>`, or just `<status>` with --current
        #[arg(required = true, num_args = 1..=2)]
        args: Vec<String>,
        /// The session this command runs in
        #[arg(long)]
        current: bool,
        #[arg(long)]
        next: Option<String>,
    },
    /// Check on a session or an idea later: remind <id> <when>, remind <id> --clear, remind ls,
    /// remind notify [on|off]
    Remind {
        /// `<id> <when>`, or `<id> --clear`, or `ls`, or `notify [on|off]` (a desktop notice when a
        /// reminder is due; off until you turn it on). The id is a session id (or its first 6
        /// characters) or `idea:<n>`; `<when>` is tomorrow, mon..sun, 30m, 4h, 3d, 1w, 2026-11-20
        /// or "2026-11-20 14:00" (a day alone means 9:00)
        #[arg(required = true, num_args = 1..)]
        args: Vec<String>,
        /// What to check on, shown with the reminder
        #[arg(long)]
        note: Option<String>,
        /// Remove the reminder
        #[arg(long)]
        clear: bool,
    },
    /// Leftovers: what sessions left behind (servers still running, commits on no remote, ...)
    /// `loose [<session>]` lists them; `loose stop|remove|ignore <key>` and `loose send <session>` act
    #[command(args_conflicts_with_subcommands = true)]
    Loose {
        #[command(subcommand)]
        sub: Option<LooseCmd>,
        /// Only this session (id or its first 6 characters)
        session: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// The steering clock: which hours you steer worse, and whether it was you or the model.
    /// `clock detect` judges the prompts that have not been judged yet, now
    #[command(args_conflicts_with_subcommands = true)]
    Clock {
        #[command(subcommand)]
        sub: Option<ClockCmd>,
        /// The last N weeks (1 to 12)
        #[arg(long, default_value_t = 4)]
        weeks: i64,
        /// Machine-readable output
        #[arg(long)]
        json: bool,
        /// Only the verdict, as one line
        #[arg(long)]
        brief: bool,
    },
    /// The night shift: runs that start by themselves inside a time window, in their own worktree or copy
    Night {
        #[command(subcommand)]
        sub: Option<NightCmd>,
    },
    /// Hook entry point (called by the agent, reads the event on stdin)
    Hook {
        event: String,
        /// Which agent calls (default: Claude Code, the form installed before there were several)
        #[arg(long)]
        agent: Option<String>,
    },
    /// Background process: hooks, live status, summaries, archive, board
    Daemon {
        #[arg(long)]
        port: Option<u16>,
        /// Do not serve the board
        #[arg(long)]
        no_board: bool,
    },
    /// Install the binary, the agents' hooks and skill, and the background service
    Install {
        #[command(flatten)]
        a: SetupArgs,
        /// Also turn the optional web board on
        #[arg(long)]
        board: bool,
    },
    /// Remove what install added
    Uninstall {
        #[command(flatten)]
        a: SetupArgs,
        /// Also delete eye's own data (index, archive, config); refuses a folder with no eye.db or config.toml
        #[arg(long)]
        purge: bool,
    },
    /// Check that everything works
    Doctor,
    /// Restart the background service so a change to config.toml applies (starts it when it is not running)
    Restart {
        /// Do not restart the daemon through launchctl or systemctl
        #[arg(long)]
        no_service: bool,
    },
    /// Take sessions out of eye: its index and its archive copy, and with --transcript the
    /// agent's own copy too. Cannot be undone (a snapshot is taken first)
    Forget {
        /// Sessions (ids or prefixes)
        ids: Vec<String>,
        /// Every session whose folder is this one or inside it
        #[arg(long, conflicts_with = "ids")]
        folder: Option<std::path::PathBuf>,
        /// Also remove the agent's own copy (Claude Code's transcript, Codex's rollout, ...)
        #[arg(long)]
        transcript: bool,
        /// Do not ask
        #[arg(long)]
        yes: bool,
        /// Only list what would go
        #[arg(long)]
        dry_run: bool,
    },
    /// Keep a compressed copy of transcripts
    Archive {
        id: Option<String>,
        #[arg(long)]
        all: bool,
    },
    /// Put an archived transcript back where its agent expects it
    Restore { id: String },
    /// Write one portable file with everything eye knows (to move to another machine or keep a
    /// copy), or with a session id one readable page of that session
    Export {
        /// A session (id or prefix): write that session as a readable page instead
        session: Option<String>,
        /// Where to write: a folder or a file name (default: the current folder); `-` writes to
        /// standard output, to encrypt it on the way (`eye export --to - | age -p > backup.eyepack.age`)
        #[arg(long)]
        to: Option<PathBuf>,
        /// With a session: a self-contained HTML page (the default)
        #[arg(long)]
        html: bool,
        /// With a session: Markdown instead
        #[arg(long, conflicts_with = "html")]
        md: bool,
    },
    /// Read a file made by `eye export` into this machine: shows the plan first, asks [y/N]
    Import {
        /// The pack, or `-` to read it from standard input (`age -d backup.eyepack.age | eye import -`)
        file: PathBuf,
        /// Do not ask first (needed in a script)
        #[arg(long)]
        yes: bool,
        /// Show the plan, change nothing
        #[arg(long)]
        dry_run: bool,
    },
    /// Snapshot the database now (`eye backup ls` lists them, `eye backup restore` puts one back)
    Backup {
        #[command(subcommand)]
        sub: Option<BackupCmd>,
    },
}

impl Default for PickArgs {
    fn default() -> Self {
        PickArgs {
            words: vec![],
            print: false,
            filter: None,
            first: false,
            all: false,
            limit: 30,
            no_scan: false,
            fork: false,
        }
    }
}

#[cfg(test)]
mod tests {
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
}
