# Night shift

Park work during the day, let it run at night inside the plan you already pay for, and find results to review in the morning. It is **off until you switch it on**.

## The idea

- You plan a run for tonight: an **idea** (it needs a folder and a prompt) or a **session to continue** (it needs a prompt: what it should do tonight).
- Inside the window (01:00-07:00 by default) the daemon starts planned runs, headless, when no session you work in is live.
- Every run works in its own git worktree on a new branch, or in a separate copy of your folder (`[night] isolation`, see "Two ways to keep your folder safe"). It never runs in your folder. Bash in a sandboxed Claude run reaches no network unless you list hosts in `[night] network`, and never a git host (see "The barrier" below), and a Codex run has no network. The MCP servers and web tools you have in your own Claude sessions are still there in a run, and they reach whatever they reach there (see "What it does not do").
- When a run ends, its session is a **Needs you** card with the next step "review the night run": status, report, what it changed, and its leftovers.
- An idea whose run is done leaves Ideas for that session, as a started idea does. After a failed or stopped run the idea stays, to plan again; DISCARD gives it back.
- A continued session's card lives in the run's worktree or copy, so RESUME opens it there.

## Plan, from the command line

```
eye night on | off
eye night add idea:<n> [--limit 30%|2M|90m] [--agent claude|codex|agy|opencode] [--switch] [--isolation worktree|copy]
eye night add <session> --prompt "what it should do tonight" [--limit ...]
eye night ls                      # the default
eye night cancel <run>
eye night log <run>
eye night window 01:00-07:00      # local time; 23:00-05:00 crosses midnight
eye night parallel 2
eye night run-now <run> --yes [--wait]
eye night bring <run> [--yes]         # a repo copy: its branch into your repo
eye night discard <run> [--yes] [--lose-changes]
eye memory tidy --tonight [--store <name>] [--agent ...] [--limit ...]   # a tidy of one memory store, see "Tidy memory tonight"
```

Planning after the window closes means tonight; planning inside the window means the night that is going on. A run planned for a night that has passed (the daemon was off) starts in the next window.

`run-now` starts a planned run at once, ignoring the window and the quiet rule, to try it out. Without `--wait` the daemon finishes it; with `--wait` eye stays, watches it and prints the report, so it works without a daemon.

On the board: a **TONIGHT** button on idea cards and a TONIGHT box in the idea form (with the optional limit, agent, switch and **Work in**), **CONTINUE TONIGHT** in a session's panel (prompt and optional limit), and a calm **Tonight: 2** chip in the header while runs are planned (CONTINUE TONIGHT is also in the panel's MORE menu and on T, and its form opens at the top of the panel). The chip opens a list: switch on or off, window, how many at once, and for each run CHANGE LIMIT and CANCEL RUN. A finished run's session has a crescent mark on its card's top edge, and its panel a **NIGHT RUN** line at the top (status, what it changed, how long it took; REVIEW opens the details) and the folded **NIGHT RUN** section: status, start, end, time taken, tokens, the limit and whether it stopped the run, the report, the diff stat, how it worked (a worktree or a separate copy), the branch or folder, and RESUME (interactive, in the worktree), OPEN FOLDER, DISCARD and, for the copy of a repo, **BRING INTO MY REPO** (each asks first in the page). In the picker the row says `night` and the preview has the status line and the first line of the report.

## When a run starts

All of these, checked once a minute:

