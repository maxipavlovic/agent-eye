# Architecture

agent-eye is one Rust program (`agent-eye`, with `eye` as an alias) that keeps a local index of
coding-agent sessions. It has a terminal picker, a command line and an optional web board. Nothing
leaves the machine except the excerpts sent to your agent for summaries (see `security.md`).

## Data flow

```
 agent files            hooks                     eye
 ───────────            ─────                     ───
 transcripts ──┐   agent ─ `eye hook <Event>` ─▶ queue/events.jsonl
 live sessions ├─▶ scanner ──┐                           │
 background jobs│   (cursors, │                           ▼
 prompt history ┘    parsers) ├────────────▶ SQLite (eye.db) ◀── daemon: events, waits,
                              │                    │             summaries, archive
                              │                    ├──▶ picker (`eye`, Ctrl-G)
        archive (zstd) ◀──────┘                    ├──▶ CLI (`eye find`, `ls`, `show` ...)
                                                   └──▶ board server ──▶ face (browser)
```

1. **Agents write their own files**: transcripts, live-session files, background-job files, a
   prompt history. eye only reads them (and the archive writes copies elsewhere).
2. **The scanner** (`src/scan/`) asks each enabled agent for its transcripts (a file, a folder or a
   database each, with a cheap change stamp), skips the ones whose stamp did not move, and hands the
   rest to the adapter with the read marker it returned last time (a cursor per transcript). The
   adapter reads only what is new, or everything again when it must, and says which; the scanner
   stores sessions, outputs, tokens, streams and search text in SQLite. The picker runs a quick scan
   before it opens; the daemon scans every two seconds.
3. **Hooks** (`src/hook.rs`) are tiny: the agent calls `eye hook <Event>` with JSON on stdin, the
   adapter keeps a few short fields, and one line is appended to `queue/events.jsonl`. The hook
   prints nothing and always succeeds.
4. **The daemon** (`src/daemon.rs`, kept running by a launch agent on macOS and a systemd user service on Linux) drains the queue (who waits on you, what they
   ask), keeps live status fresh, writes summaries for quiet sessions, keeps compressed copies of
   transcripts, looks for leftovers every 5 minutes, counts usage by day (and the older sessions in
   the background), starts night runs in their window, and serves the board when it is turned on.
5. **Views**: the picker (`src/tui/`, `src/pick.rs`), the CLI (`src/cli/`) and the board server
   (`src/server/`, JSON API in `api.md`, the web face in `face/` embedded in the binary).

## Modules

