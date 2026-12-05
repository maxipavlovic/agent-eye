# Usage, cost and plan limits

`eye usage` answers "what did my sessions use and what would that cost" by day, project, agent, model or session, and shows where your plan limits stand. The board has the same in its USAGE panel.

**Every cost here is an API-equivalent estimate, not your bill.** It is the tokens a session used, priced at the vendors' list prices for pay-per-token API use. A subscription is a flat fee, so what you pay does not move with these numbers; they tell you which work was heavy, and what it would have cost on the API.

## The command

```sh
eye usage                      # the last 7 days, by project
eye usage --month --by agent   # the last 30 days
eye usage --days 14 --by model
eye usage --week --by session  # top sessions first
eye usage --days 14 --by-day   # one row per day
eye usage --week --json        # the same data the board gets
eye usage --month --by tool    # tool calls instead of tokens
```

`--days N`, `--week` (7) and `--month` (30) count local days, today included. `--by` is `project` (the board's project names; tiny projects, and temp folders when `[exclude] temp = false` lets them in, fold into one `other (N)` row), `folder` (one row per folder), `agent`, `model` or `session`. Rows are sorted by estimated cost, then by tokens; the last row is the total. Columns are input, output and cache tokens (cache writes plus cache reads) and the estimated cost.

The plan limits come first, one line per window, with when they were seen:

```
Codex: 23% of the weekly limit, resets Mon 09:00 (seen 12 min ago)
Claude: 41% of the 5-hour limit, resets 18:00 (seen 3 min ago)
```

A window whose time has passed reads "window has reset since": the percentage is old news. Nothing is guessed: a limit is shown only as the agent last reported it.

`eye show <id>` and the picker's preview show the tokens and the estimate of one session.

## Tool calls

`eye usage --by tool` counts what the agents did in the same window instead of what they used: calls per tool, with how each one ended, and the share that ran inside sub-agents (they count toward their session, as their tokens do).

```
2026-10-31 to 2026-11-29 (30 days), by tool
Claude: 68,988 calls, 75% inside sub-agents. 2.7% failed, 52 blocked, 2 declined, 22 stopped by you, 57 to tools that do not exist.
tool    calls  failed  blocked  declined  stopped  unknown  results
Bash   48,520   1,652       52         0       15        0   123 MB
```

- **failed** is a call that ran and went wrong (a non-zero exit, an error result). A non-zero exit is not always a mistake: `grep` exits 1 when it finds nothing.
- **blocked** is a call the agent's permission checker, a rule or a hook refused before it ran. **declined** is a call you said no to while the agent went on (or, when the session ended there, with nothing after it to tell: it moves to **stopped** if the interrupt notice comes later); **stopped** is one you interrupted at the prompt. **unknown** is a tool that does not exist.
- **results** is the size of what the tool put back into the conversation, which is what a tool costs in context.
- `--json` also has the programs shell lines used, as `--by program` ranks them (below), a row for each MCP server with the counts of its tools added up (`servers`), and the `totals` the last line of the table prints.

Names only are kept: tool names, MCP server names and bare program names, never a command line, path or argument. Hidden sessions, sessions of a quiet origin (`[board] quiet`), folders `[exclude]` leaves out and agents that are switched off are left out of the numbers. Sessions read before tool calls were kept are counted in the background, a few per daemon tick (`eye usage --by tool` does all of them); a transcript that is still growing waits for the next scan. A database counted by `0.6.0-rc.1` is counted again the same way, once, the first time the back-fill runs, because the rules for programs and for a refusal a session ends on changed (`meta` `counting_version`; a session whose transcript and archive copy are both gone keeps what it had). All four agents report tool calls, but not every outcome. An outcome an agent cannot see is shown as `-` (and named in its sentence, and left out of `agents[].outcomes` in `--json`), which is not the same as none. What each agent reports (why, in `docs/agents.md`):

- Claude Code: ok, failed, blocked, declined, stopped, unknown. Blocked includes the foreground `sleep` that Claude Code's own rule refuses before it runs.
- Codex: ok, failed, declined, stopped, unknown. A refusal by a rule reads as declined, so blocked is not reported. A command is one tool name, `exec_command`, whichever of Codex's two file layouts it is in.
- agy: ok, failed, blocked, declined. It records no exit code, so its failed count is a lower bound, and its sentence says so; a stopped turn and a missing tool leave no record.
- OpenCode: ok and failed. A refusal reads as failed: blocked and declined are not reported, since OpenCode 2.x, the only version seen, writes neither in a form eye can tell from an error. The 1.x wordings ("The user rejected permission", "The user has specified a rule which prevents you") are unconfirmed: no record holds them, so they are not read. OpenCode's own sub-agent sessions count toward the session they belong to, as sub-agents do for the other agents.

### Programs

`eye usage --by program` ranks the programs the shell lines ran by how often each one **starts a command**: it follows `&&`, `||`, `;`, `&` or a new line, or begins the line. `cd`, variable settings and the words that only open a clause (`do`, `then`) are not programs, nor are the patterns of a `case` arm (`NONE)`, `start|stop)`), arithmetic (`((i++))`, though a command substitution inside it is read), the words of an array (`names=(a b)`; one the line then runs, `cmd=(git log); "${cmd[@]}"`, is `git`) or the call of a function the line defines (`command git` and `builtin git` still run `git`), and a wrapper such as `timeout`, `sudo`, `env` or `xargs` is stepped over to the command it runs. In `cd x && git log | head && cargo test`, `git` and `cargo` start commands and `head` only filters one.

```
2026-11-05 to 2026-12-04 (30 days), by program
program    starts     lines
grep       14,952    20,378
git         4,769     4,769
Used as filters after a pipe: head (20,058), tail (5,940), cut (4,952), sort (1,169).
starts: lines where the program began a command, after && || ; & or a new line. lines: every line that used it.
```

- **starts** is the number of lines in which the program began a command; **lines** is every line that used it. A line counts once per program, however many times it uses it, and a program that starts one command and filters another in the same line is a start.
- A program is a **filter** when more of its lines have it only after a pipe than start a command with it (`lines - starts > starts`). Filters are left out of the ranking and named in the line under it, the most piped first, with the number of lines that used each only after a pipe.
- A path or a local script is counted as `(script)`. There is no failure rate per program: one failed line cannot say which of its programs failed.
- `--json` is the report that `--by tool --json` prints: `programs` is `[{program, starts, lines}]` and `filters` is `{programs: [{program, piped}], text}`, where `text` is the sentence the terminal prints (empty when no program is used mostly after a pipe).

## What each agent carries

`carried` in `eye usage --by tool --json` (and in `GET /api/tools`) is one list for all agents of what they load into a session before you type: instruction files, MCP servers and skills. Each row has the agent, the kind, the name, where it comes from (`global`, `project`, `plugin`, `connector`, `built-in`, `config`), a size in tokens, how many of the window's sessions carried it, in how many of those it was used, and the server's words for them: the size ("about 1.7k tokens"), the use ("used in 5 of 82") and, when those do not say it all, a note ("Configured.").

- **Carried and never used comes first.** The rest follows, each group by what it took over the window: its size in every session that carried it. A size eye cannot see (an MCP server's tool schemas, for an agent that does not list them) is null and comes last in its group.
- **The size is an estimate: the characters of the text divided by four.** For Claude Code it is what the session's listing gave the model: a server's tool names and its instructions, a skill's line (its name and description, not the file), an instruction file's text. The ranking is reliable, the totals are rough: a tokenizer would give other numbers, and a server's tool schemas are not in any listing.
- **Use is not reported where eye cannot see it.** `used` is null, never 0, for a skill of an agent other than Claude Code, for a server of an agent whose tool calls are not in the window, and for a server of an agent whose records never name an MCP call (agy): its rows say "not reported" and why, never "never used". Instructions and memory are "always loaded". Claude Code is the only agent whose sessions list what they loaded, so only its rows say how many sessions loaded a thing; the others say "Configured", and the sentence under the table says so.
- **Turning something off stays with each agent:** `/doctor` in Claude Code, and the config file of the others.

The window is the same days as the tool calls. A session counts in it by its last activity, and a session whose transcript has no listing (an older Claude Code) is not counted for what it did not list. Hidden sessions, a quiet origin, `[exclude]` folders and agents that are switched off are left out, as for tool calls.

### In the terminal and on the board

`eye usage --by carried` prints that list as a table, the rows and their notes exactly as the server wrote them, carried but unused first:

```
2026-11-05 to 2026-12-04 (30 days), carried
agent   kind  name         from       size              used            note
Claude  mcp   Claude Data  connector  about 900 tokens  used in 0 of 62
Codex   mcp   docs         config     unknown           used in 0 of 5  Configured.
```

- **size** and **used** are the server's `size_text` and `used_text`: `unknown` when `tokens` is null, and `not reported` when `used` is null; neither is ever printed as 0. `used in 0 of 62` means the server was loaded in 62 sessions and used in none.
- `--days`, `--week`, `--month` and `--json` work as for the other `--by` values, and `--json` is the report `--by tool --json` prints. A help line under the table (`carried_text`) says where to switch things off.
- The board shows the same list as CARRIED, the first part of the TOOLS view of its USAGE panel (`board.md`).


## Where the numbers come from

Each agent's adapter reports the token use of every assistant message with its time and model (`Agent::usage_msgs` for a whole transcript, `Delta::usage_msgs` as the scanner reads it). The core adds them into local days per model in `usage_day` (schema 15). A session's sub-agents count toward the session, like `tok_sub`.

- **Claude Code:** `message.usage`, `message.model` and `timestamp` of each assistant line; a message written on several lines counts once; sub-agent transcripts (`<session>/subagents/*.jsonl`) are added.
- **Antigravity CLI:** the token counts of each model call in the conversation's JSON log, on the model named in its database.
- **OpenCode:** the `tokens` of each assistant message (input, output, cache read and write), on its model, those of its sub-agent sessions (rows with a `parent_id`) included. A model named `…-free` costs 0; a `provider/` prefix is ignored, so `anthropic/…` and `openai/…` models use the lists below; a model with no price (Google's, for one) shows tokens and no cost. OpenCode writes no plan limits.
- **Codex:** the growth of the thread total between `token_count` events, on the model of the last `turn_context`. A total that goes down (the thread was rewound) starts again and adds nothing.

Sessions eye read before this existed are counted once in the background: the daemon does a few per tick (newest first), `eye scan` and `eye usage` do all of them. It reads the transcript, or eye's archive copy when the original is gone, and touches no read cursor. When it is done, `meta` has `usage_backfilled_at`. Until then the board says how many sessions are left. A rewritten transcript is counted again from the files. The sum by day equals the session's token columns plus `tok_sub`, which `eye usage` and the tests rely on.

Days are local days at the time of each message, worked out when the message is stored; a later change of time zone does not move what is stored.

## Prices

All prices are in `src/usage/prices.rs`, in USD per million tokens, with the date they were checked (2026-11-21) and one source per vendor:

- Claude: <https://platform.claude.com/docs/en/about-claude/pricing> (base input, output, 5-minute cache write, cache hit). Claude 5.5/5.1/5, Fable, Mythos, Opus 4.x, Sonnet 4.x and Haiku 4.5/5.5 are in the table. Haiku 5.5 is priced for prompts up to 100,000 tokens; a longer prompt costs more on the API and the daily totals cannot tell, so its cost is a floor.
- OpenAI (Codex models): <https://developers.openai.com/api/docs/pricing> (standard tier, prompts up to 272K tokens). Codex counts cached input inside input; eye splits it, so cached input is priced at the cached rate.
- Google (Antigravity models): <https://ai.google.dev/gemini-api/docs/pricing> (standard tier, no prompt-size tiers). Gemini 3.8 Flash is $0.75 in / $3.75 out / $0.075 cached through 2026-12-31 and twice that from 2027-01-01 (the table has today's price); agy's High, Medium and Low are reasoning levels of the same model, priced alike. Gemini 3.5 Flash-Lite ($0.30 / $2.50 / $0.03), 3.6 Flash, 3.1 Flash-Lite and 3 Flash preview are in the table. agy also offers Claude models (priced as Claude) and GPT-OSS 120B, which the Gemini page does not list: it shows `unknown` until you add it under `[usage.prices]`. agy's input excludes cached tokens, so cache reads are priced at the cached rate.

A model with no price (a new one, a model not in the table) shows its tokens and `unknown` as the cost, or `$12.40 + unpriced` when only part of a group has no price. Eye never guesses. Add or fix a model in `config.toml`:

```toml
[usage.prices."my-model"]
input = 3.0
output = 15.0
cache_write = 3.75
cache_read = 0.30
```

A model named there is priced from that table alone. See `config.md`.

## Plan limits

- **Antigravity (agy)** keeps no plan limit or quota on disk (checked: none of its files, caches or logs hold one; it asks Google's servers when it needs it), so there is no `limits:agy`, and a weekly limit cannot be planned for an agy night run.
- **Codex** writes `rate_limits` (`primary` and `secondary`: `used_percent`, `window_minutes`, `resets_at`) in each rollout's `token_count` events. The scanner keeps the newest one it has seen in `meta` as `limits:codex`, with the time of the event.
- **Claude Code** gives limits to the status line command. The official status line page (<https://code.claude.com/docs/en/statusline>) says the JSON has `rate_limits.five_hour` and `rate_limits.seven_day`, each with `used_percentage` (0 to 100) and `resets_at` (Unix seconds); "`rate_limits`: appears only for claude.ai Pro, Max, and Ultra subscribers ... Even then, it appears only after the first API response in the session. Each window may be independently absent". There is nothing for API-key users. Transcripts do not carry limits, so eye can only see them through the status line.

### Turning the Claude limits on

`eye install` does **not** change your status line. To opt in, set it in `~/.claude/settings.json` yourself.

No status line yet:

```json
{ "statusLine": { "type": "command", "command": "eye statusline" } }
```

It prints a short line (`5-hour 23% · weekly 41%`).

Keep your own status line and add eye's bookkeeping around it:

```json
{ "statusLine": { "type": "command", "command": "eye statusline --wrap '~/.claude/my-statusline.sh'" } }
```

`--wrap` runs your command through `sh -c` with the same JSON on its standard input and prints what it prints. `eye statusline` keeps the limits in the database (`limits:claude`, with the time seen), opens no config, runs no migration and waits at most 25 ms for the database. On any error (bad JSON, no database, a locked database, a failing wrapped command) it prints the wrapped output, or nothing; it never fails the status line. To turn it off, put your old command back.

Use the full path of the binary if `eye` is not on the PATH of the shell Claude Code uses.
