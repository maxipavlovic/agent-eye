# Agents

eye follows coding agents through adapters. An adapter is one Rust type that implements the `Agent`
trait in `src/agents/mod.rs`. Everything else (the scanner, database, picker, board, daemon, archive
and search) talks to that trait and knows nothing about a particular agent. Claude Code (the default),
Codex CLI, Antigravity CLI (`agy`) and OpenCode are the real adapters; `src/agents/claude/` and
`src/agents/codex/` are the worked examples, `src/agents/agy/` and `src/agents/opencode/` show a session
that is a folder with a database and one that is a row in a shared database.

## What an adapter provides

The required methods say where an agent's sessions are and how to read them. Every optional method
has a default that means "this agent does not offer that". The defaults for reading and archiving
are the ones for a session that is one text file which only grows (see "Storage styles").

| Area | Methods | Notes |
|---|---|---|
| Identity | `id`, `name`, `short_name`, `detect` | `id` is stored in the database and used in config and the API (`"claude"`). `short_name` is used in sentences and as the owner in `next` lines (`Claude: fix the test`). `detect` also decides whether `eye install` turns the agent on. |
| Sessions on disk | `transcripts`, `parse_transcript`, `owns_transcript` | `transcripts` lists what holds each session (a file, a folder, a database) with a change stamp, and says whether the listing is complete: a folder or database that exists but could not be read (a permission error, a busy database) clears `complete`, and the scan then marks no session missing, since a session absent from a partial listing is not known to be gone. A folder that is not there is an empty listing. `parse_transcript(transcript, opts)` reads a session, all of it or what is new since the last read, and returns a `Delta` (see below). |
| Turn events | `turn_events`, `Delta::turns` | Optional (the default reports none). When the user and the agent took their turns, for the steering clock: `prompt` (a real prompt; `n` its characters), `end` (the agent finished a turn; `n` the words it wrote), `interrupt`, `tool` (one call), `tool_error`, `refusal` (a call the user or a rule refused), `think` (one thinking block; `n` the agent's own measure of it, compared only with the same agent's) and `compact`. Only the session itself counts, not its sub-agents. `turn_events(path)` reads a whole transcript for the backfill and must report what `parse_transcript` reports for the whole file. `turn_kinds()` lists the kinds the agent can report at all (the table below), so the clock shows a kind an agent lacks as no signal, not zero. `think_unit()` names what `n` of a `think` counts (`signature`, `reasoning_tokens`, `thinking_chars`; none when the agent reports no thinking), so a reader never mixes units. |
| Usage by day | `usage_msgs`, `Delta::usage_msgs`, `UsageRead::msgs`, `Delta::limits` | Optional (the default reports none). The token use of every assistant message with its time and model, which the core adds into days per model (`usage.md`); `Delta::limits` carries the plan limits a transcript reports, newest line wins. `usage_msgs(path)` reads a whole transcript (a session's or a sub-agent's) for the backfill and must add up to the same tokens as `parse_transcript`. |
| Questions asked | `asked`, `Delta::asked` | Optional (the default reports none). The multiple-choice questions the agent asked and what you picked, one item per question: `key` (`<tool call id>:<index>`, the same on every read), the question, the header the agent gave it, the picks (several when the question allowed more), the note you typed, when it was asked and when it was answered, and a status: `answered`, `declined` (you turned the call down, or an answer had no text) or `open` (no answer in the transcript yet). A call whose answer comes in a later read waits in `Delta::carry`. `asked(path)` reads a whole transcript for the back-fill and must report what `parse_transcript` reports for the whole file. An answer with no text is no answer (`declined`), never a pick. See "Questions asked, by agent". |
| Sub-agents, tokens, history | `subagents`, `read_usage`, `history_source`, `read_history`, `parse_history_line`, `own_dirs` | Optional. Sub-agents become child streams on the card; `read_usage` counts their tokens; the history keeps prompts of sessions whose transcripts were deleted. `read_usage` and `read_history` continue from a marker like `parse_transcript` does. |
| Live state | `live_sessions`, `live_status_shows_prompts`, `jobs` | Optional. Which sessions are open now (busy, idle, waiting, with why it waits, its remote control link and the loops its live state shows) and which run in the background. `live_status_shows_prompts` defaults to yes; an agent whose live status stays `busy` while it waits on a permission prompt returns no, and then a prompt a hook recorded makes the session `waiting` instead of `busy` until a hook says it was answered. |
| Carried | `context_seen`, `Delta::context`, `UsageRead::context`, `carried` | Optional (the default reports none, which is "not reported", never "nothing"). What a session loaded before your first prompt and which skills it ran, and what the agent is set up to load now: see "What each agent carries" below. |
| Leftovers | `scratch_roots` | Optional. Folders where the agent keeps one scratch folder per session (Claude Code: `<tmp>/claude-<uid>/<project>/<session-id>/`). A process, container or git worktree in one is the named session's, found by the session id in its path. Default: none; Codex has no scratchpad, so what it leaves is found by working folder and active hour only. |
| Hooks | `queue_line`, `wait_effect` | Optional. `queue_line` turns a hook payload into one short stored line; `wait_effect` says whether that event makes a session wait on you, and what it asks. A `Wait` with `only_if_prompt` set changes the wait only while it is a prompt (an event that shows a prompt was answered). |
| Text | `display_prompt`, `clean_recap` | Optional. `display_prompt` says how a stored prompt line is shown, or that it is not a prompt (a built-in command, a paste tag with nothing in it); the default only trims. `clean_recap` takes out what the agent adds to every recap; the scanner stores recaps through it. |
| Reading | `read_conversation`, `read_dialogue`, `conversation_tail`, `ask`, `default_summary_model` | Conversation for the board and picker, the same conversation as the decisions pass reads it (`read_dialogue`: whole messages, never cut, with the agent's questions, your answers and its plans in the order they happened; Codex, agy and OpenCode give a turn's replies as one message; the default is `read_conversation`, whose messages are cut at 4,000 characters), the tail of a transcript for the summary excerpt, and a one-shot structured question to the agent (summaries). The readers get a path that exists: the session itself, or a temporary copy eye made from the archive. Without `ask` the agent cannot write summaries. `default_summary_model` is the model `ask` gets when `[summary] model` is empty, `summary_models` more names it takes and `listed_models` the names the agent lists itself, read best-effort (Codex: the models marked `list` in `models_cache.json`; OpenCode: `opencode models`, asked once), all of them offered by the settings gear. The request carries the reasoning effort, `low` for a summary and the corrections check and `medium` for the decisions pass (`decisions.md`); Codex maps it to `model_reasoning_effort`, and the other adapters, which have no such setting, ignore it. |
| Forget | `delete_transcript` | Optional (the default says the agent does not support it). Remove the agent's own copy of a session for `eye forget --transcript` and return what went, as lines for people. Check that the path is inside the agent's folder first. Claude Code: the transcript file and the folder of the same name (sub-agents). Codex: every rollout of the thread and its line in `session_index.jsonl` (Codex appends to that file while it runs, so eye rewrites it only if it did not change meanwhile, reads it again up to three times, and otherwise leaves the line and says so). agy: the conversation's `brain/<id>/` folder, its database with `-shm` and `-wal`, and its row in `conversation_summaries.db`. OpenCode: the session's rows (and its sub-agents' rows) in `opencode.db`, or its JSON files. |
| Archive | `transcript_stamp`, `transcript_exists`, `archive_name`, `archive`, `unarchive` | Optional. How a session is copied to eye's archive and put back; see below. The defaults make one zstd file per session. `transcript_exists` says whether the transcript path is there to read; the default asks the file system, an agent whose path names a session inside a database answers itself. |
| Commands | `executable`, `resume`, `fork`, `start`, `background_job_id` | Return an `Invocation` (program and arguments). eye adds the folder, quotes every argument and decides how to run it. `fork` is optional. `start` may return no session id when the agent cannot choose one; eye then links the idea to the first session of that agent that begins in its folder. |
| Setup | `preflight`, `install`, `uninstall`, `doctor`, `daemon_env`, `executable_dir` | Install hooks and a skill (or whatever the agent has), remove them again, and check that the agent's files still look as eye expects. `install` and `uninstall` return a `Report`: one row for the agent (`hooks added (6 events) to ~/.codex/hooks.json, skill added`), the file diff as that row's detail, and a `next` line when the user has to do something (Codex's `/hooks` trust). `install` must leave other tools' entries alone and must not create files for an agent that is not there. |

## Reading a session again and again

A `Transcript` is what holds one session: its `path` (a file, a folder or a database; only the
adapter looks inside), the project it belongs to, the session id, and a `stamp`, two numbers that
change whenever the session does. For a file they are its size and modification time. eye skips a
session whose stamp is the same as at the last read, without opening it.

When the stamp moved, `parse_transcript` is called with `opts.since`: the **marker** the adapter
returned last time and the stamp it had then. The marker is a string only the adapter understands
(for Claude Code, the byte offset after the last complete line). The adapter decides:

- It can go on from the marker: it reads only what is new and returns a `Delta` of that.
- It cannot (the session was rewritten, the marker means nothing any more): it reads everything
  and sets `replaces`. eye then throws away what it holds for the session and stores the new
  `Delta`, so nothing is counted twice.

Either way the `Delta` carries the new `marker`, and `bytes_read` for the scan statistics. When
`since` is empty (a first read, `eye scan --full`, a session that came back) the adapter reads
everything. `opts.carry` and `opts.last_msg_id` belong to the last read: when the adapter reads
everything again, it leaves them out. `read_usage` and `read_history` work the same way and return
a marker and `replaces` too.

The `Delta` (in `src/agents/types.rs`) holds the session id, folder, branch, first and last time,
prompt and reply counts and text for search, title candidates, outputs (pull requests, artifacts,
commits, folders, Jira keys), token use, and an opaque `carry` value that comes back with the next
read. Session ids must be unique across agents: they are the key of the `session` table.

## Work a session does on its own

An open session can have background tasks (a shell, an agent, a monitor it started and left running) and loops (it runs again by itself). No new column: such a session stays in Running with one line saying what, and a live `waiting` on a prompt puts it in Needs you with the reason. A transcript adapter reports the tasks and loops in `Delta::signals` (the whole current state after the read, kept between reads in `carry`); a live-state adapter reports the waiting reason, a remote control link and loops in `LiveSession`. The scanner stores them (`signals`, `live_wait`, `remote_url`, `live_loops`) and `activity.rs` decides what still counts: nothing for a session that is not open, a task older than 12 hours (its end was never seen), a recurring loop older than 7 days, a self-paced loop 15 minutes after its next wake-up passed without a new one.

| | Claude Code | Codex CLI |
|---|---|---|
| Background tasks | `Bash`, `Agent`/`Task` and `Monitor` calls whose result names a task id (`backgroundTaskId`, or `agentId` of an async agent; also a command the timeout moved to the background). They end with a `<task-notification>` for the id (a `queue-operation` line or a user message) or a `TaskStop`/`KillShell` call. | `exec_command` results that carry a `session_id` and no `exit_code` (or `Process running with session ID N`). They end with the `CommandExecution` item of that `process_id`, or a later result for the id with an `exit_code`. The id is only visible when the program printed the whole result; a process whose id was never shown is not found. The rollout has no start record, so the start is a heuristic. |
| Loops | `CronCreate` (until `CronDelete`) and `ScheduleWakeup` (until the next one replaces it, or `stop`). `/schedule` routines run in the cloud and are not seen. | `/goal` only: a thread with an `active` row in `goals_1.sqlite` (`thread_goals`) restarts turns when idle. The file is opened read-only, and a missing file or table is no goal. Queued messages, heartbeat turns and desktop-app automations are not read. |
| Waiting reason | `waitingFor` of the live file (`permission prompt`, `input needed`, ...). `dialog open` is a dialog the user opened, not an ask. | A permission prompt is not on disk; the hook says it (see above). |
| Remote control | `bridgeSessionId` of the live file, as `https://claude.ai/code/<id>` (only plain id characters are made into a link). | Nothing: it is per daemon, not per session. |

What was seen on real Claude Code 2.1.311 files: the shapes of background shells and agents and of their notices. `CronCreate`, `ScheduleWakeup`, `Monitor` and `TaskStop` results were not on this machine to read, so their ids and a monitor's notices follow the documented tool inputs; a `<task-notification>` whose status says it still runs does not end a task.

## Storage styles

**An append-only file** (Claude Code, Codex CLI: one JSON-lines file per session). The stamp is the
file's size and time and the marker is the byte offset. `agents::append_only` has what is needed:
`resume_offset(opts.since, stamp)` gives the offset to continue from, or none when the file shrank
or is older than at the last read (it was replaced), and `for_each_line` reads complete lines from
an offset. The default `read_history` uses it too. Archiving needs nothing more: the defaults copy
the one file with zstd.

**A file that is rewritten** (an agent that saves the whole session on each turn). There is no
offset to continue from. The stamp still says that the file changed. Let the marker say what was
read, for example the number of messages and a hash of them. If the file still starts with what was
read, return only the new messages; if not, read it all and set `replaces`. Reading everything every
time is also correct, only slower. Archiving is the default as well.

**A folder** (an agent that keeps a session in several files). Make the stamp from the whole
folder, for example the total size and the newest modification time of the files. The marker names
whatever the adapter needs to go on: a file and an offset in it, a count of files. Override
`archive` to write a folder of compressed files, or one tar.zst (`archive::compress_file` and
`decompress_file` do one file), and `unarchive` to make the folder again. `archive_name` is the
name of the copy, `<id>` for a folder. `transcript_stamp` must give the stamp of the folder, so that
eye copies it again when it changed.

**A SQLite database** (an agent with a database per session, or one database for all). Open it
read-only to read, and take care not to hold it open or locked: the agent writes to it. A rowid or
a version number makes a good marker, together with whatever tells that rows were rewritten. A
database often does not change size when a row is added, and a database in WAL mode may not change
its file time until a checkpoint, so make the stamp from the folder, the `-wal` file or a cheap query,
not from the main file alone. Archive a consistent snapshot, not a copy of the live file: `VACUUM
INTO` or the backup API, then compress it. `tests/support/folder_agent.rs` does this.

## Turn events by agent

Every adapter reports the kinds its files allow. One rule is the same for all of them: a turn gets one `end`, at the time of the agent's last activity in it, once the turn is known to be over (the next prompt arrives, or Codex says `task_complete`). The last turn of a session has no `end` until then. Turns of sessions in an excluded or temp folder are not kept (they are not indexed), and with `[clock] enabled = false` nothing new is kept. A prompt (same time and length) or an `end` (same time) that a forked session copied from its parent is kept once. `yes` is read and seen in real files or in the agent's own schema checked against a real export, `unconfirmed` is implemented from fixtures or documentation and not yet seen in a real file on the machines eye was built on, `no` cannot be told from the files (the footnote says why).

| Kind | Claude Code | Codex CLI | agy | OpenCode |
|---|---|---|---|---|
| `prompt` | yes | yes | yes | yes |
| `end` | yes | yes | yes | yes |
| `interrupt` | yes | unconfirmed | no [1] | unconfirmed |
| `tool` | yes | yes | yes | yes |
| `tool_error` | yes | yes | yes | unconfirmed |
| `refusal` | yes | unconfirmed | yes | unconfirmed |
| `think` | yes (`signature`) | unconfirmed (`reasoning_tokens`) | yes (`thinking_chars`) | yes (`reasoning_tokens`) |
| `compact` | yes | unconfirmed | no [2] | unconfirmed |

1. agy writes no step for a stopped turn: a conversation shows only steps with status `DONE`, `ERROR`, `RUNNING` and `INVALID`, none of them a cancel.
2. agy keeps no compaction step in its log.

What each adapter reads:

- **Claude Code.**
  - `prompt`: what the user typed, by one rule that the conversation reader (which the correction pass uses to find the reply before a prompt) shares, so a prompt that is counted can be judged: a `user` line whose `message.content` is a string, or the text blocks of list content (a pasted image), with injected tags removed, unless it is `isMeta`, a compaction summary, a background-task notice, a bare slash command (`/clear`) or an interruption notice. A prompt that begins with a paste counts, and so does a slash command with arguments (`/review-pr 12`). Two more places hold what the user typed: the comment on a refused tool call, which is the end of the tool result's own text after "the user said:", and a prompt typed while the agent worked, which is only an `attachment` line of type `queued_command` with human origin and mode `prompt`.
  - `interrupt`: `[Request interrupted...` as that string or as a text block of list content.
  - `tool`: every `tool_use` block of an `assistant` line. `tool_error`: a `tool_result` with `is_error`; it is a `refusal` only when the result is Claude Code's own wording for a permission decision: it begins "The user doesn't want to" or "Permission to use" / "Permission for this". A failed command whose output says "Permission denied" or "rejected" is a tool error.
  - `think`: a `thinking` block with a non-empty `signature`; `n` is the signature's length, which grows with the thinking. The text of a thinking block is not stored.
  - `end`: at the time of the turn's last `assistant` line, when the next prompt arrives. A read that stops inside a turn, or at the end of the file, leaves the open turn in the carry, so it is closed once, whenever it is read.
  - `compact`: a `system` line with `subtype` `compact_boundary`. Lines of sub-agents (`isSidechain`) are left out.
- **Codex CLI.**
  - `prompt`: a user message that is not injected context (the prefix list in `codex/rollout/event.rs`).
  - `end`: `task_complete`, at its time, for a turn a prompt began. Codex also writes `task_started` and `task_complete` for tasks the user did not type a prompt for (`/compact`, `/review`, a `!command`); those add no `end` to the turn before them. A turn the user interrupted has no such line, so it ends at its last reply, when the next prompt arrives (as for Claude Code). A `task_complete` that carries an `error` (the model failed) is an `end` with no words.
  - `interrupt`: an `event_msg` of type `turn_aborted` whose `reason` is `interrupted`; a task that a newer one replaced or that ran out of budget writes the same line with another reason and is not one. No local rollout holds one; the type is the one the live state reads (`live.rs`).
  - `tool`: one per call (a legacy rollout's `function_call`, `custom_tool_call`, `local_shell_call`) or per finished item (a paginated rollout's `CommandExecution`, `FileChange`, ...), never both, as the two dialects are not mixed. `tool_error`: a result with a non-zero exit code. `refusal`: an item with status `declined`, or (older rollouts) a call whose output starts with "exec command rejected by user" or "patch rejected by user", which is what Codex hands the model when the user says no. A paginated `FileChange` or `McpToolCall` with status `failed` is also a `tool_error`. A permission prompt itself is only seen by the hook.
  - `think`: the growth of `reasoning_output_tokens` in the thread's token total since the last total, so a total written twice counts once. The totals of the rollouts on the build machine all had 0 reasoning tokens, so a non-zero value is unconfirmed.
  - `compact`: `compacted` and `context_compacted`, two within 5 seconds counting once, also when a read ends between the two lines; neither is in a local rollout.
- **agy.**
  - `prompt`: a `USER_INPUT` step's `<USER_REQUEST>` text. `end`: the last `PLANNER_RESPONSE` before the next `USER_INPUT`.
  - `tool`: one per entry of a `PLANNER_RESPONSE`'s `tool_calls`. `tool_error`: a `GENERIC` result with status `ERROR` or `INVALID`; an `ERROR` is a `refusal` when its error says a permission check failed or the user denied the call (agy's own wording for a denied command). An `INVALID` call (the model wrote it wrongly) never is.
  - `think`: a `PLANNER_RESPONSE` with `thinking` text; `n` is its length in characters. The log has no token count for the thinking (`output_tokens` holds it inside the reply), and the database row of the call has none that could be told from other numbers.
- **OpenCode.**
  - `prompt`: a user message's text parts (not `synthetic` or `ignored`). `end`: `time.completed` of the last assistant message before the next prompt.
  - `tool`: one per `tool` part. `tool_error`: a tool part whose `state.status` is `error`; it is a `refusal` when its error is OpenCode's message for a permission decision ("The user rejected permission to use this specific tool call", "The user has specified a rule which prevents you from using this specific tool call"; the wording is from OpenCode's source, not yet seen in a real session).
  - `think`: `tokens.reasoning` of an assistant message, when above 0. `interrupt`: an assistant message with a `MessageAbortedError`. `compact`: a `compaction` part (older layout) or message (`session_v2`).
  - A session is read whole every time it changes, so its turns are replaced each read. The turns are kept in the archive export (`turns`), which an older eye ignores. An export made before eye kept them gets them when it is read: from its native export when that has the older layout's messages, otherwise from its events (prompts, tool calls and each turn's last reply only).

