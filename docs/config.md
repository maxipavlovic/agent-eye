# Configuration

Settings live in `~/.agent-eye/config.toml` (or `$EYE_HOME/config.toml`). eye writes the defaults on
first run and reads the file on every start; the file is private to you (mode 0600). A key you leave
out keeps its default, so an old file keeps working. The board and the daemon read the file when
they start: after a change, run `eye restart`. The night shift, reminders, the steering clock and
`[board] quiet` are read again as they run, so a change to those counts without one (each section
says so).

## `[agents]`

| Key | Default | Meaning |
|---|---|---|
| `enabled` | `["claude"]`; `eye install` sets it to the agents it finds | The agents eye follows, in order: `"claude"` (Claude Code), `"codex"` (Codex CLI), `"agy"` (Antigravity CLI), `"opencode"` (OpenCode). The first is the default agent (new ideas start in it, summaries are written by it). A config that has no `enabled` key means Claude Code only, so older files keep working; `install` fills the key in from what is on the machine, and mentions an agent it finds that the key leaves out. `[]` turns every agent off: eye still runs, with an empty board. An id nobody registered is reported by `eye doctor`. |
| `[agents.<id>] dir` | the agent's usual folder | Where that agent keeps its files, for example `[agents.claude] dir = "/Volumes/work/claude"`. A leading `~` is your home folder. For Claude Code the environment variable `EYE_CLAUDE_DIR` beats this key. For Codex CLI this key beats `CODEX_HOME`, which beats `~/.codex`. For Antigravity CLI the folder is `~/.gemini/antigravity-cli`. For OpenCode this key beats `$XDG_DATA_HOME/opencode`, which beats `~/.local/share/opencode`. |

Sessions and ideas of an agent that is not enabled are left out of every list. They stay in the
database and come back when the agent is enabled again.

## `[summary]`

| Key | Default | Meaning |
|---|---|---|
| `enabled` | `true` | Write the state and next step of quiet sessions. `false` turns summaries off completely, and with them the nightly corrections check and the decisions pass; nothing is sent anywhere. |
| `agent` | `""` | The agent that writes summaries, for example `"codex"`. Empty: the first enabled agent. It must be enabled. The summaries count against that agent's plan. The same agent and model run the nightly corrections check and the decisions pass. The settings gear picks the agent and the model together from one list of pairs. |
| `model` | `""` | The model name handed to that agent. Empty: the agent's own cheap model, `haiku` for Claude Code, `gpt-6-luna` for Codex CLI, `gemini-3.8-flash-low` for agy and `free` for OpenCode. Model names belong to an agent, so change this when you change `agent`; an account that has no `gpt-6-luna` needs a model it has here. The nightly pass that reads whole sessions for decisions and open questions (`decisions.md`) runs only with a pair that passed its check: `agent = "claude"` with `model = "sonnet"`, or `agent = "codex"` with `model = "gpt-5.6-terra"`. With the default it is off. |
| `quiet_minutes` | `10` | A session is summarized after this many minutes without activity (or when it ended). |
| `concurrency` | `2` | How many summaries run at the same time. |
| `auto_days` | `3` | The daemon only summarizes sessions that were active within this many days (`eye summarize` can do older ones). |

## `[user]`

| Key | Default | Meaning |
|---|---|---|
| `name` | `""` | The name older summaries used for you. A stored next line that starts with `<name>:` is shown as `You:`. New summaries already say `You`. |

## `[board]`

