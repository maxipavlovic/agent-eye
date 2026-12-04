/// Background tasks and loops of an open session: what still counts and how it reads.
pub mod activity;
/// Coding agents behind one trait; Claude Code is the first adapter.
pub mod agents;
/// Compressed copies of transcripts, and restoring them.
pub mod archive;
/// The multiple-choice questions an agent asked, and what you picked.
pub mod asked;
/// Snapshots of the database, restoring them, and the optional mirror.
pub mod backup;
/// The command line.
pub mod cli;
/// The steering clock: which hours you steer worse, and whether it was you or the model.
pub mod clock;
/// Which board column a session is in.
pub mod columns;
/// The settings in `config.toml`.
pub mod config;
/// `[clock]` in `config.toml`: the steering clock's settings.
pub mod config_clock;
/// Reading `config.toml` again in a long-running part, keeping the last settings that parsed.
pub mod config_fresh;
/// A session's conversation as messages, from its transcript or archive copy.
pub mod conversation;
/// The background process: hook events, scans, summaries, archive, board.
pub mod daemon;
/// The SQLite database.
pub mod db;
/// `eye decisions`: what was decided and what is still open.
pub mod decisions;
/// Safe edits of files other programs own, and private files of eye's own.
pub mod files;
/// Whether an idea's folder exists and may be created.
pub mod folder;
pub mod forget;
/// Which sessions a report or a pass leaves out.
pub mod gates;
/// Sessions that are left out of lists.
pub mod hide;
/// The hook entry point.
pub mod hook;
/// Parked ideas and starting them.
pub mod ideas;
/// Install, uninstall and doctor.
pub mod install;
/// A folder nobody can write, for tests.
#[cfg(test)]
pub(crate) mod locked;
/// What a session left behind: servers still running, commits on no remote, and the like.
pub mod loose;
/// Putting a session in a column by hand.
pub mod mark;
/// How full an agent's memory is, and what in it is unused, stale, oversized or repeated.
pub mod memory;
/// The data types: sessions, streams, outputs, ideas, columns.
pub mod model;
/// Planned runs that start by themselves inside a time window, each in its own worktree.
pub mod night;
/// Where eye keeps its data.
/// One portable file with everything eye knows (`eye export`, `eye import`), and one session as a page.
pub mod pack;
pub mod paths;
/// The picker's index, ranking and launching.
pub mod pick;
/// What differs between macOS and Linux: the background service, opening URLs, the clipboard.
pub mod platform;
/// Sessions a program started, kept out of Needs you, summaries and the steering clock.
pub mod quiet;
/// "Check on this" dates for sessions and ideas: the time parser, the rule and the notice.
pub mod remind;
/// What install, uninstall and board on|off print.
pub mod report;
/// Opening a command in an iTerm2 tab (macOS) or copying it.
pub mod resume;
/// Reading the agents' files into the database.
pub mod scan;
/// Full-text search and ranking.
pub mod search;
/// The board's JSON API and web files.
pub mod server;
/// Summaries of where each session stands.
pub mod summarize;
/// What the agents' tool calls say: how many, to which tool, and how each one ended.
pub mod tools;
/// The terminal picker screen.
pub mod tui;
/// The days a session was worked on.
/// Turn events (when the user and the agent took their turns), stored for the steering clock.
pub mod turns;
/// Usage by day and model, the cost estimate, and the plan limits.
pub mod usage;
/// Small helpers.
pub mod util;
pub mod worked;