## Tool calls by agent

An adapter reports every tool call that has its result, with the time it was made, the tool's name, how it ended and, for a shell, the programs it ran, and which of them started a command and did not only come after a pipe (`ToolCall::programs` and `starts`, read by `tools::programs`; `Agent::tool_calls` for a whole transcript, `Delta::tool_calls` while the scanner reads it as it grows, `UsageRead::tool_calls` for a sub-agent's transcript). The core adds them into local days per tool (`tool_day`, `program_day`, schema 19), sub-agents included, and never keeps an argument: names only.

How a call ended is one of six words (`ToolOutcome`). Every call is in exactly one, so `calls` is their sum. The table says which of them each agent can report. **seen** is a record of it in a real file on the build machine; **wording** is a wording or field found in the agent's shipped binary or schema (or, for OpenCode, its 1.x source), with no real record of it; **no** says why it cannot be told. An outcome an agent cannot see is missing from its column, never zero: `Agent::tool_outcomes()` lists the ones it shows (the default is all six), and `eye usage --by tool` prints `-` for the others, names them in the agent's sentence, and carries the list in `agents[].outcomes` of `--json`.

| Outcome | Meaning | Claude Code | Codex CLI | agy | OpenCode |
|---|---|---|---|---|---|
| `ok` | it ran, nothing said it failed | seen | seen | seen | seen |
| `error` | it ran and failed | seen | seen (a failed item, a non-zero exit) | seen (`ERROR`, `INVALID`; a lower bound, as it records no exit code) | wording (a non-zero `exit`, an `error` status) |
| `blocked` | refused before it ran, nobody asked | seen | no [1] | seen (a deny rule) | no [4] |
| `declined` | you said no and the agent went on | seen | wording (status `declined`, "rejected by user") | seen ("user denied") | no [4] |
| `interrupted` | you stopped it at the prompt | seen | wording ("aborted by user", raw calls only) | no [2] | no [5] |
| `unknown` | the tool does not exist | seen | wording ("unsupported call") | no [3] | no [5] |