| Key | Default | Meaning |
|---|---|---|
| `enabled` | `false` | Serve the web board from the daemon. `eye board on` / `eye board off` change it. |
| `port` | `7420` | The board listens on `127.0.0.1:<port>` only. `eye board on --port N` writes it. |
| `resume` | `"auto"` | How Resume and Start open a session. `"auto"`: on macOS an iTerm2 tab when iTerm2 is installed (`/Applications/iTerm.app` or `~/Applications/iTerm.app`), else a Terminal window; on Linux a new terminal window when `DISPLAY` or `WAYLAND_DISPLAY` is set, else the command is copied. `"iterm"`: an iTerm2 tab (macOS only; copies elsewhere). A command over 1000 bytes, or with a line break in it (a long first message of an idea), goes into a `.command` file in `~/.agent-eye/tmp/` (removed the same way) and iTerm types `. '<file>'` instead, since macOS keeps only 1024 bytes of a line typed before the tab's shell is ready. `"terminal"`: a new terminal window: on macOS eye writes the command into a `.command` file in `~/.agent-eye/tmp/` (removed once a day old, by the next Resume or Start that writes one) and opens it, which runs in the app macOS uses for `.command` files, Terminal.app unless you changed it; on Linux the first of `xdg-terminal-exec`, `x-terminal-emulator` and `$TERMINAL` runs `sh -c '<command>'` (this one does not ask for a display). `"copy"`: copies the command. Where `"auto"` or `"terminal"` finds nothing to open, the command is copied. Any other value means `"auto"`. The board shows what a click will do (`ITERM`, `TERMINAL` or `COPY`, with the Linux terminal's name). Copying uses `pbcopy` on macOS and the first of `wl-copy`, `xclip` and `xsel` that works on Linux; with none, the command is shown instead. A config written before `"auto"` with `"iterm"` or `"copy"` keeps working as it was. |
| `done_days` | `7` | Done sessions idle for longer leave the board for the archive view. `0` keeps them. The picker and `eye ls` are not affected. |
| `quiet` | `[]` | Sessions a program starts, kept quiet, by their origin: `"app"` (an app that drives the agent through its SDK, such as a program on the Agent SDK for Python, or the agent as an MCP server) and `"headless"` (`claude -p`, `codex exec`, a CI action). The program has a user of its own, so what its agent asks is not for you. A quiet session never moves to Needs you by itself (a hook that says it waits, a last reply that ends in `?`, a prompt on screen, a summary that says it needs you): it is a program's run, not your work, so it is Running while it works and in the archive otherwise. A due reminder or a move by hand still puts it in Needs you. Neither the daemon nor `eye summarize --all` writes it a summary (`eye summarize <id>` still does), and the steering clock leaves out its prompts and turns, as it does a script's and the night shift's. It is still indexed, found and resumable, with its origin shown, and it does not count as you at work for the night shift or the clock's nightly pass. The words match in any case (`"App"` is `"app"`); a word that names neither is left out with the same warning as a setting this version does not know, so a file written by a newer eye still loads. The board, the summaries and the clock read it again as they run, so a change counts without a restart, and while the file does not parse they keep the last settings that did (the daemon log says why, once); the picker and `eye ls` read it when they start (they are short-lived: the next one follows the change). The settings gear shows a switch for each program origin found on this machine (STARTED BY PROGRAMS). |

## `[remind]`

| Key | Default | Meaning |
|---|---|---|
| `notify` | `false` | Off until you turn it on (`eye remind notify on`, the switch in the picker's Ctrl-R input or on the board); a config written before the key existed means off. When on and a "check on this" reminder (`eye remind`, the board's REMIND ME, Ctrl-R in the picker) falls due, the daemon shows one desktop notice for it: `osascript` on macOS, `notify-send` on Linux when it is installed, otherwise nothing. The title and the text are passed to the program as arguments, never written into a script. It never leaves the machine. `false` shows none; the card is still in Needs you, and a reminder that falls due while it is off is not announced when you turn it on later. The daemon reads the key again on each pass, so a change counts at once, without a restart. |

Why macOS once showed a notice without asking: `osascript` posts it as "Script Editor", an app macOS lets show notices without a permission prompt, so no prompt ever appeared for eye. To silence a notice you do not want, set `notify = false` here, or turn Script Editor off in System Settings > Notifications.

## `[night]`

Runs that start by themselves inside a time window. Off until you switch it on. The daemon reads this section again every minute, so a change counts without a restart. See `night.md`.

