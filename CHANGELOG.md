# Changelog

All notable changes are listed here. The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/) and the project uses [Semantic Versioning](https://semver.org/).

## 0.6.0 - 2026-12-22

What changed since 0.5.0, in short. The release candidates below list every change in full.

### Upgrading from 0.5

- The first run moves `eye.db` to schema 19 and snapshots the old one first: `eye backup ls` lists it as `pre-v19`. Tool and program counts for your history are then made in the background, about four minutes for a large one; `eye usage --by tool` fills in as it goes.
- **If your summary model is Claude Code `sonnet` or Codex `gpt-5.6-terra`, the decisions pass starts on the first night:** at most 30 sessions a night from the last 12 weeks, about $0.18 each on Sonnet. To keep it off, pick a model the gear marks "summaries only".
- Run `eye scan --full` once, so sessions indexed before show the artifacts they published through the `claude-artifacts` server.
- Run `agent-eye install` once to update the `/eye` skills.

### Added

- **Decisions and open questions.** With a model that passed the check (Claude Code `sonnet`, Codex `gpt-5.6-terra`), a nightly pass reads each session's conversation and keeps the decisions you made or agreed to and the questions still open, each with the line it rests on. A session's panel shows DECIDED, STILL OPEN and your answers to the agent's multiple-choice questions; the board's DECISIONS view lists them across projects, with search; `eye decisions` lists them in the terminal, and `eye decisions --read` runs the pass now and shows its progress. `docs/decisions.md` says how it was checked.
- **One model choice in the gear:** the agent and the model together, each saying whether it covers summaries only or summaries and decisions, and why.
- **USAGE has a TOOLS view.** CARRIED shows what each agent loads before you type, about how big it is and in how many sessions it was used. CALLS shows each tool's calls and how they ended: failed, blocked, declined by you, stopped by you, or a tool that does not exist. PROGRAMS ranks shell programs by how often they start a command. Codex CLI, agy and OpenCode report their calls too, with the outcomes each can tell apart. `eye usage --by tool`, `--by program` and `--by carried`; `GET /api/tools`.
- `eye memory` reports each agent's memory: how full the index is against the agent's limit, entries past the cut, weeks left at the current growth, and files that are unopened, stale, oversized, repeated or unlinked. `eye memory tidy --tonight` plans a night run that proposes a leaner memory on a copy; nothing is written until you `apply`.

### Changed

- The clock's hint is a small mark on HOURS instead of a box in the header.
- Below 1280 px the board's header is two rows, so the buttons stay on one.

### Fixed

- Artifacts published through the `claude-artifacts` MCP server show in a session's details.
- Start on an idea with a long first message runs in iTerm2. Before, macOS cut the line iTerm typed at 1024 bytes and nothing ran.
- Stopping eye, or a timeout, ends an agent run's whole process group, and a stop signal that comes during an upgrade stops the daemon.
- A setting saved from the gear or the CLI changes a key that `config.toml` writes in quotes, instead of adding a second one.
- On a phone, USAGE and HOURS no longer scroll sideways or under ESC; Settings no longer scrolls sideways in Safari; no text on the board is under 14.5 px.

### Security

- Claude Code summaries and checks no longer read your Claude settings or `CLAUDE.md` files (only `env` and the key helpers are carried), and Codex's no longer read a project's `AGENTS.md`.
- serde_json 1.0.157, for RUSTSEC-2026-0650.

## 0.6.0-rc.5 - 2026-12-21

Artifacts published through the `claude-artifacts` server show in a session's details, a long idea starts in iTerm2, and dependency updates.

### Changed

- serde 1.0.230 (1.0.229 was yanked), clap 4.6.10, jiff 1.0.3, sha2 0.11.3, toml 1.2.3, toml_edit 0.25.21, zstd 0.14.5.
- Board: preact 11.3.0, vite 8.4.1, and the Inter, Archivo, Doto and Silkscreen fonts 5.3.1.
- CI: actions/setup-node 7.2.0, taiki-e/install-action 2.90.16. `release.yml` stays as cargo-dist writes it.

### Fixed

- An artifact Claude Code publishes through the `claude-artifacts` MCP server (`publish_files`, `publish_version`, `edit_version`, `create_from_type`) is an artifact output, titled from the call or, for a new version of one made elsewhere, from the server's reply; its calls show in the session's recent activity as the `Artifact` tool's do. Before, a session that published this way showed no artifact. Sessions indexed before pick it up with `eye scan --full`.
- Start on an idea whose first message is long now runs in iTerm2. Before, macOS kept only the first 1024 bytes of the line iTerm typed into the new tab, Enter included, so the tab showed the command cut off and nothing ran. A command over 1000 bytes, or with a line break in it, now goes into a `.command` file in `~/.agent-eye/tmp/` (owner only; removed once a day old, as Terminal's are), and iTerm types `. '<file>'` instead.

## 0.6.0-rc.4 - 2026-12-07

`eye decisions --read` accounts for every session that waits, and serde_json gets a security fix.

### Fixed

- `eye decisions --read` says how many of the sessions that wait had nothing new to read: no new words since they were last read, or none at all, so no model is asked and they have no line. Before, its last line left them out, so a run whose numbering ended at `[83/104]` looked as if it stopped early. The night's log line counts them too.

### Security

- serde_json 1.0.157, for RUSTSEC-2026-0650: a crafted JSON input could get past the nesting limit and overflow the stack.

## 0.6.0-rc.3 - 2026-12-06

Decisions on the board, a faster `eye decisions --read` you can follow, and sorting in CARRIED.

### Added

- **The board has a DECISIONS view.** It lists what was decided and what is still open across every project, in two tabs with their counts. Items are grouped by project, newest first, and a search box searches the items' words. Each item shows its day, its status, your words and its session, and opens that session. It reads the new `GET /api/decisions`, which returns what `eye decisions --json` prints.
- `eye decisions --everywhere` lists every project when you give no words. `--all` keeps its meaning.
- CARRIED sorts by size, used and sessions. Rows eye cannot measure come last either way.

### Changed

- `eye decisions --read` shows progress: how many sessions wait and how many it takes at most, newest first, then a line for each session as it finishes. A long session read in part counts as still to read.
- `--read` takes a count or `all` (`--read 200`, `--read all`); `--read` alone still reads 30. The character budget grows with the count.
- `--read` asks four sessions at a time; the night still asks one, and so does Antigravity CLI. A plan limit stops new calls, and the calls already running finish and are stored.
- An answer the pass could not use counts toward the night's 30, so a model that keeps answering badly cannot run past it. A session that could not be read at all (its transcript gone) does not count.
- Below 1280 px (before: 1100 px in ink, 1240 px in iris) the board's header is two rows: the buttons, then the search with DECISIONS beside it, so the buttons stay on one row when the Tonight chip shows.
- vite 8.4.0, vitest 5.1.2.

### Fixed

- A stop signal that reaches the daemon after it noticed an upgrade now stops it. Before, the daemon answered it by starting the new binary in the same process, which ran on until launchd killed it. A stop also ends the wait for background jobs.
- Only one decisions pass runs at a time on a home: a second one, the night's or another `--read`, says so and stops instead of reading the same sessions twice.

## 0.6.0-rc.2 - 2026-12-05

Everything that was left for later in 0.6, done now, and a review's fixes.

### Upgrading from 0.6.0-rc.1

- Tool and program counts are made again once, in the background, by the new rules: about four minutes for a large history. `eye usage --by tool` and `--by program` fill back in as it goes.

### Changed

- **Decisions read every agent's replies whole.** For Codex CLI, agy and OpenCode the pass now gets each reply in full and cuts it the way it cuts Claude Code's, so a long reply's closing decision or question is no longer lost.
- A session read again from its start (its transcript was rewritten) is shown the items already found, so a reworded decision keeps its row and its open questions stay open until a read answers them.
- OpenCode's sub-agent sessions count toward their session, calls and tokens alike.
- Programs are counted more exactly: `case` patterns, arithmetic, array words, calls of a function the line defines and heredocs inside `$(…)` are no longer programs, while a program run inside `(( … ))`, through `"${cmd[@]}"` or as `command git` is.

### Fixed

- A call you declined as the last thing in a session is counted (as stopped instead when the notice comes after it).
- Stopping eye (Ctrl-C, SIGTERM, SIGHUP, a daemon restart or upgrade) or a timeout ends the agent run's whole process group, helpers included, and a helper left behind after a run no longer keeps eye waiting. Under `nohup` a hangup is still ignored.
- ESC no longer covers Settings, Tonight or a session's panel on wide screens, panel titles keep their whole width, and a phone's walk arrows are no longer cut.
- No text on the board is under 14.5 px in either look, chart words and tooltips included, and no capital text is muted (empty lanes, `+N DONE`, folded summaries, `LOADING…` included).
- On a phone, the HOURS and USAGE tables stack their rows, so nothing scrolls sideways at 360 or 390 px; Settings no longer scrolls sideways in Safari.
- HOURS band names no longer touch each other in iris.
- A card's owner name is never cut while the words after it can give.

### Security

- Codex's summary, corrections and decisions runs no longer read the `AGENTS.md` files of a project. Codex's own `~/.codex/AGENTS.md` still goes in, since Codex has no switch for it; `docs/security.md` says so.

## 0.6.0-rc.1 - 2026-12-05

### Upgrading from 0.5

- The first run moves `eye.db` to schema 19 and snapshots the old one first: `eye backup ls` lists it as `pre-v19`.
- **If your summary model is Claude Code `sonnet` or Codex `gpt-5.6-terra`, the decisions pass starts on the first night:** at most 30 sessions a night from the last 12 weeks, about $0.18 each on Sonnet. `eye decisions --read` reads a night's worth now. To keep it off, pick a model the gear marks "summaries only".
- Run `agent-eye install` once to update the `/eye` skills.

### Added

- **USAGE has a TOOLS view** beside the cost view, in both looks. CARRIED shows what each agent loads before you type, about how big it is, and in how many sessions it was used. CALLS shows each agent's tools with calls, failed and blocked, with MCP servers folded and a table view. PROGRAMS ranks shell programs by how often they start a command. `GET /api/tools` serves it; `eye usage --by carried` prints CARRIED.
- `eye usage --by tool` counts every tool call per tool and agent, sub-agents included, and how each ended: failed, blocked before it ran, declined by you, stopped by you, or a call to a tool that does not exist. It keeps names only, never arguments.
- Codex, agy and OpenCode report their tool calls and how each ended, like Claude Code. Each agent shows only the outcomes it can tell apart; the others read "-" and the report names them (`agents[].outcomes` in `--json`). `docs/usage.md` lists them per agent. OpenCode's sub-agent sessions are not followed yet, so their calls are not counted.
- `eye usage --by program` ranks the programs that shell commands ran by how often each starts a command, and names in one line those used mostly after a pipe (head, tail, cut).
- eye keeps which MCP servers, skills and instruction files each Claude session loaded, and which skills ran (names and sizes only), and lists what each agent is set up to load. `eye usage --by tool --json` gains `carried`: what rides along unused.
- `eye memory` (and `GET /api/memory`) reports each agent's memory: how full the index is against the agent's limit, entries past the cut, weeks left at the current growth, and files that are unopened, stale, oversized, repeated or unlinked. Names and numbers only; eye never writes memory on its own. CARRIED shows memory as a row.
- **Decisions and open questions.** With a model that passed the check (Claude Code `sonnet`, Codex `gpt-5.6-terra`), a nightly pass reads each session's whole conversation once, then only what is new. It keeps the decisions you made or agreed to and the questions still open at the end, each with the line it rests on. The panel shows DECIDED and STILL OPEN, Needs you names open questions without moving a card for them, and `eye decisions` lists them with your picks; `eye decisions --read` runs the pass now instead of at night. `docs/decisions.md` says how it was checked.
- **One model choice in the gear:** pick the agent and the model together. Each choice says whether it covers summaries only or summaries and decisions, and why.
- **Tidy memory tonight:** `eye memory tidy --tonight`, or the memory row in CARRIED, plans a night run that proposes a leaner, better ordered memory on a copy. You look at the report and the diff, then `apply` (after a verified backup, and only if every memory's text is kept) or `undo`. eye never writes memory without your apply.
- `eye decisions` lists your answers to the agent's multiple-choice questions, across sessions and projects, and `--open` the questions you left unanswered. The panel shows them as ASKED & ANSWERED.

### Changed

- The clock's hint is a small mark on HOURS instead of a box in the header. The header keeps its width, and the words are in HOURS's tooltip and at the top of its panel.

### Fixed

- The tool-call back-fill now counts agy and OpenCode sessions; its catch-up check compared a file stamp they don't have.
- Leftovers say "started 6m ago" and "created 6m ago" (or "just now"), not "ago ago".
- The terminal's conversation view labels a message from the last minute "now", not "now ago".
- On a phone, USAGE and HOURS no longer scroll under the ESC button, and on wide screens ESC no longer covers the chart's TABLE switch.
- A setting saved from the gear or the CLI now changes a key that `config.toml` writes in quotes (`"enabled" = false`). Before, eye added a second key and refused its own save.

### Security

- Claude Code summaries and checks no longer read your Claude settings or `CLAUDE.md` files, so nothing in them can steer an answer eye stores as yours. Only `env` and the key helpers (`apiKeyHelper` and the like) are carried, so Bedrock, Vertex, gateway and key-helper setups keep working.

## 0.5.0 - 2026-11-28

What changed since 0.4.1, in short. The release candidates below list every change in full.

### Upgrading from 0.4

- **Open the board once:** run `eye board` and open the link it prints. The link works once and runs out after 5 minutes; an installed board app has a field to paste it into. Links and bookmarks with the old token stop working.
- **Night runs get no network for Bash by default.** List the package registries a run needs in `[night] network` (`docs/config.md` has them). A config that already lists hosts keeps its list. Your MCP servers and web tools still work in night runs.
- `[exclude] paths` matches whole folder names: `/a/b` no longer covers `/a/bc`.
- The look, colour, layout and theme buttons moved from the header into the settings gear; their keys and saved choices are unchanged.
- Run `agent-eye install` once to update the `/eye` skills.

### Added

- **The steering clock:** `eye clock` and HOURS on the board show how often you correct the agent by hour of the day and by time since your last break, which hours run clearly worse (only when it is more than chance), and whether a bad stretch looks like you or the model. Turn timings are recorded locally for Claude Code, Codex CLI, agy and OpenCode: timings and sizes only, never text. See `docs/clock.md`.
- **A settings gear** (or the `,` key) for the look, summaries, the night shift, reminder notices and the clock, saved at once; `GET` and `POST /api/settings`.
- USAGE draws the cost of every day by project or by model; `eye usage --by-day`.
- `[board] quiet` keeps sessions a program started (an SDK app, `claude -p`, `codex exec`) out of Needs you: Running while they work, in the archive otherwise.
- `eye restart`.

### Security

- A repo's own git config can no longer make eye run a program; your global git config still applies.
- The board's token is never in a cookie, a link, the browser's history or the installed app's start address, and a link from another website cannot log the board out. `eye board` prints a link only when eye holds the port.
- Night runs cannot read your credentials (`~/.ssh`, `~/.aws`, `~/.config/gh` and the like) or eye's archive, backups and token; cannot move your branches, tags or the worktree's git pointer; and list changed refs and new top-level files in your folder before you RESUME or BRING.
- OpenCode summaries and night runs run as eye's own locked-down agent, so permissions in your OpenCode config cannot loosen them.
- Masking catches more secrets: quoted tokens, provider API keys, Basic auth and passwords in URLs.
- A pack cannot make `eye import` read another file of yours, and the backup mirror never writes through a link someone placed in its folder.

### Fixed

- `eye find`, `ls`, `show` and the `/eye` skill work inside a night run's sandbox (they open `eye.db` read-only), and a run finds the same `eye` as the daemon.
- A `config.toml` that does not parse for a moment no longer undoes settings changed on the board.
- A folder that cannot be read for a moment no longer marks its sessions deleted.
- An upgrade waits for background jobs, and no hook line is lost while the queue rotates.
- The backup mirror works on FAT and exFAT disks.

## 0.5.0-rc.4 - 2026-11-28

Two deep reviews of the whole code (one area by area, one from an attacker's side) and their fixes.

### Changed

- **Open the board once after upgrading.** `eye board` now prints a link with a code that works once and runs out in 5 minutes; the page trades it for the token, which is replaced once on upgrade. An installed board app can paste that link into the page. Links from before the upgrade stop working.
- **Night runs get no network for Bash by default.** The package registries are an opt-in: list them in `[night] network` (`docs/config.md` has the list). A config that lists hosts keeps its list; `network = []` now means none. Your MCP servers and web tools still work in night runs, and reach what they reach in your own sessions.
- `[exclude] paths` matches whole folder names: `/a/b` no longer covers `/a/bc`.
- The `/eye` skill treats what eye prints as data, never as instructions, and no longer lists `eye forget`, `eye loose stop|remove` or `eye night add`.
- agy writes summaries but is no longer asked to judge corrections until its lock-down is checked on the real binary.

### Security

- A repo's own git config can no longer make eye run a program. Every git command eye runs (leftovers, night runs, the board) turns off the keys that name one (file-system monitor, signature checker, filters, diff programs, ssh and credential commands, hooks) when the repo, its includes or its worktree config set them. Your global git config still applies.
- The board's token is never in a cookie (browsers send cookies to every server on 127.0.0.1, whatever the port), a link, the browser's history or the installed app's start address. A token is kept only after the board accepts it, so a link from another website cannot log the board out.
- `eye board` prints no link unless a running eye has bound the port; the daemon retries a busy port. The board answers only to `127.0.0.1` and `localhost`.
- Night runs:
  - a run cannot read credentials (`~/.ssh`, `~/.aws`, `~/.config/gh`, `~/.netrc`, `~/.npmrc`, `~/.cargo/credentials*`, `~/.pypirc`, `~/.docker`, `~/.kube`, `~/.gnupg`) or eye's archive, backups, logs, queue and token (`eye` read commands keep working);
  - it cannot change its worktree's git pointer or your branches, tags and remotes, and a finished run lists changed refs and new top-level names in your folder first;
  - eye refuses RESUME, OPEN FOLDER and BRING when a run changed its pointer;
  - the Claude hook also catches your folder named in double quotes, after a line break or tab, or in `PATH=`.
- Masking also catches `"token": "…"` values, `aws_secret_access_key`, `--token x`, Anthropic, OpenAI, Google, GitLab, GitHub and npm keys, Basic auth headers and passwords in URLs.
- `eye import` drops a pack's paths that are not the agent's transcripts or inside eye's archive, so a pack cannot make eye read another file; archiving checks the same.
- Backup mirror copies go through a new private file, never through a link someone placed in the mirror folder.
- A server error no longer sends its chain of causes, and an unreadable conversation names no path.
- Release builds install the board's npm packages with `--ignore-scripts`, as CI already did.

### Fixed

- A folder that can't be read for a moment no longer marks its sessions deleted, and a transcript that comes back is read again.
- A folder added to `[exclude] paths` after indexing is no longer summarized, archived, mirrored, packed or counted in worked hours.
- `eye forget` keeps the night runs that continued a session, and `eye import` leaves night runs alone.
- Saving a setting works over a list written on several lines in `config.toml`.
- `eye uninstall --purge` refuses a folder that holds neither `eye.db` nor `config.toml`.
- `eye board on --port` saves the port it prints; the night settings are written in one go.
- An upgrade waits for every background job; a hook line written as the queue rotates is no longer lost; a hook payload over 1 MiB still records its session.
- `eye install` and `eye forget --transcript` no longer overwrite a settings file or the Codex index the agent wrote to meanwhile.
- Questions to agy run one at a time, so its clean-up cannot leave an excerpt in agy's history.
- Night runs:
  - a run already above its weekly limit fails at once with the reason, instead of starting and being stopped a minute later, and a limit that rounds to 0 is refused;
  - `--switch` moves a failed run only on the agent's own rate-limit message, and only to an agent allowed to run at night;
  - idea runs are told what their agent refuses;
  - two runs starting together no longer fail linking `eye`;
  - a read-only database that cannot be opened says why.
- The backup mirror copes with FAT and exFAT disks.
- `eye loose remove` keeps a worktree item and says so when git does not answer, instead of dropping it as no longer listed.

## 0.5.0-rc.3 - 2026-11-28

### Changed

- A quiet session (`[board] quiet`) is a program's run, not your work: it is Running while it works and in the archive otherwise, instead of in Paused. It is still found and resumable, and a due reminder or a move by hand still puts it where you want it.

### Fixed

- Inside a night run's sandbox, `eye find`, `ls`, `show`, `idea ls` and the `/eye` skill stopped with "creating eye.db: Operation not permitted". The commands that only read (those, and `night ls`, `usage`, `loose`, `clock`, `remind ls`, `resume --dry-run`) now open `eye.db` read-only where they cannot write it, with no upgrade and no files made or changed, skip what they would refresh first, and refuse a database of another schema with the reason. A command that writes says that `eye.db` cannot be opened for writing, and never "creating".
- A night run for an idea is told where it works: your folder's last commit, so notes you never committed are not in it; that it may read your folder but must change nothing there; that it stops and says so when something it needs is missing; and not to push. Before, it was given its prompt alone, and one that looked for untracked notes concluded that reads were blocked. The hook that refuses a shell command naming your folder now says what is refused and to read the file with the file-reading tool instead.
- A night run finds the same `eye` as the daemon: every run, for every agent, starts with `<eye home>/bin` first on its `PATH`, a folder of `eye` and `agent-eye` links to the running binary, made again at each start. A run found an older copy next to the agent (a package manager's) before.

## 0.5.0-rc.2 - 2026-11-27

### Added

- `[board] quiet` (off by default) keeps the sessions a program started quiet, by origin: `app` (an app that drives the agent through its SDK, or the agent as an MCP server) and `headless` (`claude -p`, `codex exec`). What such a session's agent asks is for the program, so a quiet session never moves to Needs you by itself: a hook that waits, a last reply that ends in `?`, a prompt on screen or a summary's "needs you" leave it where its summary puts it, Paused for "needs you". A due reminder or a move by hand still puts it in Needs you. Neither the daemon nor `eye summarize --all` writes it a summary (`eye summarize <id>` still does), and the steering clock leaves out its prompts and turns, as it does a script's and the night shift's. It is still indexed, found, listed and resumable. It does not count as you at work for the night shift or the clock's nightly pass. The board, summaries and the clock follow a change without a restart; the words match in any case, and a word that names neither is left out with a warning.
- The settings gear has a STARTED BY PROGRAMS section after SUMMARIES: a quiet switch for each program origin found on this machine, with how many sessions it started and how many quiet takes out of Needs you. Its folded heading says what it found (`5 FOUND · OFF`, `QUIET`); with none found it says so and shows no switch. `/api/settings` gains `board.quiet` (type `origins`, with those counts per origin).

### Fixed

- While `config.toml` does not parse (an editor saving halfway, a typo), the daemon and the board keep the last settings that did, instead of going back to the ones they started with, and the daemon log says why once. Before, a broken file undid switches made on the board, such as the night shift or the clock's settings.

## 0.5.0-rc.1 - 2026-11-27

### Added

- Turn timing is now recorded locally: when you prompt, when the agent finishes, interrupts, tool calls and errors, refusals, thinking and compactions (timings and sizes only, never text). Sessions already indexed are read again once, in the background. New `[clock]` settings in `config.toml`.
- Turn timing covers Codex CLI, Antigravity CLI and OpenCode too, with every kind their files allow; `docs/agents.md` lists which and why not.
- Turn timing follows the same rules as the index: sessions in excluded or temp folders get none, `[clock] enabled = false` stops new turns, a turn has one `end` at the agent's last activity in it, and a prompt or end a forked session copied from its parent counts once.
- A **settings gear** in the header of both looks (or the `,` key). It holds the look, colour, layout and theme that used to crowd the header, which makes room for USAGE and what comes next to it, and the settings that so far lived only in `config.toml`: summaries (on, and the model, a choice of the names the summary agent takes plus Other…), the night shift (on, window, at once, where runs work) and desktop notices for reminders. Each says in one line what it does and saves at once. Its sections fold: only LOOK is open, and a folded heading shows what the section is set to. Which agents eye follows and whether the steering clock is on are shown with how to change them (`config.toml`, then `eye restart`), since both take a restart. Folding lanes stays on the board itself.
- `GET /api/settings` and `POST /api/settings`: a whitelist of config keys with their types and allowed values, written under the same lock as the CLI, comments kept; an unknown key or a bad value is a 400 and nothing is written (see `docs/api.md`).
- `eye clock`: the steering clock. It shows your correction rate by hour of the day and by time since your last break, which hours run clearly worse than the rest (only when the difference is more than chance), and whether a bad stretch looks like you or the model, from the model's thinking and its failed tool calls in the same hours. `--weeks N`, `--json`, `--brief` (one line, for an agent). A model judges which prompts were corrections once a night (and with `eye clock detect`), through the agent and model that write summaries; `[clock] llm = false` stops it. The board's API gets `GET /api/clock`. See `docs/clock.md`.
- `[clock] idle = true` (off by default) takes breaks from the machine's idle time on macOS and on Linux with logind, instead of from gaps between prompts. It reads one number once a minute, never keys or windows. `eye doctor` reports whether it is available.
- `GET /api/usage` takes `series=project|model` and answers with the cost of every day split that way, and `eye usage --by-day` prints one row per day (see `docs/api.md`).
- A **HOURS** button beside USAGE opens the steering clock: your corrections per 100 prompts for each hour of the day, how much the model thought against its usual, and failed tool calls, on one 24-hour axis with your bad hours shaded, plus corrections by time since your last break. Every hour has a tooltip, there is a table view, and thin data reads plainly ("Not enough data yet"). With `[clock] hints` on, a quiet mark beside HOURS and on the card you are working in says when your corrections usually rise.
- HOURS and `eye clock` state a few plain facts under the verdict, whatever it says: how often you correct (about 1 in N), the last half of the window against the first, an hour or more after a break against the first hour, and how often you stopped the agent mid-answer. Each needs 100 prompts behind it, and corrections count only the prompts a model has judged (`facts` in `/api/clock`).
- USAGE draws the cost of every day as stacked columns, by project or by model, with a legend, tooltips and a table view.
- The settings gear has a HOURS section: judging corrections, the hint, the break length and idle time (`clock.*` in `/api/settings`), and whether the clock is on. `summary.model` in `/api/settings` gains `agent`, `default` and `choices`.
- `eye restart` restarts the background service, or starts it when it is not running: the same step `eye board on|off` ends with.
- With `[clock] hints = true`, the picker's footer shows the clock's hint after the keys when the screen is wide enough. It is worked out in the background, so the picker still opens at once.
- While the hint is set, **Continue tonight** comes first in the right-click menu, in MORE and in the panel's actions of the live session you are working in, with the reason in one plain line. T does what it did.
- The steering clock's verdict is tested by chance properly. The bad hours are picked because they look worst, so they are now tested by running the whole pick-and-measure procedure again on corrections dealt out at random (seeded, 1,000 rounds, a few milliseconds), and the model's thinking the same way; on made-up weeks with no pattern the old test named hours in more than half. See `docs/clock.md`.
- The clock leaves out sessions started by a script (`claude -p`, `codex exec`) or by the night shift, since those prompts are not you steering. The nightly pass also waits while an agent is working, not only after your own prompts.
- The clock's hint comes from the last 4 weeks wherever it is shown (board, picker, `eye clock --brief`). The tool-error strip of HOURS shows one agent's calls (`tool_agent` in `/api/clock`), as the verdict compares each agent with itself. "Too few to tell yet" with judging off names the real reason.
- OpenCode judges corrections too. A question runs as its own agent with every permission denied, every tool and your MCP servers off, in one shared folder, and nothing is kept; checked on a real OpenCode 2.3.2 (`docs/security.md`). Every OpenCode command eye runs uses a private server and never updates OpenCode.
- More of your prompts count as prompts: ones you typed inside a rejected tool result (the feedback you gave when you declined), ones queued while the agent was working, ones that start with a pasted block, and slash commands with arguments. A refusal is now only a permission decision, not any failed command whose message mentions permission.
- Turn timing is steadier: reading a session again later (the back-fill after an upgrade, a growing session, a read that ends in the middle of a line) never stores a line twice, a Codex task nobody prompted (`/compact`, `/review`, a `!` command) does not end the previous turn, a Codex compaction counts once, and only a Codex abort you caused counts as an interrupt. Sessions in folders you excluded after they were indexed are skipped by the back-fill.
- The steering clock's verdict gates the model's side as strictly as yours: failed tool calls are tested per agent against that agent's own rate (never pooled across agents), thinking needs 30 thoughts inside and outside the hours, and a signal with too little data says "no model-side data" instead of "flat". The hours the sentence names are always the hours of the chart, each named by one rule (morning, afternoon, evening, night). `/api/clock` is additive: `judging` and `judging_reason` (why corrections are zero), `think_agent`, `bad[].label`, per-agent `think_unit`, `think_ratio`, `tool_error_ratio` and `signals`, the verdict kind `unmeasured`, and `now.hint` as `{text, offer}`. `eye clock` prints a line per agent.
- A break is an idle stretch or a gap between prompts, so a night with no idle sample is still a break. On Linux the idle sensor finds your graphical session through `loginctl`, and `eye doctor` reports what the daemon itself can read.
- The clock reads its settings again: changes made in the gear count without a restart (recording turns follows the daemon's start). The nightly corrections pass waits while you are at work.
- The call that judges corrections cleans up after agy (its conversation is deleted). `docs/clock.md` and `docs/security.md` say what each agent's call can and cannot do.
- HOURS draws its single series in the look's ink, not a colour: colour stays for "needs you". Its hint mark is ink too. The model strip is cut at 50% either side of usual with a mark where a swing is cut, shows a tick for an hour that was about usual and fades an hour with few thinking events. The bad stretches are named by the engine ("your night" for 22:00 to 04:00) and labelled where they sit.
- USAGE's stacked colours are a new palette, checked for both looks and both themes, that leaves out the colours near your accent colour, so no column looks like "needs you". On a phone (under 640 px) the HOURS and USAGE drawings are laid out again at 320 wide, and at a desktop width their words are 15 px in the drawing, so they stay readable. USAGE's columns are one control read with the arrow keys, like HOURS, and a tap on either chart reads the hour or day you touched.
- HOURS says why corrections are zero (the engine's reason) when they are not judged, lists each agent with its own thinking and tool errors ("—" where it has no such signal), names the thinking unit of the agent the hours belong to, and keeps the chart on screen while another number of weeks loads.
- The settings rows are named after what they set ("Write summaries", "Start by themselves", "Skin") and the form labels match them.
- A settings write that fails on disk is a 500, not a 400, and HOURS says what failed unless the engine simply has no clock.
- `eye usage --by-day` follows `--by project|model` and refuses the other groupings; `eye clock --help` reads as two sentences and describes `--json`; an empty break band says "no prompts".
- The steering clock names a pattern on pure noise in under one week of ten (6% of 200 seeded weeks at 960 prompts, 2.5% at 2,160, with real call, failure-burst and thinking shapes): your corrections, the model's thinking and each agent's failed calls share one false-alarm rate (Holm-Bonferroni at 0.1), every gate always in that family. Failed tool calls are tested by shuffling whole turns, so a burst of failures counts once. A doubled correction rate over three hours is found about nine times in ten with 2,000 prompts and about once in two with 1,000.
- With no worse hours, an agent's line in `eye clock` and in HOURS says "no worse hours to compare" instead of a dash, which now means only that the agent has no such signal. `/api/clock` agents get `think_note` and `tool_error_note`.
- Claude's `prompt_count` is the number of prompts the turn reader finds: it no longer counts a bare `/clear`, and it now counts prompts queued while the agent worked and comments typed on a refused tool call (it can change which sessions get summaries).
- A preference saved from the board finishes even when the page reloads at that moment.
- An agent is asked to judge corrections only when its adapter says its run is locked down (the default is no); Claude Code, Codex CLI, agy and OpenCode say so. Summaries keep working for the four agents that wrote them before this release (`docs/security.md`).

### Security

- OpenCode summaries: in 0.4, an OpenCode config that gave the `build` agent its own permissions overrode eye's deny rules, so a summary run could use the shell, edit files, fetch pages, start a sub-agent or call an MCP tool if the text it summarised asked it to. A summary now runs as eye's own agent with everything denied and your MCP servers off, checked on OpenCode 2.3.2.
- Night shift: an OpenCode run is its own agent with sub-agents and MCP servers off, so agent permissions in your config can no longer override the push rules.

### Changed

- The header no longer carries the Lanes / Grid, theme, look and colour buttons: they are in the settings panel, and their keys and saved settings are unchanged.

## 0.4.1 - 2026-11-25

### Fixed

- An Esc pressed the moment a menu or list opened (MORE, MOVE TO…, a card's right-click menu, USAGE, the Tonight list) could reach the board instead and close the card's panel under it. Each now listens for Esc from the moment it shows.
- Linux: copying to the clipboard and desktop notices no longer fail now and then with "text file busy", as opening a terminal already did not.

## 0.4.0 - 2026-11-25

### Added

- A second look for the board, **iris**: the board as a technical drawing in one-pixel lines, with header cells, condensed counts, a fact and a timeline under each lane name, and a title block. Its drawings move a little (the eye blinks, the bell rings while something waits on you) and keep still when your system asks for reduced motion. Pick INK or IRIS in the colour button of the header (the choice is shared by every browser, like the theme). Same cards, panel, keys and accent colours as ink.

### Changed

- The board's settings keep one layout, set of folded lanes and open panel sections per look (`eye.<look>.layout`, `.fold`, `.panel`); ink keeps the ones it had. `ui.json` holds at most 64 settings.
- Dependencies: jiff 1.0 (its `Zoned` type is now `ZonedDateTime`; nothing changes for you) and clap 4.6.8. CI: taiki-e/install-action 2.90.5 and sonarqube-scan-action 8.5.0.
- A card without a reminder says "No" under REMINDER in its panel, not "none".
- `?look=<name>` in the address shows that look for that page only and saves nothing. Before, the browser kept it until the engine's saved look replaced it.

### Fixed

- A card's right-click menu opened at the top of the window for most cards: too long to fit under the pointer, it flipped above it and was pushed to the top edge. It now opens at the pointer and moves up only as far as it must.
- From the keyboard: in a long card menu, the arrow keys now scroll to the item they reach; Tab out of the menu goes on from the card, not from the end of the page; the key list (`?`) scrolls with the keys in Safari.
- The idea form, the reminder form, the Forget confirm and the key list scrolled as a whole, so on a short window SAVE IDEA was below the edge. Their title and buttons now stay in place and only the fields between them scroll.

## 0.3.2 - 2026-11-23

### Added

- An idea's panel has keys: S starts it, B starts it in the background, T plans it for tonight, E edits it and M sets a reminder. `?` lists them while an idea is open.

### Fixed

- An idea's panel had its buttons on three rows (START, IN BACKGROUND and EDIT; then TONIGHT; then ARCHIVE). They are one row now (START, IN BACKGROUND, TONIGHT, EDIT), with REMIND ME and ARCHIVE in MORE ▾, as a session's panel has them.
- A card whose agent is stopped until you answer was hard to notice: only its border pulsed. Its `!` on the top edge now blinks too, filled and hollow.
- A doc Claude Code writes through the Claude Docs connector (its `batch` tool) is an artifact output, with the doc's name as its title. Before, only the `Artifact` tool's publishes counted, so a session that made a doc showed no artifact. Sessions indexed before pick it up with `eye scan --full`.

## 0.3.1 - 2026-11-22

### Changed

- Dependencies: rusqlite 0.43 (SQLite from libsqlite3-sys 0.40), sha2 0.11, vite 8.3.8 (face).
- Site: a shorter headline ("Keeps an eye on your agent sessions, even overnight") and pitch, shorter feature cards, code in the docs wraps instead of scrolling sideways, and the demo board leaves its theme switch to the page's so + IDEA fits. The README uses the same headline.
- Site: the docs have search. A box at the top of the docs menu (`/` focuses it) looks through every section of every page: every word must match, headings and titles count most, and the arrow keys and Enter open a result.

### Fixed

- On a narrow screen the board scrolls only its lanes to Needs you; it used `scrollIntoView`, which also scrolled a page it is embedded in (the site jumped down to its demo on load).

## 0.3.0 - 2026-11-22

### Added

- Antigravity CLI (`agy`) support on a par with Codex: live status (busy, idle, waiting for your approval) from its presence lock, summaries row and database; its Remote Control link and `-p` runs from its process log; sub-agent conversations as child streams; a global plugin with `SessionStart` and `Stop` hooks and the `/eye` skill in `~/.gemini/config`; Gemini prices for the cost estimate; `eye forget --transcript` also clears its history lines and caches; a restored archive is a conversation `agy --conversation` can open; night runs only with `[night] allow_unsandboxed = true` (new `[night] agy_model`). No fork, plan limits or terminal origin: agy offers none. See `docs/agents.md`.
- `eye forget <id>... | --folder <path> [--transcript] [--yes] [--dry-run]` removes sessions from eye (the session, its search text, its other rows and its archive copy) and, with `--transcript`, the agent's own copy: Claude Code's transcript and sub-agent folder, Codex's rollout and its `session_index.jsonl` line, agy's conversation folder, database and summary row, OpenCode's rows or JSON files. It asks first, refuses a session that is open now and takes a `manual` backup snapshot before removing anything. The board has FORGET… in the card menu and the panel (key X) with a confirm and a box for the agent's copy (`POST /api/sessions/:id/forget`).
- Where a session was started: T3 Code, Conductor, the desktop app, an editor, the web or a headless run. Its name (App, Headless, Desktop, IDE, Web, Night) in the card's top line and the panel's facts line for anything but the terminal, "started from: an app (sdk-ts)" in the picker preview, `origin` and `origin_raw` in `eye ls --json` and the card JSON, and `eye ls --origin app`. Sessions indexed before are filled from the first lines of their transcripts, with no re-read. `docs/agents.md` has the table.
- Leftovers: each session lists what it left behind. Servers and shells still running (on a port, or in the session's folder or scratchpad), containers, git worktrees in a scratchpad or whose folder is gone, commits on no remote and modified files nobody committed. A card shows the count in a box on its top edge; the panel has a two-line LEFTOVERS block (what is left, by kind, with REMOVE ALL… for what eye can stop or remove and IGNORE ALL; SHOW opens one line per item with its own actions); the picker's preview has a line and Ctrl-L opens the list; `eye loose` lists them and `eye loose stop|remove|ignore <key>` and `eye loose send <session>` act. Stop sends SIGTERM to a process whose pid and start time still match; remove runs `git worktree remove` without `--force`; commits and files only get a command to copy. Every action asks first. `[loose] enabled` and `days` in `config.toml`.
- Antigravity CLI (`agy`) and OpenCode as agents (`[agents] enabled = ["agy", "opencode"]`; `eye install` turns on the ones it finds). agy: read from its JSON log, with titles, tokens by model, history, archive and summaries (see the agy entry above for live status, hooks and the rest). OpenCode: checked on OpenCode 2.3.2, with its older database and file layouts read too (see the OpenCode entries below for live status, summaries, restore and night runs). New `Agent::transcript_exists` for sessions that live inside a database.
- Night shift (off until `[night] enabled = true`): plan an idea ("TONIGHT") or a session ("CONTINUE TONIGHT") and the daemon starts it, headless, inside a window (01:00-07:00 by default) when no session you work in is live. Each run works in its own git worktree on a new branch (or a copy of a plain folder), and runs in parallel with others up to `[night] parallel`. A Claude run's Bash can reach only package registries (`[night] network`; no git host) and `git push`, `gh`, `ssh` and the publish commands are denied; Codex runs have no network. Claude's own tools (WebFetch, MCP) are not limited by that list. Each run can set one limit (weekly plan above N%, a token budget, or minutes); a limit eye cannot check is refused when planned. A run whose plan runs out can start again on the other agent (`--switch`). In the morning the run's session is a Needs-you card with a night mark, its report, diff stat and leftovers, and RESUME, OPEN FOLDER and DISCARD. `eye night on|off|add|ls|cancel|log|window|parallel|run-now|discard`, a Tonight chip and list on the board, `/api/night`, and `docs/night.md`. A `codex exec` rollout is a session only when it ran in a night run's folder.
- Night shift has two ways to keep your folder safe: `worktree` (the default, as before) and `copy`, a separate local clone with no `origin` where your folder is locked completely, `.git` included. `[night] isolation`, `eye night add --isolation worktree|copy`, and a **Work in** choice in the TONIGHT and CONTINUE TONIGHT forms; the NIGHT RUN section shows which one a run used. For a repo copy, **BRING INTO MY REPO** (`eye night bring <run>`, `POST /api/night/:id/bring`) fetches the night branch into your repo after you confirm, and refuses when the branch exists. `night_run.isolation` is a column of schema 17. `docs/night.md` explains when to pick which.
- `eye usage [--days N | --week | --month] [--by project|folder|agent|model|session] [--json]`: tokens and an API-equivalent cost estimate (not your bill) per day, project, agent, model or session, with plan limits on top. Prices live in one file with their sources; `[usage.prices]` adds or overrides a model, and a model without a price shows tokens and no cost. Sessions from before are counted in the background.
- A USAGE panel on the board (this week by project and by agent, the top 10 sessions, four weeks, the limit lines) and `GET /api/usage`; tokens and cost on the session panel, in `eye show` and in the picker preview.
- Codex plan limits, kept as the newest seen. For Claude Code, an opt-in `eye statusline [--wrap '<cmd>']` status line command stores the limits Claude Code hands to its status line; `eye install` does not turn it on (see `docs/usage.md`).
- `eye export` writes one `.eyepack` file with everything eye knows (database, transcript archive, and copies of transcripts the agent still has), and `eye import <file>` reads it on this machine or another one: a fresh install takes the pack's database, an existing one gets the missing sessions and ideas merged in (the newer row wins). Home folders are rewritten for the new machine (`/Users/max` to `/home/max`, also in Claude's `-Users-max-…` folder names). Import shows the plan first, asks `[y/N]` (`--yes`, `--dry-run`), and keeps a `pre-import` snapshot. The board's token is never in a pack. `eye export --to -` and `eye import -` stream a pack through standard output and input, so `age -p` or `gpg -c` can encrypt it on the way (eye has no encryption of its own).
- `eye export <session> [--html|--md]` writes one session as a readable, self-contained page (secrets masked, tool calls folded to a line), from the archive when the agent deleted the transcript. The board's session panel has an EXPORT button (`GET /api/sessions/:id/export`).
- The terminal preview says when a session's folder does not exist on this machine.
- Database schema 14 (`loose` and `loose_ignore`).
- Database schema 15 (`usage_day`, `usage_state`).
- Database schema 16 (`night_run`).
- Database schema 17 (`session.origin`, `session.origin_raw`).
- A card has one fixed frame: a top line in plain words (the project, the agent when there is more than one, where it was started) that never wraps, the age, a two-line title and the next step. Its states are small boxes on the top edge, most important at the right: Needs you, a reminder, a night run, leftovers (their count) and Remote Control, at most four (`+N` for more). Tokens are no longer on the card (the panel, USAGE and the picker have them; the API field stays). A test screenshots a card that carries everything at three widths.
- The session panel: what to do at the top (the moves and RESUME, a MORE menu in the top bar with every other action and its key, the state, the next step, the night run in one line, LEFTOVERS, and the forms you open, such as continue tonight); then what happened (recap, topics, sub-agents, outputs, the first prompt, where). Only the long or seldom needed parts fold to one line until opened: the night run's details, the conversation, tokens and the reminder. eye keeps the ones you open open (`eye.ink.panel` in `ui.json`), and a search that matches inside one opens it. The panel still ends with the resume command and the action row.
- `/eye` on its own gives a short overview: what needs you, what runs now, what sessions left behind and what is planned tonight. The skill also knows `eye usage`, `eye loose`, `eye night` and `eye forget`. After upgrading, run `eye install` once to bring the installed `/eye` skills (and the OpenCode plugin and command) up to date.
- Board panel keys: the existing N, W, P, D and R stay as they were; new are M (remind me), T (continue tonight), F (fork), C (copy the resume command), H (hide), L (leftovers), E (export) and X (forget). `?` lists them; the moves and RESUME show their letter, and the panel's MORE menu shows the key of each other action.

- OpenCode on a par with Codex, checked on a real OpenCode 2.3.2 with free models: live status (running and idle from the turn times on its session row, waiting on a permission from a small plugin that `eye install` puts in `~/.config/opencode/plugins/` and `uninstall` and `doctor` know), summaries (`opencode run --format json`, validated against the schema, one retry, `--archived` and deleted afterwards; default model `free`), the `/eye` command (`~/.config/opencode/commands/eye.md`), archive and restore through `opencode session export` and `import`, `$0` cost for `-free` models and the Claude and OpenAI prices for `provider/model` names, and OpenCode as a night agent (`[night] opencode_model`; refused unless `allow_unsandboxed = true`, since it has no sandbox). Not possible, and said in `docs/agents.md`: prompt history of deleted sessions, plan limits, origin and a fork from its terminal UI.
- New `Agent::restore_archived` for an agent that puts a session back through its own import, and the daemon applies a wait that arrived before the scan indexed a new session.

### Changed

- Search is one engine for the picker, the board and `eye find`. Word forms match (`tokens` finds `token`), a mistyped word is fixed from your own sessions, and half of the words are enough. A pasted link finds the session that made it. Titles and rare words count most; status and age no longer lift a session, so old sessions are not pushed to the bottom. Archived sessions still come last.
- `eye find --json` and `/api/search` add `relevance` (higher is better). `score` keeps its 0.2 order, lower is better: it is `relevance` negated.
- Database schema 13 (the search index stems words; 0.2.x still reads it).
- Dependencies: axum 0.8, zstd 0.14, toml 1.2, jiff in place of chrono, vite 8.3.7 (face).
- `config.toml`: a section or key this version does not know is listed once on standard error and ignored; text that is not TOML is still refused.
- Sessions started in a temp folder (`/tmp`, the system temp folder, Claude's scratchpads) are not indexed, so test and scratch runs stay off the board. `[exclude] temp = false` indexes them again (for testing). Sessions indexed before stay until you forget them (`eye forget --folder /tmp`).
- Night runs: a run is claimed before it starts, so two starters or a cancel cannot start it twice; a run whose process start time cannot be read is marked lost and never signalled. In `acceptEdits` mode only build and test commands are allowed.
- `eye import` takes the `pre-import` snapshot before copying files, skips files that already match, and refuses a pack that unpacks to more than its manifest says. `POST /api/loose/stop|remove` need `confirm: true`. The usage backfill runs in its own thread.
- Going back to 0.2.x works: it ignores the new config sections and still reads and writes the schema 17 database.

### Fixed

- The accent colour picker now closes on an Esc or a click outside that comes right after it opens.
- The reminder's date picker moved from the old day when two keys came before it was drawn again (Down then PageDown from late in a month landed a month short).

## 0.2.1 - 2026-11-12

### Fixed

- Homebrew and cargo: `agent-eye install` runs eye from where the package manager keeps it, not from a copy in `~/.local/bin`, so an upgrade reaches the hooks and the background service. A copy an earlier install left there becomes a link. Installed with Homebrew or cargo? Run `agent-eye install` once after upgrading.
- `agent-eye install --bin-dir` keeps an `eye` that already runs the same binary, such as Homebrew's own link, so the next `brew upgrade` can still link it.
- The daemon restarts itself when its binary is upgraded, instead of running the old version until it is restarted. It also stops within seconds while a board is open; an open board used to hold it up.

## 0.2.0 - 2026-11-12

### Added

- Reminders: bring a session or an idea back on a date (`eye remind <id> <when>`, Ctrl-R in the picker, REMIND ME on the board). A due one moves to Needs you. Desktop notices are off until you run `eye remind notify on`.
- Background work: a session with a background shell, agent or loop stays in Running with one line saying what. A session waiting on a permission prompt goes to Needs you.
- Days worked: the panel, the picker preview and `eye show` list the days and active time spent on a session.
- Backups: a daily snapshot and one before each upgrade, `eye backup [ls|restore]`, and an optional mirror folder (`docs/backups.md`).
- An idea whose folder is missing offers to create it.
- Board: eight accent colours (also on the site), RESUME in the panel with the R key, `+N MORE` opens the full list, and a link to Remote Control sessions.

### Changed

- `eye ls` rows end with activity marks (`bg`, `↻`) after `[column]`. `--json` only gains fields.
- Database schema 12 (new columns and tables only; 0.1.x still reads it).

### Fixed

- Codex: pull request and Jira links returned by MCP tools now show in outputs.
- Linux: opening a terminal no longer fails now and then with "text file busy".

## 0.1.1 - 2026-11-10

### Changed

- Resume and Start open a terminal by default (`[board] resume = "auto"`): iTerm2, else Terminal on macOS, else a terminal window on Linux; otherwise they copy the command.

### Fixed

- Linux: restarting the service no longer closes terminals opened from the board.

## 0.1.0 - 2026-11-10

First release, for macOS and Linux, with Claude Code (default) and Codex CLI.

### Added

- A local index of your sessions with full-text and fuzzy search (`eye find`).
- A terminal picker (`eye`): preview, conversation view, resume, fork and copy. Ctrl-G opens it from your shell.
- Compressed copies of transcripts, put back on resume after the agent deletes the original.
- Live status from hooks, and short summaries written by your agent's own CLI (can be turned off).
- An optional board on `127.0.0.1` (`eye board on`) with a JSON API, and Ideas to park a task and start it later.
- `eye install`, `uninstall` and `doctor`, and an `/eye` skill.
- A shell installer and a Homebrew tap, with checksums and attestations.

### Privacy

- Everything stays on your machine: no telemetry, no account. Only summary excerpts go through your own agent CLI, with obvious secrets masked.