| Module | Does |
|---|---|
| `agents/` | The `Agent` trait, the common model (`Delta`, `LiveSession`, `Job`, `Invocation` ...), the registry, and `append_only`, the helpers for a session that is one growing file. `agents/claude/` is the Claude Code adapter, `agents/codex/` the Codex CLI one, `agents/agy/` the Antigravity CLI one and `agents/opencode/` the OpenCode one. See `agents.md`. |
| `scan/` | Walks transcripts with cursors (stamp and marker); stores sessions, sub-agents and tokens, history-only sessions, jobs and live status, Jira keys. |
| `db.rs`, `db/migrate.rs`, `model.rs` | SQLite: opening and reading; the schema and its migrations (`db/migrate.rs`); the session, idea, stream and output types. |
| `columns.rs`, `hide.rs` | Which column a session is in; which sessions are throw-away or belong to a switched-off agent. |
| `quiet.rs` | `[board] quiet`: which program origins (`app`, `headless`) are quiet, and what the settings panel counts for each. A quiet session never moves itself to Needs you (`columns.rs`), the daemon writes it no summary, and the clock leaves it out (`clock/signals.rs`, `left_out`). |
| `search/`, `pick.rs` | One search engine for the picker, `eye find` and the board: `query.rs` reads what was typed, `typo.rs` fixes a mistyped word, `score.rs` weighs each word by how rare it is and where it is found (SQLite FTS5 with word stemming). `pick.rs` holds the picker's index, ideas, launching. |
| `summarize.rs`, `summarize_prompt.txt` | Builds the masked excerpt of a session, asks the summary agent, stores the answer. |
| `summarize/mask.rs` | Takes secrets (keys, tokens, passwords) out of text before it is sent to an agent, shown through the API or exported. |
| `remind/` | "Check on this" reminders: the reading of a time (`when.rs`: `tomorrow`, `mon`, `4h`, `2026-11-20 14:00`, in local time), when one is due, setting, clearing, listing, and telling about due ones once. The column rule is in `columns.rs`; the notice itself is in `platform/notify.rs`. |
| `worked/` | The days a session was worked on: adapters report the time of every message (`Delta::events`), `store.rs` adds them into UTC hours (`worked_hour`) with the 15-minute away rule, `summary.rs` turns hours into local days for the card and the terminal, and `backfill.rs` counts sessions read before eye kept hours, from their timestamps only. |
| `night/` | The night shift (`night.md`): `clock.rs` (the window, which night a moment belongs to, local dates: all the time logic), `mod.rs` (the `night_run` table, limits, planning), `iso.rs` (the worktree or copy a run works in, its diff, discarding), `launch.rs` (each agent's command line, starting a run detached) and `sched.rs` (the once-a-minute pass the daemon makes: start, watch, stop, finish; everything that touches the machine goes through the `Sys` trait). |
| `loose/` | Leftovers: `find.rs` and `gitscan.rs` find what sessions left (processes, containers, worktrees, commits on no remote, modified files) through `probe.rs`, and every git command anywhere in eye is made by `git.rs` (a repo's own config cannot make git run a program); `store.rs` keeps them in the `loose` table and builds the summary line; `act.rs` stops, removes, ignores or sends a session back, after the checks in "Leftovers" in `security.md`. |
| `asked/`, `decisions/` | The multiple-choice questions an agent asked and what you picked: adapters report them (`Delta::asked`), `asked/store.rs` keeps one `stream` row per question (kind `asked`; a settled question replaces its row, an open one never does), `asked/backfill.rs` reads sessions from before eye kept them (`asked_seen:<session>` in `meta` says which are done). `decisions/` builds the log behind `eye decisions` in one function, so the lines and the JSON are the same items, and holds the nightly pass that reads whole conversations (`decisions.md`): `prompt.rs` (the text and schema that passed the check, word for word), `convo.rs` (the conversation every agent's `read_dialogue` is cut into: the readers give whole messages and this alone cuts them, yours at 6,000 characters and the agent's at 1,500 with the middle cut, its lines joined into replies), `items.rs` (the `decision` and `question` rows in `stream`, the merge of a read into them and the marker in `decision_state`: turns read and the length of the last), `models.rs` (the pairs that passed, what each choice covers and the gear's list), `pass.rs` (the night's budget and the read) and `shown.rs` (`eye show`'s lines, the card's reason). |
| `memory/` | How full each agent's memory is: adapters say where a store is and what the agent loads of it (`Agent::memory_stores`) and which of its files a transcript opened (`Agent::memory_opens`); `index.rs` measures the loaded file the way the agent does and lists the entries a cut would drop, `folder.rs` reads the files once (name, size, change time, kind, hashed words), `similar.rs` finds repeats, `opens.rs` reads the transcripts that changed and keeps the answer in `meta` (`memory_opens:<agent>`), `trend.rs` keeps one reading a day in `memory_day` and works out the weeks left, `health.rs` puts the facts together and `text.rs` writes every sentence, for `eye memory`, `GET /api/memory` and the CARRIED table (`carried.rs`). No memory text is kept, logged or sent. `tidy/` is "Tidy memory tonight" (`night.md`): `plan.rs` plans the night run of kind `memory`, makes its copy and measures what it left, `tree.rs` copies and hashes a folder's files, `prompt.rs` and `prompt.txt` are the fixed prompt, `check.rs` compares the copy with the folder against the rules, `report.rs` writes the state and the sentences, `diff.rs` builds the diff only on request, and `apply.rs` is the one place that writes a memory folder (APPLY and undo, after a backup). |
| `turns/` | When you and the agent took turns: adapters report turn events (`Delta::turns`: prompt, end, interrupt, tool, tool_error, refusal, think, compact), `store.rs` keeps them in `turn` (replaced on a read of the whole session, appended otherwise; sessions outside the index and a switched-off clock store nothing), and `backfill.rs` reads sessions indexed before schema 18 from their transcript or archive copy, a few per daemon pass (its `round` is what the daemon calls), `turn_state` saying which are done. The tables `correction` and `idle_span` belong to the steering clock. |
| `tools/` | What the sessions did: adapters report tool calls (`Agent::tool_calls`, `Delta::tool_calls`) paired with their results and how each ended (`ToolOutcome`); `programs.rs` names the programs of a shell line and tells those that start a command from those that only filter a pipe, `store.rs` adds the calls into local days (`tool_day`, `program_day`, `tool_state` saying which sessions are counted; `store/waiting.rs` remembers a refusal counted before the message that says whether you interrupted it, so it is counted once), `backfill.rs` counts sessions read before schema 19 from their transcript, sub-agents and archive copy (`round` is what the daemon calls), and `recount.rs` forgets what older counting rules stored, once, so that it does so again (`meta` `counting_version`), and `report.rs` is what `eye usage --by tool` and `--by program` read. |
| `clock/` | The steering clock (`clock.md`): `signals.rs` (reads `turn` and `correction`), `detect.rs` (the cue filter, the exchanges and the batched call to the summary agent), `pass.rs` (the corrections pass that stores verdicts), `bands.rs` (by hour and by time since a break, the bad band and its gate), `verdict.rs` (the model's side and the sentence), `report.rs` (what `eye clock` and `GET /api/clock` show), `idle.rs` (idle samples into `idle_span`) and `nightly.rs` (what the daemon does and when). |
| `usage/` | Tokens by day and model (`usage_day`), the backfill of older sessions, plan limits, prices with their sources, and the report behind `eye usage` and the USAGE panel. |
| `pack/` | `eye export` and `eye import`: the `.eyepack` file (database, archive, transcripts), path remapping between machines, merging, and one session as a readable page. |
| `ideas.rs`, `mark.rs` | Parked ideas and starting them; putting a session in a column by hand. |
| `folder.rs` | Whether an idea's folder exists, and the one rule for making it: only inside the home folder. |
| `forget.rs` | `eye forget`: removes a session's rows, search text and archive copy (the tables are found from the schema), after a `manual` snapshot, and asks the adapter to remove the agent's own copy (`Agent::delete_transcript`). Refuses a session that is open now. Night runs that continued the session keep their rows. |
| `archive.rs`, `conversation.rs` | Where and when sessions are copied to the archive and put back (how is the adapter's call); reading a conversation from the session or from a temporary copy of the archive. |
| `hook.rs`, `daemon.rs`, `install/`, `report.rs` | The hook entry point; the background process; install, uninstall and doctor (`install/` also holds the choice of agents and what is said about the daemon's service); the one-line-per-area summary that install, uninstall and `board on\|off` print. |
| `platform/` | Everything that differs between macOS and Linux, and nothing else does: the service manager (`service.rs` builds the launchd plist or the systemd unit, knows their commands and runs them, `launchd.rs`, `systemd.rs`), opening a URL, the clipboard tools, the desktop notice (`notify.rs`), the idle time for the steering clock (`idle.rs`), and the terminal a resume opens (`terminal.rs`: what `[board] resume` comes to on this machine, and the `.command` file or terminal program that runs the command). See "Platforms" below. |
| `server/` | The board API: router and state, guard (token, Host, Origin), landing (the one-time code `eye board` puts in its link), face files, cards, board, ideas, prefs. |
| `tui/`, `cli/` | The picker screen (state, input, render, terminal); the command line. |
| `config.rs`, `paths.rs`, `files.rs`, `util.rs`, `resume.rs` | Config; eye's home; safe file writes; helpers (quoting, ids, formatting); opening a command in an iTerm2 tab or a terminal window, or copying it. |

## Storage

Everything is under `~/.agent-eye` (mode 0700): `eye.db` (SQLite, WAL), `archive/`, `night/` (the night runs' worktrees, copies and logs), `bin/` (links named `eye` and `agent-eye` to the running binary, which a night run finds first on its `PATH`), `backups/`, `queue/`,
`logs/`, `config.toml`, `board.token`, `ui.json`, `daemon.lock`, `work/` (an empty folder the
summaries run in), `tmp/` (a copy of an archived session, only while its conversation is read; the `.command` files Resume opens in Terminal on macOS, removed after a day). The
database holds one row per session (with the agent that owns it), streams (sub-agents, background
sessions, topics, outputs), outputs, ideas, hook events, read cursors (change stamp and the
adapter's opaque marker), the hours each session was worked in (`worked_hour`, with `worked_state` saying which sessions are counted), their turn events (`turn`, with `turn_state`), their tool calls by day (`tool_day`, `program_day`, with `tool_state`), the servers and skills each loaded (`context_seen`), the size of each agent's memory by day (`memory_day`), how far the decisions pass has read each session (`decision_state`) and a full-text index.

## Platforms

macOS and Linux share all the code except `src/platform/`, which has the three things that differ:

| | macOS | Linux |
|---|---|---|
| Background service | launch agent `dev.agent-eye.daemon` in `~/Library/LaunchAgents`, run with `launchctl` | systemd user unit `agent-eye.service` in `~/.config/systemd/user`, run with `systemctl --user` |
| Open a URL | `open` | `xdg-open` |
| Desktop notice (due reminders, opt-in) | `osascript`, text as arguments | `notify-send` when installed, else none |
| Copy text | `pbcopy` | the first of `wl-copy`, `xclip`, `xsel` that works |
| Resume and Start (`[board] resume`) | an iTerm2 tab if installed, else a Terminal window (a `.command` file opened with `open`), or the command copied | a window of `xdg-terminal-exec`, `x-terminal-emulator` or `$TERMINAL` when there is a display, else the command copied |

Both service managers are compiled on every OS and tested on every OS; `Manager::current()` is the
one place that picks by the OS. A manager builds the service file and knows its commands; a
`Runner` runs them, and `install.rs` decides when that may happen. It never runs `launchctl` or
`systemctl` for a service folder other than the real one of the account (found with `getpwuid`, not
`$HOME`), in a dry run, or with `--no-service`, so tests and sandboxes cannot touch a real service.
Tests put stand-in programs on a search path.

Starting the daemon never leaves it down. A service that is running from a file that did not change
is restarted in place (`launchctl kickstart -k`, `systemctl restart`), so it runs the newly
installed binary. A changed launch agent is booted out, eye waits until `launchctl print` no longer
shows it (`bootout` answers before the service is gone, and a `bootstrap` that comes too early
fails with 5, Input/output error), and then bootstraps it, trying again a few times on that error.
A service that is not loaded is bootstrapped (systemd: `daemon-reload` and `enable --now`). The
result is checked with `launchctl print` or `systemctl is-active`. What these commands print is
captured and never shown; a failure is reported in one line and `install` exits with an error.

The hooks and the service run eye from where Homebrew or cargo keeps it, when it came from there
(`<prefix>/opt/agent-eye/bin`, which every `brew upgrade` moves along, or cargo's bin folder; see
`install/package.rs`), and eye never copies, relinks or deletes those files. Any other binary is
copied to `~/.local/bin`. The daemon looks at the file it was started from at every tick. When an
upgrade has replaced it (the same new file at two looks in a row), it stops as it does on SIGTERM
(board requests still open get two seconds, and a snapshot, summaries, a night pass, a usage count or a leftovers scan under way get up to a minute to finish) and execs the new binary with the same arguments, in the same process (`daemon/upgrade.rs`).
A stop signal (SIGINT, SIGTERM, SIGHUP) that comes before the exec wins: `agent-eye install` swaps the binary and then restarts the service, and that restart must end the daemon, not hand it to a process with no signal left to answer. The wait for the jobs does not outlast the stop, the daemon stops as on any SIGTERM (two seconds for open board requests, exit status 0), and the service manager starts the new binary. Once the runtime that listened for signals is gone, in the moments before the exec, a stop signal ends the agent runs and the daemon at once, the way it ends a command. A hangup that `nohup` made the daemon ignore is still ignored.

`install`, `uninstall` and `board on|off` print a short summary (`report.rs`): one line for each
area (`agents`, `binary`, `claude`, `codex`, `daemon`, `board`), home paths as `~`, and what the
person has to do next as a `Next:` line at the end. The diff of each changed file is kept as the
detail of its line and printed under it for `--dry-run` and `--verbose`.

## Design rules

- The core does not depend on a particular agent: a second agent is a new adapter, not a change
  to the scanner, board or picker. `tests/agents.rs` proves it with a fake agent. What still names
  Claude Code outside `agents/claude/` is compatibility with what shipped before there were
  several agents: the default of `[agents] enabled`, the `claude` id for stored rows and hooks that
  name no agent (`LEGACY_ID`), and the `--claude-dir` flag and `EYE_CLAUDE_DIR`.
- The agents' own files are theirs and can change with any release: they are read defensively, and
  `eye doctor` says when they stop parsing.
- The hook path stays tiny and silent; heavy work happens in the daemon.
- Reading is incremental and cheap: the picker opens in tens of milliseconds. A session is only
  opened when its stamp moved, and the adapter, which knows its storage (a growing file, a rewritten
  file, a folder, a database), decides how much to read again.
- Local only: the board listens on 127.0.0.1 and checks a token, the Host and the Origin.