| Key | Default | Meaning |
|---|---|---|
| `enabled` | `false` | Nothing runs unless this is `true` and a run is planned. `eye night on\|off` and the Tonight list on the board change it. |
| `window` | `"01:00-07:00"` | Local time, `HH:MM-HH:MM`. New runs start only inside it; one already going may finish. An end before the start crosses midnight (`23:00-05:00`). `eye night window` and the board change it. |
| `quiet_minutes` | `20` | A run starts only when no session you work in (live, interactive, not a night run) has been busy or touched for this long. |
| `parallel` | `2` | How many runs go at once (1 to 8). |
| `isolation` | `"worktree"` | How a run keeps your folder safe: `"worktree"` (a git worktree of the repo; fast; a command that builds a path in an unusual way can add a new top-level file in your folder) or `"copy"` (a separate local clone; your folder is locked completely). `eye night add --isolation` and the board's **Work in** choice override it per run. A plain folder is always a copy. See `night.md`. |
| `claude_permission` | `"auto"` | Claude's permission mode for night runs: `auto`, or `acceptEdits` (then only the build and test commands in `night.md` are allowed). |
| `claude_model` | `""` | A model for Claude night runs (an alias such as `haiku`); empty is Claude's default. |
| `codex_model` | `""` | A model for Codex night runs; empty is Codex's default. |
| `opencode_model` | `""` | A model (`provider/model`) for OpenCode night runs; empty is OpenCode's default. |
| `network` | `[]` (none) | The only hosts Bash in a sandboxed Claude night run may reach. Not set, or empty: none, so `npm install`, `cargo build` and `pip install` cannot fetch anything inside a run (what is already on disk builds). A package registry takes uploads as well as downloads, so a run that can reach one can send out what it read: list a registry only when a run needs it, as `network = ["registry.npmjs.org", "pypi.org", "files.pythonhosted.org", "crates.io", "index.crates.io", "static.crates.io", "proxy.golang.org"]` (these seven are what every run could reach in 0.4). A config that sets `network` keeps its list. `github.com`, `gitlab.com` and `bitbucket.org` are always refused. Not applied without the sandbox. Claude's MCP servers and web tools are not limited by it (see `night.md`). |
| `agy_model` | `""` | A model for Antigravity (agy) night runs; empty is agy's default. |
| `allow_unsandboxed` | `false` | Antigravity and OpenCode night runs are not started without it: eye could not verify that `agy --sandbox` keeps a run in its folder, and OpenCode has no sandbox (see `night.md`). Claude night runs need Claude Code's sandbox (built in on macOS; `bubblewrap` and `socat` on Linux) and refuse to start without it. `true` starts them anyway; the deny rules stay, Bash is then not confined. See `night.md`. |

## `[loose]`

| Key | Default | Meaning |
|---|---|---|
| `enabled` | `true` | Look for what sessions left behind: servers and shells still running, containers, git worktrees in a scratchpad or with no folder, commits on no remote, modified files nobody committed. On by default because it never changes repos or processes; it keeps what it found in eye's database (the `loose` table). The daemon looks every 5 minutes and shortly after a session stops or ends (at most once in 20 seconds); `eye loose` looks at once. `false` stops the daemon's scans, hides the card's leftovers box, the panel's LEFTOVERS block and the picker line, and makes `eye loose` say it is off. Stored results stay until the next scan that is allowed. |
| `days` | `30` | Only the folders and repos of sessions active in the last this many days are looked at. A scan reads `ps` and `lsof` (macOS) or `/proc` (Linux), `docker ps` when docker is installed (2 s limit) and a few read-only git commands per repo, each with a time limit. |

## `[clock]`

The steering clock: record when you and the agent take turns, to see whether you steer worse at
some hours. It keeps timings and sizes (how long a prompt was, how many words a reply had), never
the text, in eye's database (the `turn` table, see `architecture.md`).

| Key | Default | Meaning |
|---|---|---|
| `enabled` | `true` | Record turn timing and show the clock. `false` stops the report and the nightly pass at once and recording at the daemon's next start; what is stored stays. |
| `llm` | not set | Let a model judge which prompts were corrections, once a night and with `eye clock detect`, through the agent and model that write summaries (`[summary] agent` and `model`). Not set: follows `[summary] enabled`, because both send prompt text to the same agent. `true` or `false` decides on its own. |
| `hints` | `false` | Fill `now.hint` of `/api/clock` (`{text, offer}`) while you are in an hour that has gone badly for you, or an hour past a break that has been shown to matter. |
| `break_minutes` | `45` | A gap this long between prompts is a break, and so is an idle stretch this long when `idle` is on. From 10 to 240; a value outside is brought into that range. |
| `idle` | `false` | Also take breaks from the machine's idle time, not only from gaps between prompts. The daemon reads the system's idle counter once a minute and stores the stretches of 5 minutes or more (start and end, nothing else). macOS and Linux desktops with logind (the graphical session is found through `loginctl`, not an environment variable); where the daemon cannot read it, `eye doctor` says so and breaks stay on prompt gaps. See `clock.md`. |

