//! The commands that group others (`eye idea add`, `eye night on`, ...): each is a subcommand of its own
//! with its own subcommands. `Cmd` in `args.rs` names them.

use clap::Subcommand;
use std::path::PathBuf;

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