1. Codex gives a refusal by a rule and one by you the same record (status `declined`, or "rejected by user"), so both read `declined`.
2. agy writes no step for a stopped turn.
3. The three real `INVALID` calls are arguments the model wrote wrongly. No record says a tool does not exist.
4. OpenCode 1.x's messages "The user rejected permission" and "The user has specified a rule which prevents you" are unconfirmed (no record holds them), and the 2.3.2 binary on the build machine has other messages (`Permission.DeclinedError`, `Permission.BlockedError` saying "Permission denied: <permission>" or its reason) with no record of how a part keeps them. So OpenCode does not report `blocked` or `declined`: a refusal reads `error`, and the reports say "not reported" for the two.
5. OpenCode turns a call to a missing tool into a call to its `invalid` tool, which bad arguments become too, and a stopped message is an abort of the message, not of a tool part.

MCP tools go by `mcp__<server>__<tool>` for every agent that says which server a call went to: Claude Code writes it so, Codex's `McpToolCall` item names its `server` and `tool` (a raw call's `namespace` too), and OpenCode writes `<server>_<tool>`, which eye maps from the server names in its `opencode.json` (the config folder's and the session's folder's; names only, read as data, by the one reader that also lists what OpenCode carries: servers switched off and a `.jsonc` file are not read). agy's logs have no MCP call to copy, so its names stay as written, and an agent whose adapter does not say it names MCP calls (`Agent::names_mcp_calls`) is "not reported" in the carried-versus-used table, never "never used".

- **Claude Code.** A `tool_use` block of an `assistant` line is paired by its `id` with the `tool_result` block of a later `user` line, which can come in a later read: a call still waiting is carried (`carry.tools`, and for a sub-agent's transcript after a `;` in its cursor marker), and a result whose call was read before eye kept calls is left out. A call is reported when its result is read, with the time of the call. A call that never gets a result (the session was killed) is not counted. A refusal of yours that the file ends on (you said no and closed the session) has no next message to say whether you interrupted: every read that ends there, a whole read or the scan, reports the call once as `declined` and `ToolCall::provisional` and keeps carrying it, and the read that settles it reports it again. The store counts the call once between them (`tools_waiting:<session>` in `meta` lists what was counted ahead, and goes with the session's rows) and moves it to `interrupted` if the notice was what followed. None of the 1,452 transcripts on the build machine ends that way: the interrupt notice always follows. The result decides:
  - not an error: `ok`;
  - `<tool_use_error>Error: No such tool available`: `unknown`;
  - an error that begins "Permission for this action was denied", "Permission for this command was denied", "Permission to use ... has been denied" (the auto-mode checker, a rule, a built-in check), "PreToolUse:... hook error" or `<tool_use_error>Blocked:` (a rule of Claude Code's own, as it refuses a foreground `sleep`): `blocked`. Counted on the build machine on 4 Dec: 90 of the permission wordings, 1 hook error and 121 `<tool_use_error>Blocked: sleep ...`, all of them errors and every `Blocked:` one a `Bash` call; no other result begins `<tool_use_error>Blocked:`. The clock's refusal event does not read that last one (Claude Code applies it to every session, so it is no steering);
  - an error that begins "The user doesn't want to": `interrupted` when the next message of the conversation is the notice `[Request interrupted by user for tool use]` (it is a line of its own after the result, with bookkeeping lines between, so the call waits in the carry for it), else `declined` (a file that ends on the refusal: `declined` for now, see above);
  - any other error: `error`.

  Only these words at the start of an error result count. A failed command whose output says "Permission denied" or "rejected" (a script that is not executable, a refused `git push`) is an `error`, and so is the error of an MCP server that says "denied" or "not allowed" (`tools::testing::NOT_BLOCKED`, run by the adapter's tests). The command line of a `Bash` call gives the programs (`tools/programs.rs`): each program of a compound line once, without `cd`, assignments, redirections, heredoc bodies, the patterns of a `case` arm, arithmetic, the words of an array, calls of functions the line defines and wrappers (`env`, `sudo`, `timeout`, `time`, `nice`, `nohup`, `stdbuf`, `command`, `builtin`, `noglob`, `xargs`, `rtk`); a path or a local script is `(script)`. `out_bytes` is the size of the result's text. Lines of sub-agents in a session's own transcript (`isSidechain`) are left out there, and counted from the sub-agent's own file.

  All of this is read from Claude Code's own transcript files, which are not a documented format and can change with a release. The tests copy the shapes counted on real transcripts, so a change in them shows up there.

- **Codex CLI.** One call is one raw call and its output in a legacy rollout (`function_call`, `custom_tool_call`, `local_shell_call`, paired by `call_id`, which can land in a later read: a call waiting is carried in the rollout's carry, and an output whose call an earlier read never kept is left out), and one finished item in a paginated one (`CommandExecution` is `exec_command`, `FileChange` `apply_patch`, `McpToolCall` `mcp__<server>__<tool>`, `WebSearch` `web_search`, `DynamicToolCall` its tool); the raw calls of a paginated file are skipped, never both. A raw call to the code mode program (`exec`), to the older shell tools (`shell`, `container.exec`) or to the local shell has the name its items have, `exec_command`, so one tool is one row in either layout. A command typed with `!` (source `user_shell`) is not a call. A `web_search_call` of a legacy file has no output and counts as `ok`. The call is made at the time of its line (a raw call) or of its item. How it ended:
  - an item: `declined` when its `status` says so, `error` when it says `failed` or the exit code is not 0, else `ok`;
  - a raw call, by how its output begins: "exec command rejected by user" or "patch rejected by user", `declined`; "aborted by user" (the shell tools put "Wall time: N seconds" before it), `interrupted`; "unsupported call: " or "unsupported custom tool call: ", `unknown`; "Script failed" (code mode), or a non-zero exit code in the header (`Process exited with code N`, or `metadata.exit_code` of the older shell tool), `error`; anything else `ok`.

  Only the start of an output counts, so a command that printed those words is not a refusal. Programs: a shell line, or the commands of a code mode program when they are string literals; a command that is an argv array gives its script when it is `bash -lc` and else its first word, since its other words are arguments. A sub-agent's rollout is read whole (`read_usage`) and counted as `sub` calls. Counted on the build machine: 5 rollouts, all paginated, with 2 `CommandExecution` items (1 completed, 1 failed with exit 1) and 2 raw `exec` calls that are the same two commands, so only `ok` and `error` are seen. There is no legacy rollout, no `declined`, `aborted` or `unsupported` record, and the wordings are strings of the shipped Codex binary (the same reading found "Script failed" for code mode). The legacy fixture is therefore from Codex's tools and the binary, and says so.
- **agy.** A `PLANNER_RESPONSE` step lists the calls (`tool_calls`: name and arguments, no id) and the `GENERIC` steps after it hold their results one by one, in the order of the calls, so the calls of a model step wait in a queue and each result takes the first (the carry holds the queue between reads). The next model step or prompt drops a call that got no result, so a missing one cannot shift the pairs after it. The call is made at its model step's time. The result's status says how it ended:
  - `DONE`, or `RUNNING` (a command that went on as a background task): `ok`;
  - `ERROR` whose error begins "permission check failed for": `blocked` when it ends "Matches user-configured deny rule", `declined` when it says `": user denied permission to run command:`, any other reason `blocked`;
  - any other `ERROR`, and `INVALID`: `error`.

  agy records no exit code for a command, so one that exits non-zero reads `ok`, and the failure rate of agy is a lower bound. A sub-agent conversation's log is read whole and counted as `sub` calls. Counted on the build machine: 36 conversation logs with 547 calls to six tools (`search_web` 460, `run_command` 69, `read_file` 6, `manage_task` 6, `update_steps` 5, `write_file` 1) and 546 result steps; in 382 of the 383 model steps that call tools the results are as many as the calls (the other is the last step of a killed session). Results: 523 `DONE`, 5 `RUNNING`, 15 `ERROR` (9 permission checks: 5 deny rules and 4 "user denied"; 4 "no summary returned from GenerateContent"; 1 missing file; 1 task not running) and 3 `INVALID` (arguments the model wrote wrongly). No MCP call and no exit code is in any of them.
- **OpenCode.** A `tool` part holds its call and its result, so nothing is paired. A part that has finished is a call: `ok`, or `error` when the command's `metadata.exit` is not 0; a part with status `error` is `error`, whatever its message says: `blocked` and `declined` are not reported (the 1.x sentences "The user rejected permission" and "The user has specified a rule which prevents you" are unconfirmed, since no record holds them and OpenCode 2.3.2 writes neither). A part that is still `pending`, `running` or `streaming` is left out: the session is read whole again when it changes, which leaves it to the back-fill. A copy in eye's archive keeps the calls it was made with; one made before eye kept them has them only when its native export does, and otherwise is "not counted" (not zero). OpenCode's own sub-agent sessions (rows with a `parent_id`, `parentID` in the older files, and theirs in turn) are no sessions of eye's, and count toward the session they belong to as `sub` calls and as `tok_sub` (`subagents` lists them, `read_usage` reads each whole, like a Codex sub-agent). They are no child streams on the card: nothing in them says whether one is running. Counted on the build machine: no OpenCode session. Its shapes are the real 2.3.2 export of a completed `shell` call (`tests/fixtures/opencode-real`) and OpenCode's schema; every other status and the refusal wordings are best effort.

## Questions asked, by agent

Only Claude Code's questions are read. The core keeps them in `stream` (kind `asked`, one row per question, no schema change), and shows them in the panel (ASKED & ANSWERED) and in `eye show`, searches them in `eye find` and lists your picks in `eye decisions`. The nightly decisions pass (`decisions.md`) works for every agent: it reads each agent's `read_dialogue`. Claude Code's puts the questions (with their options), the record of each answer and the plans it proposed into the conversation, in the order they were written; Codex, agy and OpenCode give theirs whole, one message per turn.

| | Claude Code | Codex CLI | agy | OpenCode |
|---|---|---|---|---|
| Multiple-choice questions and your picks | yes (`AskUserQuestion`) | not read [1] | not read [2] | not read [3] |
| A plan the agent proposed (`ExitPlanMode`) | read for the decisions pass only, whether it was approved is not read [4] | no such tool | no such tool | no such tool |

1. Codex asks with `request_user_input`, which its instructions mention in all 5 local sessions. None of them holds a call of it (the only calls are `exec`), so there is no real record to map.
2. agy: 36 conversation logs on the build machine call six tools (`search_web`, `run_command`, `read_file`, `manage_task`, `update_steps`, `write_file`); none asks a question.
3. OpenCode has a `question` tool, but there is no OpenCode session on the build machine and none in the fixtures taken from a real install.
4. 0 real `ExitPlanMode` calls in the 1,136 Claude transcripts that mention the name (it is in the tool lists; still 0 on 4 Dec), so no real shape to copy. The decisions pass reads the proposal from the call's `input.plan`, the field the tool is documented with and the hook payload eye already tests carries (first 1,500 characters), best-effort: a call without it adds nothing. The approval that comes back is not read.

Claude Code, counted on the build machine (29 Nov): 132 calls with 395 questions in 55 transcripts, all in sessions' own transcripts (none in a sub-agent's file, and side-chain lines are left out). What eye reads is Claude Code's own and undocumented, so it is read defensively and best-effort:

- A `tool_use` of `AskUserQuestion` holds `input.questions` (`question`, `header`, `multiSelect`, `options[].label`). The answer is on the next `user` line, a `tool_result` for the same id, whose `toolUseResult` holds `answers` (an object from each question's text to what you picked: a string, or in 3 of 362 cases a list) and `annotations` (`notes`, what you typed beside a pick). The result's own text is never parsed: it has three wordings.
- A pick that allowed several choices comes back as one string with the labels joined by ", " and then whatever you typed. eye cuts it on the question's own labels, longest first, so a label with a comma stays whole; text that is no label stays one pick. 151 of the 362 real answers (42%) are typed text that is none of the options.
- An error result is a call you turned down (`declined`; all 9 real ones are). What you typed when you did is the line's `userFeedback`, and eye keeps it as the note of the call's first question. An answer with no text, or a question missing from `answers`, is `declined` too. None of the real 362 is empty; the rule is tested on a real shape with the answer taken out.
- Claude Code writes some results twice: a second line with no time and no `toolUseResult` (17 of 132). It is ignored.
- A result whose call an earlier read never saw (eye was not keeping the carry yet) names its questions itself in `toolUseResult.questions`, so an answer is still kept, dated by the answer. A refusal has no questions to read, so one that comes alone is not invented.
- When none of this is in a transcript, the questions are just not there: it is "not reported", never "no questions".

## What each agent carries

The CARRIED table (`carried` in `GET /api/tools`) lists what each agent loads into every session before you type: instruction files, MCP servers and skills, with a size and, where eye can see it, whether it gets used. Two sources fill it, and an agent can have one or both. Names and sizes only are kept: never a command, argument, environment variable, header or URL of an MCP server, and never the text of a file (`tools::context`, `agents::carried`).

- **What a session listed** (`Agent::context_seen` for a whole transcript, `Delta::context` as the scanner reads it, `UsageRead::context` for a sub-agent's file) sets `context_seen`. Only Claude Code reports it. The core adds a read that goes on from the last one with `ContextItem::merge`: a thing listed again (a resume or a compaction does) is as big as its biggest listing, and a skill that ran adds up, so a read in parts gives what a read of the whole file gives. A session's rows are `server` (the tool names, `items` how many), `server_notes` (the server's instructions), `skill`, `instructions` and `skill_used` (a skill or command that ran, `items` how many times), each with the characters the model sees, which is 0 for `skill_used`.
- **What the agent is set up to load now** (`Agent::carried`) is read from its folders when the table is asked for. It is the only source for an agent whose sessions list nothing.

| Agent | A session listed (transcript) | Set up now (files) |
|---|---|---|
| Claude Code | MCP servers (the tool names, and the server's instructions), skills, instruction files; skills that ran | `~/.claude/CLAUDE.md` with the files it imports with `@path`, and `~/.claude/skills/<name>/SKILL.md` |
| Codex | not reported | `~/.codex/AGENTS.override.md`, else `AGENTS.md`; `skills/<name>/SKILL.md` and Codex's own in `skills/.system/`; the `[mcp_servers.<name>]` tables of `config.toml` |
| agy | not reported | `~/.gemini/GEMINI.md`; `config/skills/<name>/SKILL.md` and the skills that ship with agy (`antigravity-cli/builtin/skills/`); the `mcpServers` of `config/mcp_config.json` and `antigravity/mcp_config.json` |
| OpenCode | not reported | `AGENTS.md` and `skill/` or `skills/` of its config folder; the servers under `mcp` in `opencode.json` (`mcp.<name>`, or `mcp.servers.<name>` as `opencode debug config` prints them) |

**Claude Code.** The transcript holds four records eye reads: `deferred_tools_delta` (`addedNames` and `addedLines`, one line per tool name: what the model reads; an MCP tool is `mcp__<server>__<tool>`), `mcp_instructions_delta` (`addedNames`, `addedBlocks`: a server's instructions, named `claude.ai HiBob`, which becomes the id its tools carry, `claude_ai_HiBob`), `skill_listing` (`content`, one `- name: description` line per skill, or `- name (alias): description`; `names` when the version writes it) and the `instructions` attachment (`files` with `type` `User` or `Project`; the memory index, `AutoMem`, is the memory report's). A server's size is the lines of its tool names plus its instructions; a skill's is its listing line; an instruction file's is its text. A project's file is `CLAUDE.md (project)`. Skills that ran come from `Skill` tool calls (`input.skill`) and from slash commands (`<command-name>`); whether a command is a skill is for the report to say, against the listing, so `/effort` is no row. The skills a sub-agent ran (`subagents/*.jsonl`) count for the session; what it listed does not. A line of a side chain in the session's own file is the sub-agent's, counted from its file.

**Best effort.** These records are undocumented internals of Claude Code. They were counted on 1,245 transcripts of versions 2.1.126 to 2.1.332 (`deferred_tools_delta` has 15 shapes by its keys, `skill_listing` 3 and `instructions` 3, and `names` is missing in some listings), so every field is read defensively. A transcript without them says nothing: the session is not counted, and "not reported" is never turned into "nothing loaded". The `carried` shapes of the other agents are less sure: OpenCode's was made on a real OpenCode 2.3.2 in a home of its own; Codex's `[mcp_servers]` and agy's `mcpServers` are the documented shapes, as the real files on the machine this was built on have no server (agy's are empty). A file that is missing, empty, over 1 MiB or not what it should be carries nothing, a server that is switched off (`enabled = false`, `"enabled": false`, `"disabled": true`) is not carried, and a name is kept only when it is a plain name.

**Use.** A server is used in a session when that session, or a sub-agent of it, called a tool named `mcp__<server>__<tool>` (`tool_day`); a skill, when it ran. Use is shown only where eye sees it: for a server of an agent whose tool calls are in the window (every adapter that reports calls should name MCP tools this way), and for a Claude skill. Anything else says "not reported". Project instruction files, project and plugin skills and MCP servers set in a project of an agent other than Claude Code are not read; for Claude Code the transcript lists them all.

## Memory, by agent

What an agent keeps across sessions, how full it is, and what in it nobody opens. `Agent::memory_stores` says where each store is and what the agent loads of it; `Agent::memory_opens` says which of its files a transcript opened. eye measures the folders itself (`memory/`), reads them only for sizes, links, front matter and the words used by the duplicate check, and never keeps, logs or sends what a memory says: the report holds names, numbers and sentences.

| Agent | Where | What it loads | Limit | Opens |
|---|---|---|---|---|
| Claude Code | `autoMemoryDirectory` from `settings.json` or `settings.local.json` in Claude's folder (`~/.claude/memory/` for a folder of your own), shared by every project; without it each project's own `projects/<project>/memory/`. Off by `autoMemoryEnabled: false` or `CLAUDE_CODE_DISABLE_AUTO_MEMORY` in the settings' `env`. A project's own `.claude/settings.json` can name another folder: eye does not go through every project's files, so that folder is not listed. | the first 200 lines or 25 KB of `MEMORY.md` (the index, one line per memory), whichever comes first; topic files are read when the agent needs them | 200 lines, 25,000 bytes (Claude Code's messages call it 24.4 KB). Its own front matter and block comments are not loaded and do not count | `Read` of a file of the store, a shell command that reads one, a `file` attachment |
| Codex | `memories/` of the Codex home, else `memories_v2/`; off until the user turns memories on | `memory_summary.md`; `MEMORY.md`, `raw_memories.md` and `rollout_summaries/` are opened when needed | none documented | not read from transcripts; Codex records `usage_count` and `last_usage` per remembered thread in `memories_<n>.sqlite` (`stage1_outputs`), which eye reads read-only. Codex does not document the unit of `last_usage`: under 10^11 is read as seconds |
| agy | none found. Its prompts describe Knowledge Items (a `knowledge/` folder), but none exists on the machine this was checked on, so nothing is read | | | |
| OpenCode | none: it has rules files (`AGENTS.md`), which are instructions, not memory | | | |

What was counted on real files, read-only: Claude's `Read` calls, `file` attachments and shell commands that name a file of the memory folder, in 30 days of transcripts. The shapes (`assistant` records with `tool_use` blocks, `attachment` records with `type: file` and an absolute `filename`) are Claude Code's own and can change with a release, so they are read defensively and the report says "not read yet" rather than 0 when it has nothing.

- **A shell line reads a file** when it runs `cat`, `head`, `tail`, `less`, `more`, `bat`, `sed` (not `-i`), `awk`, `grep`, `egrep`, `fgrep`, `rg`, `wc`, `nl`, `cut`, `diff`, `jq` or `strings` and names the file with a path (`~/`, `$HOME/` or absolute), with nothing redirecting into it. Not opens: a write or edit (`Write`, `Edit`, `>`, `>>`, a heredoc, `cp`, `mv`, `rm`, `touch`, `sed -i`), a listing (`ls`, `find`, a folder given to `grep -r`), a glob, a path that climbs out of the folder, a sibling folder that starts with the same name, and text inside a heredoc. A read in a script (`python3 -c`) cannot be told from a write and is not counted. The tests name each of these.
- **Sub-agents count** for their session, through `Agent::subagents`.
- **Memory is global, so every session counts**: a session in an excluded or temporary folder, a hidden one or one a script started opened a file as much as any other, and its read counts. `eye forget` removes sessions from eye and never touches a memory folder, which eye only reads.
- **What eye keeps** is in `meta` (`memory_opens:<agent>`): the store, the file's name, a short hash of the session and the time of its last open. No session id, folder path or text. A transcript that changed is read again whole and merged by the same key, so reading twice adds nothing.
- **The window is 30 days.** The oldest transcript the agent still has says how far back the opens reach (a new install, or a short `cleanupPeriodDays`, has less). With fewer than 30 days the report says how many, and says that stale cannot be told yet.

## Codex CLI: what a real second agent needed

`src/agents/codex/` reads one rollout per session, and what it had to settle is typical:

- **Which files are sessions.** `files.rs` finds `sessions/YYYY/MM/DD/rollout-*.jsonl` and `archived_sessions/`, one file per thread id (the newest wins), and reads the first line of each once to leave out what Codex's own picker leaves out: `codex exec` runs, helper threads and sub-agents. A sub-agent is a child stream of its parent and its tokens count apart (`subagents`, `read_usage`).
- **Two dialects in one folder.** Older rollouts write prompts and replies as `user_message` and `agent_message` events, newer ones as `item_completed` events. `rollout.rs` decodes both into one `Event`. Prompts come only from those events, never from the model's own copy of the conversation, which holds the injected `AGENTS.md` and environment text.
- **Tool calls are written twice.** A newer (paginated) rollout records each call as the model's raw `response_item` and as an `item_completed` item (`CommandExecution`, `FileChange`, ...) with the command, its output and exit code, or the files changed. Codex runs tools through code mode, so the raw call is a JavaScript program. The items are what eye reads: commands, commits, pull request links (also in the result of an MCP or dynamic tool call, `results.rs`), changed folders and the tool count. Codex has no counterpart of Claude Code's published artifact pages, so there is no such output for it. The raw calls of such a file are skipped (every line of a paginated file has an `ordinal`, a legacy one has none). A legacy file has only the raw calls, and `script.rs` reads the commands and patches out of a code mode program when they are plain string literals; otherwise the summary's tail says `exec`.
- **Totals, not increments.** Every `token_count` line is the thread's total so far. The `Delta` holds the new total minus the one kept in the `carry`, and a total that went down means "read again" (`replaces`). The folder works the same way: the last turn's folder is where a resume belongs, so a change makes the adapter read the file again from the start.
- **A rename is in another file.** `/rename` writes `session_index.jsonl`, not the rollout, so the adapter folds the time of the rename into the stamp and eye reads the session again.
- **Live status without a status file.** An open session holds a lock on `thread-writer-locks/<id>.lock`; `live.rs` tries a shared lock and lets go at once. Busy or idle is the last of `task_started`, `task_complete` and `turn_aborted` at the end of the rollout. A permission prompt is not on disk, only the hook sees it, so the adapter says `live_status_shows_prompts` is false: while a `PermissionRequest` is recorded the session is `waiting` (Needs you, blocked), not `busy`. Nothing says the prompt was approved, so the next `PostToolUse` ends it: late for a long command (the card stays in Needs you until it finishes), early when another tool call finishes first.
- **No session id up front.** `start` returns a plan without one, and the scanner links the idea to the session that begins in its folder afterwards (`ideas::link_sessions`).
- **Hooks.** `hooks.json` has the shape of Claude's `settings.json`, so both adapters use `hooks_file.rs` with their own events and command. Codex runs a hook only after the user trusts it once; eye can say so and cannot see it. `PostToolUse` runs after every tool call and carries its output, so its queue line keeps only the session id.
- **Summaries.** `ask` runs `codex exec` with the flags that keep it from leaving a session behind or running the user's own hooks, checks once with `--help` that this version has them, and hands over the schema in the strict form Codex wants (`additionalProperties: false`, every property required).

## Where a session was started

Each session has an `origin` (schema 17): `terminal`, `headless`, `app`, `desktop`, `ide`, `web`, `night`, or none when unknown, and the `origin_raw` it came from. The board names it in the card's top line and the panel's facts line for everything but `terminal`, the picker preview says "started from: an app (sdk-ts)", and `eye ls --origin app` filters. `Delta::origin_raw` carries the raw value from the first line that has it, `Agent::origin_raw(path)` reads it from the first lines of a transcript (the backfill for sessions indexed before), and `agents/origin.rs` maps raw values to words in one place. A session whose folder is under `<eye home>/night/` is `night`, whatever it wrote. Summaries run with `--no-session-persistence`, so they leave no session behind to label.

| Agent | What it writes | Maps to |
|---|---|---|
| Claude Code | `entrypoint` on its lines | `cli` terminal; `sdk-cli`, `claude-code-github-action` headless; `sdk-ts`, `sdk-py`, `mcp` app; `claude-desktop`, `claude-desktop-3p`, `local-agent`, `claude-coworker*` desktop; `claude-vscode` ide; `remote*`, `ssh-remote`, `claude-in-slack`, `claude-in-teams` web |
| Codex | `originator` and `source` of `session_meta`, joined as `originator/source` | the source first: `vscode` ide, `exec` headless, `mcp` app, `custom:atlas` and `custom:chatgpt` desktop; else the originator: `codex_cli_rs`, `codex-tui` terminal, `codex_exec` headless, `codex_vscode` ide, `codex_atlas`, `codex_chatgpt_desktop` and `Codex …` desktop |
| agy | `source` of the summaries row (empty in every conversation seen on agy 1.5.14); and its own process log, `Print mode: conversation=<id>`, for a `-p` run, which eye stores as `print-mode` | `print-mode` headless; `CORTEX_TRAJECTORY_SOURCE_CLI` terminal, `_SDK`, `_PYTHON_SDK`, `_AGENT_API` app, `_VSCODE` ide, `_ASYNC_*` web (the enum of agy's binary; none of these was seen on disk); a terminal conversation has none |
| OpenCode | nothing | none (OpenCode keeps no origin on a session: its row has no field for it) |

The Claude Code values are the ones its 2.1.311 binary knows (`CLAUDE_CODE_ENTRYPOINT`); the docs do not list them. The Codex ones are from its `default_client.rs` and from rollouts. A value that is not in the table is stored raw and maps to none.

## Antigravity CLI and OpenCode

What works for each (a dash is "not offered"):

| | Claude Code | Codex CLI | Antigravity CLI (`agy`) | OpenCode |
|---|---|---|---|---|
| Sessions on the board, picker, search, usage | yes | yes | yes | yes |
| Read incrementally | byte offset | byte offset | byte offset of the JSON log | no: a session is read whole when its stamp moves |
| Prompt history of deleted sessions | yes | none | `history.jsonl` | not possible: `prompt-history.jsonl` keeps only `text` and `pasted`, no session id, time or folder |
| Conversation, summary tail | yes | yes | yes | yes |
| Resume | `claude --resume` | `codex resume` | `agy --conversation <id>` | `opencode --session <id>` |
| Fork | yes | yes | not possible (agy has no fork flag or command outside its TUI) | not possible: only `opencode run --fork`, which is headless; the terminal UI has no `--fork` flag |
| Start an idea | yes | yes (no session id up front) | `agy -i <prompt>` (no id up front) | `opencode --prompt <text>` (no id up front) |
| Tokens and usage by model | yes | yes | yes (model from the database) | yes |
| Live status | status files | writer lock + hooks | presence lock + summaries row + database (busy, idle, waiting) | turn times on the session row + plugin (running, idle, waiting on a permission) |
| Hooks installed | yes | yes | yes: a plugin of eye's (`SessionStart`, `Stop`) | yes: a plugin in `~/.config/opencode/plugins/` |
| Summaries (`ask`) | `claude -p` | `codex exec` | `agy -p --output-format json --json-schema` (summaries only: not asked to judge corrections, one question at a time) | `opencode run --format json --archived --agent eye-ask` with a JSON-only prompt, validated, one retry |
| Archive | one file | one file | folder: database snapshot + summaries row + the conversation's folder; a restore is resumable | one file with eye's reading and `opencode session export`; restored with `opencode session import` |
| Sub-agents | child streams | child streams | child streams (`parent_conversation_id`) | no child streams; their calls and tokens count toward the session (`parent_id`) |
| `/eye` skill | yes | yes | yes (`~/.gemini/config/skills/eye`) | yes, as a command (`~/.config/opencode/commands/eye.md`) |
| Plan limits | yes | yes | not possible: agy keeps none on disk | not possible: OpenCode keeps none on disk |
| Night shift | yes | yes | only with `allow_unsandboxed` (its `--sandbox` is unverified); no fork | only with `allow_unsandboxed` (no sandbox); ideas only (no fork) |
| Cost estimate | yes | yes | yes (Gemini prices; GPT-OSS has none) | yes (free models cost 0; Anthropic and OpenAI models priced) |
| Remote Control link | yes | no | yes, from agy's process log | no |
| Forget `--transcript` | yes | yes | yes, also its history lines and cache entries | yes |

**Antigravity CLI.** Built on a real install (agy 1.5.1, rechecked on 1.5.14). A conversation is `conversations/<id>.db`, a SQLite file of
protobuf blobs, with a folder `brain/<id>/` beside it. eye reads the plain JSON log agy keeps there
(`.system_generated/logs/transcript_full.jsonl`: one line per step, with the prompt, reply, tool calls and the
tokens and (from 1.5.14) the model of each model call), the model of older calls from the database (the one protobuf field eye decodes), titles
and folders from `conversation_summaries.db` and prompts from `history.jsonl`. The session is the folder
`brain/<id>/`; its stamp folds in the database, its write-ahead log and the summaries row, so a title that agy
writes later is noticed. agy's databases are in WAL mode and SQLite cannot open one read-only once agy has exited (no `-wal`, no `-shm`); eye then opens it as it is (`immutable=1`). Conversations without a log and the ones eye starts for summaries
(a folder named `eye-ask-<uuid>`; agy has no flag to leave nothing behind) are not sessions.

- **Live status** (`live.rs`). agy holds an exclusive `flock` on `presence/<id>.lock` while a conversation is open (held from the start, released on quit; the files stay behind, so a lock that can be taken means closed). The summaries row says `CASCADE_RUN_STATUS_RUNNING` while a turn runs and `..._IDLE` after: busy and idle. A tool call that waits for approval is the last row of the conversation's `steps` table with status 9 (`CORTEX_STEP_STATUS_WAITING`, 3 is done): `waiting`, "permission prompt". It is in the database only; the JSON log writes a step when it is done. A step waiting for something other than a tool approval is shown as "a question" (not seen, so not verified). Checked in a real session with `rm`, which agy asks to approve.
- **Remote Control** (`--remote-control`, `/remote-control`). The link is not in the database or in presence. agy's process log (`log/cli-<time>.log`, one per `agy` process) has `[remote-control-<uuid>-v2] ... Connection status: Connected`, and the person is shown `https://antigravity.google.com/r/<uuid>-v2`; `Created conversation <id>` in the same log ties it to the conversation. eye sets `remote_url` while that connection is up. It is the process's link, so it covers every conversation that process opened. The same logs have `Print mode: conversation=<id>` for a `-p` run: that is how eye knows it was headless (a live `-p` run reports the entrypoint `sdk-cli`).
- **Sub-agents.** agy's `invoke_subagent` makes a conversation of its own: a row with `parent_conversation_id`, `agent_name` (`self`) and `nesting_depth`, its own `brain/<id>/` log (and no presence lock), and `brain/<parent>/.system_generated/subagents/<id>.json` with the role the parent gave. eye shows them as child streams of the parent (title = role, detail = kind, finished when its turn is not running) and counts their tokens apart.
- **Hooks.** agy reads `hooks.json` from a workspace's `.agents/` folder and from a plugin; there is no global hooks file, but a plugin in the global folder `~/.gemini/config/plugins/<name>/` is loaded in every conversation (checked: `agy plugin list` shows it and its hooks ran in a real session). `eye install` writes the plugin `agent-eye` there (`plugin.json`, `hooks.json` with `SessionStart` and `Stop`); nothing of another tool is touched, and `uninstall` removes only it. agy waits for each hook and a `PreToolUse` hook that prints no decision can block the tool, so eye listens to no tool event and every command ends in `echo '{}'`, an empty decision, whatever eye did. `Stop` hooks were not seen in a `-p` run; the file-based status does not need them. The hook payload is camelCase JSON with `conversationId`, `cwd` and `transcriptPath`; the queue line keeps the session, the folder and the end of the last reply (to tell a question from a finished job).
- **The `/eye` skill** is `~/.gemini/config/skills/eye/SKILL.md` (`skill/SKILL.agy.md`, the Codex text with Antigravity's name; it says agy cannot fork). `eye install` updates it after an upgrade, like the others.
- **Summaries, one at a time, and no judging.** `ask` runs `agy -p ... --mode plan --sandbox` in a folder named `eye-ask-<uuid>` and deletes the conversation it made. Questions run one at a time (a lock in eye's work folder): the clean-up leaves `history.jsonl` and the caches alone while any conversation is open, and a question running beside it holds one, so its prompt could stay in agy's up-arrow history. `judging_locked_down` is false: the flags are tested, but plan mode and `--sandbox` have not been checked on a real agy with a hostile user config (`security.md`), so agy writes summaries, as it did before 0.5, and is not asked to judge corrections.
- **Cost.** The log names the model of each call (`gemini-3.8-flash-low`) and the database a display name (`Gemini 3.8 Flash (High)`); both are priced (see `usage.md`).
- **The archive copy** is a folder (`eye-conversation.db.zst`, a `VACUUM INTO` snapshot, `eye-summary.json.zst`, the conversation's row, and every file of `brain/<id>/` compressed under `files/`, without `scratch/` and files over 8 MiB). Restoring into agy's own folder puts the snapshot at `conversations/<id>.db` and the row back, so `agy --conversation <id>` opens the conversation after agy deleted it (checked on a real conversation: deleted, restored, resumed with `agy -p --conversation`). A copy read for the board keeps its snapshot beside it.
- **Forgetting** (`eye forget --transcript`) removes the folder, the database and its `-wal`/`-shm`, the presence lock, `annotations/<id>.pbtxt`, the row (zeroed: `secure_delete`), the conversation's lines in `history.jsonl` (so nothing is left in agy's up-arrow history) and its entries in `cache/last_conversations.json` and `cache/conversation_metadata.json`. agy's process logs under `log/` name the id and are left alone.
- **Not possible.** Fork: no flag or command outside the TUI. Plan limits: agy keeps none on disk. Origin of a terminal conversation: `source` is empty in every row seen. A `-p` night run is not confined by anything eye could verify (see `night.md`). Not read: commits and folders as outputs, background tasks.

**OpenCode** (checked on a real OpenCode 2.3.2, run with `XDG_*` folders of its own and free models). The adapter
follows the structs of sst/opencode v2.3.2 (and v1.1.1 for the older files) and is tested in all three layouts: the
`session_v2` tables, the older `session`/`message`/`part` tables (both in `opencode.db`, found in
`$XDG_DATA_HOME/opencode` or `~/.local/share/opencode`) and the JSON files of v1.0 and v1.1
(`storage/session|message|part`). A session of a database is no file, so its transcript path is `<db>#<id>` and
`transcript_exists` asks the database. Sub-agent sessions (with a parent) and sessions created `--archived` are left
out. The older table and JSON layouts are tested on synthetic data only. What is on a par with Codex, and what is not:

- **Live status.** OpenCode runs its sessions in a background service, so there is no lock or process per session.
  Its session row has `time_busy` (a turn started) and `time_idle` (it ended): a turn is open while the last one is
  `time_busy`, and a session whose turn ended less than 10 minutes ago still shows as idle (`live.rs`). A permission
  prompt is on no disk; the plugin sees it (below), so `live_status_shows_prompts` is false and a prompt the plugin
  recorded turns `busy` into `waiting` (Needs you, with `allow shell: <command>`) until the plugin says it was
  answered (`permission.replied`, which is exact, unlike Codex's next `PostToolUse`). Checked with the real terminal
  UI: running, then waiting with the command, then idle after the answer.
- **The plugin** (`plugin.js`, installed by `eye install` as `<config>/plugins/agent-eye.js`, removed by `eye
  uninstall`, checked by `eye doctor`, updated by `eye install` after an upgrade). It subscribes to OpenCode's
  events and, for `session.created`, `session.execution.started`, `permission.asked`, `permission.replied` and
  `session.execution.succeeded|failed|interrupted`, runs `agent-eye hook <Event> --agent opencode` with a small JSON
  payload (one hook at a time, in order: two hooks racing wrote a reply before its question). It never changes what
  OpenCode does, never waits for eye and fails silently. OpenCode loads it at its next start (`opencode reload`). A file
  named `agent-eye.js` that is not eye's is never overwritten or removed, and OpenCode's other plugins, commands and
  `opencode.json` are never touched.
- **Summaries and judging** (`headless.rs`, `lockdown.rs`). `opencode run --format json` cannot answer with a schema,
  so the prompt asks for one JSON object, the last message's text is validated against the summary schema, and an
  invalid answer is asked again once. The run is `--archived` (out of its lists) and its session is deleted afterwards,
  also after an invalid answer or a timeout, so nothing shows in eye or OpenCode. Every question runs in one folder
  (`opencode-ask` in eye's work folder, so OpenCode keeps one project for all of them) with a session title of its own
  (`eye-ask-<uuid>`), which is how a timed-out run is found without touching another question's. It runs as an agent of its own
  (`--agent eye-ask`, defined only in the run's inline config) with every permission denied and every tool off, and the
  MCP servers your config declares (their names come from `opencode debug config`; when it cannot say, nothing is
  asked) switched off. A run that answers without naming its session is found by its title too. Every `opencode`
  command eye runs (`run`, `run --help`, `models`, `debug config`, `session`, `--version`) is `--standalone` (a private
  server: eye never starts or uses OpenCode's background service) and carries the same config with `autoupdate: false`
  and `OPENCODE_DISABLE_AUTOUPDATE`, so eye never updates OpenCode. Checked on a real OpenCode 2.3.2; the corrections
  pass asks OpenCode too (`security.md`). The default model (`default_summary_model`) is `free`: the small `-free`
  model that `opencode models` lists (their names change); `[summary] model` names another.
- **`/eye`.** `eye install` writes `<config>/commands/eye.md` (the skill, adapted, with the `/eye`-alone overview);
  OpenCode's terminal UI and API expand it (`opencode run "/eye"` does not: it sends the text as a message). The
  command is read at OpenCode's next start. Checked through the API: it ran `eye ls ...` and answered.
- **Archive and restore.** The archive keeps what eye reads and `opencode session export`. Restoring runs `opencode
  session import` (the session keeps its id and `opencode --session <id>` resumes it); a copy made without OpenCode
  there reads but is not put back, and says so. eye reads OpenCode's database and writes to it in one case only:
  `eye forget --transcript` deletes a session's rows itself, in one transaction (it waits up to a second for the
  database's lock), also while OpenCode is running; the session is refused only when it is open. It removes the rows of a
  fork or an archived session too; a fork is a session of its own, its parent stays.
- **Prices.** A model named `…-free` (or `…:free`) costs 0; a `provider/` prefix is ignored (`anthropic/claude-…`,
  `openai/gpt-…`), so the Claude and OpenAI lists apply. Google's models have no price here: an unknown model shows no
  cost, never a guess.
- **Plan limits: not possible.** They are the provider's and OpenCode writes none to disk (a weekly limit on a night
  run is refused with that reason).
- **Origin: not possible.** A session row, its messages and its events carry no field for how it started (terminal,
  `run`, server, web).
- **Night shift.** `opencode run --standalone --auto --agent eye-night` in the run's folder, with a config for that run
  only (`OPENCODE_CONFIG_CONTENT`, which only a private server reads; `night.md`): `bash` allowed except `git push`,
  `git remote`, `gh`, `ssh`, `scp` and the publish commands, edits allowed, `external_directory` and sub-agents denied,
  the folder's MCP servers off, no update, for every agent and again for `eye-night`, so your config's agent
  permissions cannot beat them. These rules match the text of a call; a shell command can still write anywhere, so a
  run is refused (in the plan, with the reason) unless `[night] allow_unsandboxed = true`. `[night] opencode_model` picks a model. "Continue tonight" needs a fork, which OpenCode does
  not offer from its terminal UI, so only ideas run.
- **Fork: not possible** in the terminal UI (`opencode --session <id> --fork` is "Unrecognized flag"). `opencode run
  --fork --session <id> <message>` forks headlessly; eye does not offer it as a board action.

## Adding an agent

1. Make `src/agents/<id>/mod.rs` with a type that implements `Agent`. Start with the required
   methods and a `build(&AgentCfg) -> AgentRef` function that reads `[agents.<id>] dir`.
2. Add the id to `factory()` and `registered_ids()` in `src/agents/mod.rs`, next to `claude`, `codex`, `agy` and `opencode`.
3. Turn it on in `config.toml`: `[agents] enabled = ["claude", "<id>"]` and, if its files are not in
   the usual place, `[agents.<id>] dir = "..."`. `eye install` does the first part for an agent
   whose `detect` finds it.
4. Add the optional parts one at a time: live state, hooks (`hook <Event> --agent <id>`; the form
   without `--agent` means Claude Code and must keep working), sub-agents, history, summaries,
   install and doctor.
5. Test it the way `tests/agents.rs` does. `tests/support/fake_agent.rs` is a complete adapter in
   about 150 lines with its own file format: it is registered with `agents::register` and then runs
   through the scan, the board API, search, resume commands, conversations, the archive and ideas
   next to Claude Code. `tests/support/folder_agent.rs` is a second one that keeps each session as a
   folder with a SQLite database; `tests/agent_storage.rs` runs all three together and checks the
   marker, a session that is rewritten, and the archive of a folder.

Things an adapter must not do: run a shell with session data in it (return arguments, eye quotes
them), write outside the agent's own folders, or read credential files.

## The archive

The archive keeps a copy of each session per agent. Claude Code's are under `archive/<project dir>/`,
every other agent's under `archive/@<id>/<project dir>/`, named by `archive_name` (`<id>.jsonl.zst`
by default). eye decides where and when; the adapter decides how:

- `archive(path, copy)` writes a copy of the session at `path` to `copy`, a path that does not exist
  yet. It may make a file or a folder. Make files readable by their owner only.
- `unarchive(copy, dest)` makes the session again at `dest`, a path that does not exist yet. The
  result must read the same as the original.

eye uses `unarchive` in two places. Restoring a deleted session before it is resumed (the original
path, written through a temporary name and then renamed). And reading the conversation of a session
the agent has deleted: eye restores a copy into a temporary folder in `~/.agent-eye/tmp`, hands that
path to `read_conversation`, and removes it afterwards. So the same code reads a live session and an
archived one.