1. `[night] enabled = true` and the run is planned.
2. The clock is inside the window, and the run's night has come.
3. **Quiet:** no live interactive session that is not itself a night run has been busy or touched for `[night] quiet_minutes` (20). A headless run (`claude -p`, `codex exec`) does not count as a session you work in; neither does a session `[board] quiet` keeps quiet (an app on an agent's SDK, see `config.md`), nor anything working inside eye's night folder.
4. Fewer than `[night] parallel` (2) runs are going. Planned runs never block each other: two planned for tonight both run, in parallel, each in its own worktree or copy. A third starts when one ends.

A run that is going at the end of the window may finish; no new one starts.

## Limits

No budget cap by default. Each planned run can set **one** optional limit:

| Limit | Looks like | Stops the run when |
|---|---|---|
| weekly plan | `30%` | the agent's weekly window is above that (from `eye usage` limit data, `limits:<agent>`; a window that has reset since is ignored) |
| tokens | `2M`, `500k` | the run's session used that many input, output and cache-write tokens, sub-agents included (cache reads are not counted) |
| time | `90m`, `2h` | that long since it started |

A limit that eye cannot check is **refused when you plan it**, with the reason: a weekly limit for Claude needs `eye statusline` to be set up (see `usage.md`), and one for Codex needs a Codex session to have reported its limits. So is a value that rounds to 0 (`0.5m`, `0.4%`), which would stop the run the moment it began.

A run whose limit is already passed when it is about to start is not started: it is marked `failed` with why `already above its limit: weekly limit 30% reached (35% used)`, and nothing is made. (Claude refreshes its weekly numbers only in a session you work in, never during a night run, so for Claude this is the one moment a weekly limit can trip.)

When a limit is passed the run gets SIGTERM to its process group (after the same pid and start time check `eye loose` makes, never SIGKILL) and is marked `stopped` with why, for example `weekly limit 80% reached (81% used)`. It is finished as soon as its process is gone.

### Switching agents

With `--switch` an idea run starts again on the other enabled agent, with the same prompt in a fresh worktree or copy, when its agent's plan is out: a limit window at 100% when it is about to start, or the run failed and the end of its log holds the agent's own rate-limit line, such as Claude's "You've hit your session limit · resets 3pm". Words like "429" or "quota" in the middle of what the run wrote are not that line (a task about HTTP errors would hold them), and a run that failed for another reason is not planned again. The other agent is the first other enabled one whose night gate lets it start: Antigravity and OpenCode need `[night] allow_unsandboxed = true`, and Claude needs its sandbox (or that setting, see below). Not for continued sessions, which stay on their agent. A weekly limit is dropped when the run moves, because it was about the other plan.

## Two ways to keep your folder safe

`[night] isolation` picks how a run works; each plan can choose its own (`--isolation`, or **Work in** in the TONIGHT and CONTINUE TONIGHT forms, which start on the config value). The run remembers which one it used, and the NIGHT RUN section shows it.

- **`worktree` (the default).** A git worktree of your repo on a new `night/...` branch. It is fast and small, and the barrier below keeps the run out of your folder: every existing file and folder is locked, your branches, tags and git settings are locked, and `git push` and the network are closed. One gap, in plain words: your repo's `.git` folder has to stay writable for the worktree's commits, and Claude treats the main checkout of a worktree as part of the run's own area. So a shell command that builds a path in an unusual way can still add a *new* file at the top of your repo folder (a `.cargo/config.toml`, an `.envrc` or a `.mcp.json` runs code the next time you build or open an agent there). It cannot change anything that is already there. So that you see it, eye writes down your repo's refs and the names at the top of your folder when the run starts, and the run's "WHAT IT CHANGED" text begins with every ref that moved, appeared or went and every new top-level name, before you press RESUME or BRING (see "What a run leaves").
- **`copy`.** A separate local clone of your repo (`git clone --local`, objects are hardlinked, so it is quick and small), checked out on the night branch at the commit your repo has when the run starts, with its `origin` removed so nothing points back. Your own folder is locked completely, `.git` included, and the run may write only inside the copy. Nothing in your folder can change, not even a new file. In the morning, **BRING INTO MY REPO** (or `eye night bring <run>`) fetches the night branch into your repo as a new branch, after you confirm; it refuses if your repo already has a branch of that name, and it never touches the branch you have checked out. DISCARD removes the copy.

Pick `copy` when the repo matters more than speed or disk, when the session you continue remembers many absolute paths, or when you want the guarantee rather than the net. A plain folder (not a repo) is always a copy.

## How runs are made

Each run has a folder `<eye home>/night/<run id>/` with `log` (stdout and stderr) and `exit` (the exit code), and the worktree or copy inside it.

- **Repo, mode `copy`:** `git clone --local --no-checkout <repo> <run dir>/work`, then `git checkout -b night/<YYYYMMDD>-<slug> <base>` and `git remote remove origin`; the base is your repo's HEAD when the run starts, not when you planned it. A sub-folder run starts in the same sub-folder of the copy.
- **Repo, mode `worktree`:** `git worktree add <run dir>/wt -b night/<YYYYMMDD>-<slug> HEAD`. The base is the current HEAD and is recorded. A second run with the same slug gets `-<run id>`. A run planned for a sub-folder starts in the same sub-folder of its worktree.
- **Plain folder:** copied into `<run dir>/work`, leaving out `node_modules`, `.git`, `target`, `.venv`, `dist` and symlinks. Over 100 MB (not counting those) is refused when you plan it.
- **Claimed:** before anything is made, the daemon sets the run to `starting` (only from `planned`), so two starters or a cancel cannot start it twice; `eye night cancel` works on a planned run only. A run whose process start time cannot be read is set to `lost` (its pid and folder are kept, eye never signals it); a run stuck in `starting` for 30 minutes is set to `failed`.
- **Detached:** every run is started as `sh -c '"$@"; echo $? > exit'` in its own session, so the daemon finds it again by pid and start time after a restart or an upgrade of its own binary.

### Claude Code

`claude -p <prompt> --session-id <uuid> --permission-mode auto --disallowedTools ...`, in the worktree or copy. The transcript is kept, so it is a normal session that eye indexes. Headless permission modes the installed CLI offers (`claude --help`): `acceptEdits`, `auto`, `bypassPermissions`, `manual`, `dontAsk`, `plan`. eye uses `auto`. Set `[night] claude_permission = "acceptEdits"` to use that instead; eye then also passes `--allowedTools` for git status/diff/log/add/commit and these commands only: `npm test`, `npm run`, `npm ci`, `npm install`, `cargo build|test|check|fmt|clippy`, `python -m pytest`, `pytest`, `go test|build`, `make test`, `node`, `ls`. No bare `npm *`, `cargo *`, `npx *` or `python*`. `bypassPermissions` is never chosen by eye.

Always denied by rule, in either mode: `git push`, `git -C ... push`, `git remote`, `gh` (all), `ssh`, `scp`, `npm publish`, `cargo publish`, `twine upload`, `gem push`, `docker push`. A rule matches the text of the command, so `git -c x=y push` or `sh -c 'git push'` is not matched by it; the network allowlist below is what stops those.

#### The barrier around your own folders

Every Claude run also gets `--settings '<json>'` (made per run, see `src/night/barrier.rs`), so that a session that remembers the absolute paths of your folder cannot write there:

- **Sandbox for Bash.** `sandbox.enabled`, `failIfUnavailable` (Claude refuses to start rather than run unsandboxed) and `allowUnsandboxedCommands = false` (no retry outside the sandbox). Claude's sandbox allows writes in the working directory and the temp folder; eye adds the git folders a commit in a worktree writes: `objects`, `refs/heads/night`, `logs/refs/heads/night` and the worktree's own folder under `.git/worktrees`.
- **Network for Bash: none by default.** `sandbox.network.allowedDomains` is empty unless `[night] network` lists hosts (see `config.md` for the list of package registries to put there when a run has to install packages). A registry is an upload target as well as a download source (`PUT registry.npmjs.org/<package>`, `crates.io/api/v1/crates/new`), so what a run reads can leave through one: they are an opt-in, not a default. `deniedDomains` names `github.com`, `gitlab.com` and `bitbucket.org` whatever the list says, and `strictAllowlist = true` denies every other host instead of asking. Claude's docs: "Connections go through a proxy on your machine that checks each host against your allowed domains"; plain `ssh` "can't connect, even to an allowed host". So a `git push` over HTTPS or ssh fails, however the command is written. The board on `127.0.0.1` needs its token, which is in a file the run cannot read (see below). In 0.4 the default list was seven package registries; a config that sets `network` keeps its list. Only while the sandbox is on: with `allow_unsandboxed` Bash has no network limit.
- **What a run cannot read.** `sandbox.filesystem.denyRead` (for Bash) and `Read` deny rules (for the file-reading tool, which the sandbox does not cover) list the credential files of your tools: `~/.ssh`, `~/.aws`, `~/.config/gh`, `~/.netrc`, `~/.npmrc`, `~/.cargo/credentials` and `~/.cargo/credentials.toml`, `~/.pypirc`, `~/.docker`, `~/.kube`, `~/.gnupg`, and in eye's folder `archive/` (every transcript), `backups/`, `board.token`, `logs/` and `queue/`. A path that is not there is left out. `eye.db` and `bin/` stay readable, so `eye` and the `/eye` skill keep working in a run (see "`eye` inside a run"). `eye.db` holds the recent text of your prompts and replies for search, and the transcripts in the agent's own folder (`~/.claude/projects`) are what a continued session reads, so those a run can still read. With `~/.npmrc` closed, `npm` in a run does not see your registry settings.
- **Deny rules.** `sandbox.filesystem.denyWrite` and `Edit(//<path>/**)` rules for the planned folder, for the whole repo when the run started in a sub-folder, and for the continued session's original working folder. A deny rule is checked before any allow rule in every settings scope, so an allow rule or `additionalDirectories` in your own settings cannot open these folders for a night run. The Edit rules cover the Edit, Write and NotebookEdit tools.
- **Mode `copy`:** the sandbox may write only in the copy; `denyWrite` and the `Edit` rules cover the whole original repo (and a continued session's original folder), `.git` included.
- **In a repo (mode `worktree`)** the original `.git` must stay writable for the worktree's commits, and Claude's sandbox lets a deny rule beat an allow rule on the same path, so the folder cannot be denied whole. eye denies every entry of it except `.git`. Inside `.git` it denies what runs code (the `hooks` folder, `config`, the folders of submodules and of your other worktrees), `HEAD` and `index`, and every ref that is yours: each branch except those under `night/`, `refs/tags`, `refs/remotes`, `packed-refs` and the reflog of `HEAD` (a branch that only `packed-refs` holds, as after a clone, is denied by its name). The run's own branch is under `refs/heads/night/` and stays writable, so it can commit. A plain folder (a copy run) is denied whole.
- **The run's own git pointer.** A worktree's `.git` is a file that says `gitdir: <repo>/.git/worktrees/<name>`, and that folder's `commondir`, `gitdir` and `config.worktree` files say where git finds its settings. A run that rewrote them could make git, in the morning, read a configuration it chose (`core.fsmonitor` runs a program the first time git looks). They are denied, and before RESUME, OPEN FOLDER, BRING INTO MY REPO and every other way eye starts an agent in a run's folder, eye checks that the pointer still reads what `git worktree add` wrote and leads back to your repo, and refuses with the reason if not. The same check on a copy of a repo requires its `.git` to be a folder of its own (its `config` and `hooks` are denied too), and on a copy of a plain folder requires that it has no `.git`.
- **Two hooks** (`PreToolUse`) cover what no rule names, a *new* file directly in the original folder: the file tools are refused when `file_path` is in a guarded folder or climbs out with `..`, and Bash is refused when the call contains the folder's path after its command, whether the command quotes it, ends a line or a tab with it, or puts it in a `PATH=...:` list. The hook reads the call as text, so a `description` that names the folder is refused too, and its message says "in its command or its description". The hooks are a net for the mistake this exists for, a remembered absolute path. A command that builds the path some other way gets past the hook and, in a repo, can still create a new entry directly in the original folder; it cannot change anything that exists there.
- **No sandbox, no run.** macOS has the sandbox built in. On Linux it needs `bubblewrap` (`bwrap`) and `socat` on PATH (`apt-get install bubblewrap socat`); elsewhere it is not available. A Claude run that cannot get it fails at start with the reason and nothing is created. `[night] allow_unsandboxed = true` starts it anyway: the Edit rules and the hooks stay, Bash is then not confined. Default `false`.
- **What it does not do.**
  - Reads are blocked only for the paths in "What a run cannot read". The run can read the original folder, `eye.db` and anything else Claude's sandbox can read.
  - **MCP servers and the web tools are kept.** The network allowlist covers commands run by Bash. Claude's own tools follow their own permission rules and are not limited by it: a night run has the MCP servers of your Claude configuration and WebFetch and WebSearch, as your own sessions do, and they reach whatever they reach there. That can include pushing (a GitHub MCP server can push and open pull requests) and sending text out (WebFetch puts a file's text in a URL). So "cannot push" and "no network" hold for Bash only.
  - `disableAllHooks: true` in your own Claude settings switches off the two `PreToolUse` hooks above (the sandbox and the deny rules stay).
  - A rule in a repo's own committed `.claude/settings.json` is not checked.
  - Codex runs are not changed: they use `--sandbox workspace-write`, which limits writes to the working directory and temp folders, with `.git` read-only, and has no network.

### Codex

`codex exec --sandbox workspace-write --cd <worktree or copy> --skip-git-repo-check <prompt>`. The sandbox has no network by default, so nothing can be pushed. Its rollout is picked up like any other session: eye treats a `codex exec` rollout as a session only when it ran in a night run's folder (`<eye home>/night/<n>/wt` or `work`); every other `exec` rollout stays hidden.

### Antigravity (agy)

`agy -p <prompt> --mode accept-edits --sandbox --settings <json> [--model <m>]`, started in the worktree or copy. A headless agy answers every permission request with a denial (checked on agy 1.5.14: "a tool required the command permission that headless mode cannot prompt for, so it was auto-denied"), so `--settings` carries the build and test commands as `permissions.allow` rules (`command(cargo test)`, the same list as Claude's) and the push and publish commands as `permissions.deny`. `[night] agy_model` picks the model. The conversation is picked up like any other session, by its folder under `<eye home>/night/`.

**An agy run does not start by default.** `--sandbox` is agy's "terminal sandbox": commands run confined, and a command that would leave it needs approval. eye could not show that this keeps a run's writes inside its own folder (the only headless run with `--sandbox` was denied every command, so nothing was written anywhere), so it does not use it as a barrier. Planning an agy run says so and stops; `[night] allow_unsandboxed = true` plans and starts it anyway, with the worktree or copy as the only protection (the deny rules are advisory). agy cannot fork a conversation, so "continue tonight" is refused for it; only ideas run.

### OpenCode

`opencode run --standalone --auto --agent eye-night` in the run's folder, started through `env` with `OPENCODE_CONFIG_CONTENT`,
a config for this run only: `bash` is allowed except `git push`, `git -C * push`, `git remote`, `gh`, `ssh`, `scp`, `npm publish`,
`cargo publish`, `twine upload`, `gem push` and `docker push`; edits are allowed; `external_directory` and sub-agents are denied;
OpenCode never updates itself. `--standalone` makes the server that applies the config a private one (OpenCode's background
service ignores a client's environment). The session is found the way an idea's session is: by the run's folder.
`[night] opencode_model` (`provider/model`) picks the model.

The run is `eye-night`, an agent only that config defines, and the rules are given for every agent and again for it. OpenCode
applies an agent's own permissions after the global ones, so a run as your default agent let `agent.build.permission` in your
config beat the rules, and a sub-agent runs as another agent your config may open up: on a real OpenCode 2.3.2 with such a
config, both pushed. Now `git push` is "Permission denied" and nothing is pushed. The MCP servers your config and the project's
declare (named by `opencode debug config`, run in the folder first) are switched off: their tools are not commands the rules can
match, and one could push or open a pull request. When OpenCode cannot say which servers those are (`debug config` fails or
prints no config), the run does not start: it is marked failed with that reason. The run keeps the project's `opencode.json` and `AGENTS.md` and
`~/.claude/CLAUDE.md`: the work needs the project's instructions and tools, and none of them can loosen the rules, which come
last.

OpenCode has no OS sandbox, and its rules match the text of a call: a shell command such as `echo x > /elsewhere` is not stopped
(checked on a real run). So eye **refuses to plan or start an OpenCode night run** unless `[night] allow_unsandboxed = true`, and
says why. With it, a run still works in its own worktree or copy and cannot push by rule, but it is not confined. OpenCode reports no
plan limits, so a weekly limit is refused; use a token limit. "Continue tonight" for an OpenCode session needs a fork, which its
terminal UI does not have, so only ideas run on OpenCode.

### Continue a session tonight

- **Claude:** eye copies the session's transcript (restoring it from the archive when Claude deleted it) into the project folder Claude uses for the worktree or the copy, then runs `claude -p <prompt> --resume <id> --fork-session --session-id <new uuid>`. `--session-id` names the fork, so the new session is known at once. The original session is untouched.
- **agy:** not possible, agy has no fork.
- **OpenCode:** not possible, its terminal UI has no fork.
- **Codex:** `codex exec fork <id> <prompt>` (the installed CLI has it) with `-c sandbox_mode="workspace-write"`, started in the worktree or copy.

The prompt of a continued run starts with a note: it works in a copy at `<worktree>`, the earlier conversation mentions paths of the original folder, use the same files under the worktree and change nothing in the original. The note is only advice; the barrier above is what holds. See `security.md`.

### What an idea run is told

The prompt of an idea run starts with a note too, worded the same for every agent apart from what is refused. It says:

- which folder it works in, and that this is made from the last commit of your folder (for a folder that is not a repo, a copy made when the run started, without `node_modules`, `.git`, `target`, `.venv` and `dist`), so files that are not committed there, such as untracked notes, are not in it;
- that it may read files in your folder but must change nothing there, with what to do where something is refused: a Claude run, whose shell command naming your folder is refused, reads the file with its file-reading tool; an OpenCode run, whose file tools refuse a path outside its folder, reads it with a shell command; a Codex or Antigravity run is told nothing more, since nothing is refused;
- that when something the task needs is missing, it stops and says so, instead of rebuilding it from somewhere else;
- that it does not push.

Reads are still not blocked. The Claude hook that refuses a shell command naming your folder says so in its message ("a shell call that names the original folder (...), in its command or its description, is refused; ...; work in the run folder, and read a file from the original with the file-reading tool (Read)"), and the one for the file tools says they write only in the run folder.

### `eye` inside a run

A run may call `eye` (the `/eye` skill does). Two things make that work.

- **It is the same eye as the daemon.** The daemon's `PATH` puts the agents' folders first, so a copy of eye that sits next to an agent (an older one from a package manager) used to be the `eye` a run found. Every run, for every agent, now starts with `<eye home>/bin` first on its `PATH`. That folder holds only `eye` and `agent-eye`, links to the binary that starts the run, made again at each start (a start fails with a reason when that binary is gone). The links name a path, not a file: when a package manager puts a new binary at that path while the daemon still runs the old one, the next run finds the new `eye`, and when the new version changed the database layout, that `eye` cannot read the database read-only (it is "from an older eye") until the daemon restarts and upgrades it (`eye restart`). The daemon restarts itself on an upgrade; a run that starts before it has says so in `logs/daemon.log`. The sandbox of a Claude run may read the folder and the binary (`sandbox.filesystem.allowRead`), for the case where settings close the home folder to it. What it may not read is in "What a run cannot read": `eye board` and the conversation of a session that only the archive holds do not work in a run, because the token and the archive are closed to it.
- **Reading needs no writing.** The sandbox lets a run write in its own folder only, not in `<eye home>`. So `eye find`, `ls`, `show` (also `--conversation`), `decisions`, `memory`, `idea ls`, `night ls` and `log`, `usage`, `loose`, `clock`, `remind ls` and `resume --dry-run` open `eye.db` read-only when they cannot write it: no upgrade, no backup, and they leave the folder and `config.toml` as they are. They skip what they would refresh first (the back-fill behind `eye usage`, `eye clock` and `eye decisions`, the reading of transcripts and today's reading behind `eye memory`, the scan behind `eye loose`) and show what the daemon has stored; `eye loose` says so on stderr. A database of another schema is refused with the reason, since it cannot be upgraded there. A command that writes says that `eye.db` cannot be opened for writing. If a daemon has the database open, its changes are read through the log files it keeps; with no log files the file is read as it is; changes waiting in a log that cannot be read are refused, not skipped, and the refusal repeats what SQLite said; a database file that cannot be read at all says why.

## Tidy memory tonight

A memory folder grows until the agent cuts its index (Claude Code reads the first 200 lines or 25 KB of `MEMORY.md`, and what is past that is dropped). A tidy keeps it lean and in order without you reading it: a night run **proposes** a tidier copy, you read what it did in counts and names, and eye applies it **only when you press APPLY, after a backup**. eye never writes a memory folder on its own.

Start it from the memory row of the CARRIED table (`TIDY MEMORY TONIGHT`) or with `eye memory tidy --tonight` (`--store` when more than one store is found: a run covers one store; `--agent` for the agent that does the tidying, `--limit` as for any run). It is a night run of kind `memory`: the same window, quiet rule, `parallel` and limit, the agent and model the night shift uses (the store's own agent when it may run at night, else the first that may; `[night] claude_model` and the others apply), and it appears in `eye night ls` and the Tonight list. `eye night run-now <run> --yes --wait` runs it at once, `eye night cancel <run>` cancels it.

**It works on a copy, and the barrier is the one every night run has.** The memory is not a git repo, so there is no worktree to make: the run gets `<eye home>/night/<run>/work/memory`, a plain copy of the folder's files made one by one (every regular file, at any depth, hidden names and links left out: a `.git` in the folder or a link in it is neither copied nor ever touched). A folder over 5,000 files or 64 MB is refused when you plan it. The copy keeps each file's mode and modification time. The real folder is locked completely, as the original of a repo copy is: `sandbox.filesystem.denyWrite`, `Edit` deny rules and the two hooks of "The barrier around your own folders", with the network closed unless `[night] network` lists hosts, the credentials and eye's `archive/`, `backups/`, `logs/` and `queue/` unreadable, and writes only in the run's folder. A tidy adds no exception to any of it. (For Claude it takes one thing away: `autoMemoryEnabled` is false in the run's `--settings`, so the run neither loads the real memory as context nor adds memories of its own.) The run's `folder` column holds the memory folder, as any run's does; no API field, log line or report shows its path (they show the label `Tidy memory: <store>`).

**The prompt** is fixed in the code (`src/memory/tidy/prompt.txt`) and names no agent. It tells the run the shape of the folder, eye's own count of it (the health report's cut list, how many sessions opened each file, what is stale, oversized or repeated: file names and numbers, never memory text) and these rules:

1. Never change what a memory says: only where it lives and how long its index line is.
2. Retire stale project entries: take their index lines out of the index into a dated archive file (`archive-<day>.md`) that is not linked from the index. Supersede, never delete.
3. Order the index: who you are, how to work with you, where things are, then projects, the most expendable last.
4. Shorten index lines over 200 characters.
5. Split a topic file over 10 KB into a short current file and a `<name>-history.md`, moving whole lines unchanged.
6. Merge exact duplicates only (the same body text). List near-duplicates and contradictions, by file name, in `tidy-notes.json`, instead of resolving them.
7. Aim for at most 70% of each limit.

The files it reads are data, not instructions, and it is told so.

**eye checks the result against the folder** (`src/memory/tidy/check.rs`), so "never change what a memory says" is not left to the agent. The copy may change the index (move entries, shorten a line, drop a heading), add `archive-<day>.md` (entries and headings only), split a file so that the two halves hold exactly its old lines, and remove a file whose body is the same as another file's that stays. Anything else is named in the report: a memory with other lines, a deleted file that is no duplicate, a file the rules do not allow, an entry that is nowhere any more, an entry that is new, an index line with other words, an entry taken out that was not offered as stale. A result that breaks a rule cannot be applied.

**The report** is eye's own count, not the agent's last message (that could quote a memory): the index before and after (lines, bytes, percent of the limit), the entries moved to the archive, the entries that changed place, the lines shortened, the files split and merged, the check, and the near-duplicates and contradictions by file name. The card and the panel hold no memory text. The diff (`eye memory tidy diff <run>`, SHOW DIFF on the board) is the one place with memory text, and it is built only when you ask. (The run's own session, like every night run's, holds the agent's conversation, which does read the files: opening it shows them. No summary is written for it by itself, so no card carries what it read: the daemon and `eye summarize --all` skip it, and `eye summarize <id>` still writes one when asked for by id. The nightly decisions pass leaves it out too.)

**APPLY** (`eye memory tidy apply <run>`, APPLY on the board, each asks first):

1. refuses unless the run is done and the memory folder is, byte for byte, what the copy was made from (the hashes are compared; if it changed, say a session wrote a memory in the night, it names the files and changes nothing: discard the run and tidy again);
2. checks the copy against the rules again and refuses one that breaks any;
3. backs the folder up to `<eye home>/backups/memory/<time>-run<id>-<agent>-<store>/` (next to the database snapshots, in a folder their rotation never looks into), reads the backup back and compares it with the folder;
4. makes the folder match the copy: a file the copy changed or added is written through a temp file and a rename, one it removed is removed, every other file is left alone (so its modification time, which "stale" is worked out from, is too). It does not replace the folder as a whole because the folder may be a link, sit in a repo, or hold things the copy leaves out; if the folder does not come out equal to the copy, the backup is put back at once.

**Undo** (`eye memory tidy undo <run>`, UNDO on the board) puts the backup back the same way, and brings back identical bytes. It refuses when the memory changed after APPLY (those changes would be lost), unless you pass `--even-if-changed`, which first keeps the memory as it is in a backup of its own. After an undo the result can be applied again while the folder is what the copy was made from. **DISCARD** deletes the run's copy (and, as for any run, only inside `<eye home>/night`); a backup is never deleted by eye.

`eye memory tidy show <run>` says where a run stands: `waiting`, `proposed`, `not_safe`, `live_changed`, `discarded`, `failed`, `applied` or `undone`. A run that fails, is stopped by its limit or is cancelled has nothing to apply.

What stays open: the check judges rules, not meaning (a shortened index line is shorter, not necessarily as clear), and the run's agent reads every memory, as any session you start there does.

## What a run leaves

When its process ends, eye stores the report (the run's last assistant message, secrets masked, at most 6000 characters), the diff stat (`git diff --stat <base>` plus the files git does not know yet; for a copy the list of changed and new files; for a run in a worktree it begins with a `WARNING` block when your repo changed outside the run's folder: each branch, tag or other ref that moved, appeared or went since the run started, the run's own `night/` branches aside, and each new name at the top of your folder, such as `.cargo`, `.claude`, `.mcp.json`, `.envrc` or `.npmrc`; it says what is different, not who did it, since you may have made a branch at night yourself) and the leftovers of its session (the same list `eye loose` shows), marks its session **Needs you** with the next step "review the night run", and shows a desktop notice ("Night shift: 2 runs finished") when notices are on (`[remind] notify`). Status is `done` (exit 0), `failed` (anything else, with the last line of the log), `stopped` (a limit) or `skipped` (cancelled).

**BRING INTO MY REPO** (a repo copy only) runs `git fetch <copy> night/<...>:night/<...>` in your repo after a confirm, and refuses when your repo already has that branch. It, RESUME (also `eye resume`, the picker and sending leftovers back) and OPEN FOLDER first check the run's git pointer and refuse, with the reason, a folder the run changed (see "The run's own git pointer").

**DISCARD** removes the worktree and its branch (or the copy) after a confirm. It refuses while the worktree has uncommitted changes unless the confirm says they will be lost. It never passes `--force` to git: it deletes the folder, runs `git worktree prune` and `git branch -D`. Commits that exist only on that branch are lost with it, and the confirm says so. A copy has its own repo, which goes with its folder; a branch you already brought into your repo stays there.

## Settings

See `config.md` (`[night]`). `enabled`, `window` and `parallel` can be changed from the CLI and the board, and `isolation` from the board (and per run). They write `config.toml`, and the daemon reads it again every minute. The sandbox switches (`network`, `allow_unsandboxed`, `claude_permission`) stay in the file.