Changes to this section made in the gear or in the file count without a restart, except that recording turns follows the daemon's start (`enabled`).

## `[hide]`

Throw-away sessions ("/clear", "exit", "cd ..") are left out of the board, search and lists. See
`api.md` ("Hidden sessions") for the exact rule.

| Key | Default | Meaning |
|---|---|---|
| `trivial` | `true` | Hide sessions that look like throw-away commands. |
| `max_prompts` | `1` | A trivial session has at most this many prompts. |
| `max_reply_chars` | `200` | ... and a last reply no longer than this. |
| `commands` | `["exit", "quit", "resume", "usage", "clear", "cd", "help"]` | First words that mark a prompt as a command. |

## `[exclude]`

| Key | Default | Meaning |
|---|---|---|
| `paths` | `[]` | Folders eye ignores completely: sessions started there, or anywhere below, are never indexed. A folder is matched by whole names (`/a/b` does not cover `/a/bc`). A session indexed before you added its folder stays in the database and the archive until you forget it (`eye forget --folder <path>`), but from then on eye does not summarize it or copy its transcript again (`eye archive --all` skips it; `eye archive <id>` still copies the one you name), and leaves its transcript out of the mirror and the pack. |
| `temp` | `true` | Sessions started in a temp folder (`/tmp`, `/var/tmp`, the system temp folder; Claude Code's scratchpads live there) are not indexed, so test and scratch runs stay off the board. `false` indexes them, e.g. for testing. Sessions indexed before stay until you forget them (`eye forget --folder /tmp`). |

## `[outputs]`

| Key | Default | Meaning |
|---|---|---|
| `jira_projects` | `[]` | Project prefixes that count as Jira projects, e.g. `["PROJ", "ACME"]`. Empty: eye learns them from links and branch names. |
| `jira_url` | `""` | Your Jira site, e.g. `"https://acme.atlassian.net"`, for keys that were never seen in a link. |

## `[backup]`

Snapshots of the database (see `backups.md`). Every key is optional.

| Key | Default | Meaning |
|---|---|---|
| `enabled` | `true` | Make a snapshot every day (the daemon does it) and before a schema upgrade. `false` stops both; `eye backup` by hand still works and says that automatic ones are off. |
| `keep_daily` | `7` | How many daily snapshots to keep. |
| `keep_weekly` | `4` | How many weeks keep one snapshot, the newest daily of that week. |
| `mirror` | `""` | An absolute path (or one that starts with `~`) to a folder that **already exists** (an external disk, a synced folder): each snapshot is copied there too, with the same rotation. A folder that is not there is skipped, never created, and `eye doctor` says so. A leading `~` is your home folder. Empty: off. |
| `mirror_archive` | `false` | Also copy the transcript archive (`~/.agent-eye/archive/`) into `<mirror>/archive`: only files whose size or time changed, and nothing is ever deleted there. |

## `[usage]`

The cost estimate (see `usage.md`). Every key is optional.

| Key | Default | Meaning |
|---|---|---|
| `[usage.prices."<model>"]` | the built-in table | Prices in USD per million tokens for a model, to add one or override a built-in price: `input`, `output`, `cache_write`, `cache_read` (each defaults to 0). The model id matches with its date and `[1m]` tag left off. A model named here is priced from this table alone; a model in neither table has no cost, only tokens. |

## Environment

| Variable | Meaning |
|---|---|
| `EYE_HOME` | eye's own folder (default `~/.agent-eye`). |
| `EYE_CLAUDE_DIR` | Claude Code's folder (default `~/.claude`). |
| `EYE_CLAUDE_BIN` | The program to run instead of `claude` (used by tests). |
| `CODEX_HOME` | Codex CLI's folder (default `~/.codex`), as Codex itself reads it. |
| `EYE_CODEX_BIN` | The program to run instead of `codex` (used by tests). |
| `EYE_AGY_BIN`, `EYE_OPENCODE_BIN` | The program to run instead of `agy` or `opencode` (used by tests). |
| `EYE_FACE_DIR` | Serve the board's web files from this folder (development). |
| `NO_COLOR` | Turn colours off in the picker. |
| `EYE_PICK_TIMING` | Show the search time in the picker's corner. |
