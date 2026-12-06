# The board

The board is a web page the daemon serves on your machine: every session as a card, in lanes that say who acts next. `eye board on` turns it on and `eye board` prints its address (`http://127.0.0.1:7420/?code=<code>`); `eye board off` turns it off. It is off by default, and only your browser on this machine can open it (see `security.md`). The code in the link works once and runs out after 5 minutes, so a link that stays in your browser's history or in a process list opens nothing; run `eye board` for a new one whenever you need it. Open the link once in each browser: the page trades the code for its token, keeps the token in that browser's local storage and takes the code out of the address, so the bookmark or the installed app opens without it. `eye board` prints a link only when an eye that still runs has bound the port: if another program holds it, `eye board` says so and prints nothing, and the daemon takes the port as soon as it is free. An installed app keeps its storage apart from the browser's, so it cannot be given the link: its no-token screen has a field to paste the link from `eye board` into (the whole link, or just the code). Clearing the site's data, a new token (the first start after upgrading from 0.4 makes one) or a link that was used already means running `eye board` again; until then the page says so.

## Lanes

**Ideas** (parked work, with START and TONIGHT), **Running**, **Needs you** (it waits on your answer or your review), **Waiting** (on someone else), **Paused** and **Done** (folded to a rail; click it to unfold). The Lanes / Grid switch in the header lays the same lanes out as columns or as wide sections. The bar under the header filters by project: the five biggest, then `other`, each with how many cards need you.

## A card

Every card has the same frame, whatever it carries:

- **The top line**: the project, the agent (when more than one is turned on) and where the session was started when it was not a terminal (App, Headless, Desktop, IDE, Web), in plain words on one line that ends in "…" when narrow; the age at the right.
- **The title** (two lines at most), then **the next step** with who acts: `YOU`, the agent, or a person's name. A running card shows what it is doing instead. A reminder adds its time.
- **Marks on the top edge**, the most important at the right: `!` (needs you), a clock (a reminder is set), a crescent (a night run made it), a number (its leftovers) and the Remote Control signal. At most four show; more become `+N`. Hover a mark for its words.

A card whose agent is stopped until you answer pulses its border (ink) or has its top rule in the accent (iris), and its `!` blinks. Right-click a card (or press the menu key on it) for its menu: MARK DONE, MOVE TO, REMIND ME (tomorrow, Monday, in a week, a date), HIDE, FORGET…, COPY RESUME COMMAND, FORK, CONTINUE TONIGHT… and OPEN DETAILS.

## The panel

Click a card to open its panel on the right; ← and → walk to the next card.

- **At the top**: the moves (NEEDS YOU, WAITING, PAUSED, DONE, and AUTO to give the card back to the rules) and RESUME. MORE ▾, beside `?` and ESC, has the other actions with their keys. Under them: the state, the next step, the reminder, the night run in one line (REVIEW opens its details) and LEFTOVERS (what the session left behind, by kind, with REMOVE ALL… and IGNORE ALL; SHOW lists each item with its own actions). A form you open, such as CONTINUE TONIGHT, appears here.
- **Then what happened**: recap, idea notes, topics, sub-agents, outputs (pull requests, artifacts, Jira keys, commits, folders), the first prompt, and WHERE (folder, branch, start, the days it was worked on, cost).
- **Folded to one line until you open them**: the night run's details, ASKED & ANSWERED, the conversation, tokens and the reminder's choices. eye keeps the ones you open open, and a search that matches inside one opens it.
- **ASKED & ANSWERED** lists the multiple-choice questions the agent asked in the session, newest first: the day, the question, then your pick and, below it, the note you typed. A question you turned down says `turned down`, and one with no answer in the transcript says `no answer yet`. It comes from the transcript, so it holds what you picked and nothing a model wrote. Only Claude Code's questions are read (`agents.md`). Nothing of it shows on the card. `eye decisions` lists the same picks across sessions.
- **DECIDED** and **STILL OPEN** list what the nightly pass found when it read the whole conversation (`decisions.md`): the decisions you made (`accepted`, `rejected` or `deferred`, a reversed one only in its final state) and the questions that were still open at the end of what it read, newest first, each with the day and, under it, your words it rests on. A question reads `open as of <day>`: a later session may have settled it. A multiple-choice question the agent asked that nobody answered is in ASKED & ANSWERED as open and is not listed here again (nor counted in `2 questions still open`, nor by `eye show` and `eye decisions` twice): the server leaves out the pass's open question that is the same one. Both fold to one line with their number, and show only for a session the pass read (it runs when the pair that writes summaries is one that passed its check, see Settings). A card in Needs you whose session has open questions says `2 questions still open` under its next step, as part of why it is there; it never moves a card, and nothing of it shows on the card itself.
- **At the end**: the resume command and the action row.

Every action that changes something outside eye (stop a process, remove a worktree, forget a session, discard a night run) asks first, in the page.

A panel's ESC button stays at its top right while the panel scrolls. On a phone, where a panel is the whole screen, the panel scrolls below a band as tall as the button's row, so no control or row ends up under the button. SETTINGS, TONIGHT and a session's panel do the same at every width, and their titles have the whole width (a session's walk arrows stay in the band, beside MORE, ? and ESC, from 901 px up; on a phone they are the first row under the band). On a wider screen USAGE and HOURS do it by layout: the TABLE switch of a chart sits by its title, and the tables and the TOOLS view end a margin short of the right edge, as wide as the button. The charts keep the whole width.

## Keys

In a session's panel, when no field has the focus:

| Key | Does |
|---|---|
| R | Resume |
| N, W, P, D | Move to Needs you, Waiting, Paused, Done |
| M | Remind me (opens the picker) |
| T | Continue tonight |
| F | Fork |
| C | Copy the resume command |
| H | Hide |
| L | Leftovers (opens the list) |
| E | Export the session as one page |
| X | Forget |
| ← → | Previous or next card |
| / or ⌘K | Search |
| , | Settings (the gear) |
| Esc | Close |
| ? | The list of keys |

An idea's panel has START, IN BACKGROUND, TONIGHT and EDIT in one row, and REMIND ME and ARCHIVE in MORE ▾. Its keys:

| Key | Does |
|---|---|
| S | Start |
| B | Start in the background |
| T | Plan for tonight |
| E | Edit |
| M | Remind me |
| ← → | Previous or next card |
| / or ⌘K | Search |
| , | Settings (the gear) |
| Esc | Close |
| ? | The list of keys |

## The header

Search (every session, archive included; the best match first), the Needs you count, the live connection, **Tonight: N** while night runs are planned (see `night.md`), USAGE (cost and plan limits, see `usage.md`), HOURS (the steering clock, see `clock.md`), DECISIONS (what was decided and what is still open, below), the **settings gear** and **+ IDEA**. With `[clock] hints` on, a small mark on the top edge of HOURS says when your corrections usually rise. It adds no text and no width to the header; the words are in HOURS's tooltip and accessible name, and the HOURS panel opens with them as its first line, in full. It is worked out over the same four weeks as HOURS and the picker. The theme, look, accent, layout, folded lanes and the panel sections you keep open are shared by every browser on this machine (`ui.json`); each look keeps its own layout, folded lanes and open sections.

## Hours

HOURS opens the steering clock (`clock.md`) with the verdict in one sentence first, then three strips on one 24-hour axis in local time, your bad hours shaded and named ("your evening", the engine's own name for them):

- **You**: corrections per 100 prompts, hour by hour. An hour with fewer than 20 prompts is faint with a dotted cap.
- **The model**: its thinking against its own usual (100% is the median hour). A tick at 100% marks an hour that was about usual, so it never looks empty; a swing past half is cut at the edge and marked.
- **Tool errors**: failed calls per 100.

Every hour has a tooltip (hover, a tap, or the arrow keys: the chart is one control, like a slider), and TABLE gives the same numbers as tables. A second chart shows corrections by time since your last break, and BY AGENT lists each agent's prompts, corrections, thinking and tool errors, with "—" where an agent does not report a signal. 2, 4 or 8 weeks. When corrections are not judged (`[clock] llm` off, or no agent can), the panel says why and corrections stay at zero. The charts are drawn in the look's ink, because one series needs no colour; colour is kept for the signal. On a phone the drawings are narrower. No word on the board is under 14.5 px on screen, a chart's included: a chart works out the size its words need in its own units from the width it is shown at, and leaves room for them. The names of the bad stretches above the diagram are placed by the width the browser measures on the drawn words (iris draws them in spaced capitals, ink in lower case), so two names never touch: the second goes down a row. On a screen 640 px wide or less a table's rows stack, the row's name first and then a line for each value with its column's name, because a row of five or six columns does not fit at 14.5 px; no panel (HOURS, USAGE, TOOLS, Settings, Tonight, a session's) scrolls sideways at 360 or 390 px, and only a TOOLS table keeps its columns, in a scroll box of its own.

## The usage chart

USAGE draws the cost of every day as stacked columns, by project or by model (the top five keep their names, the rest are "other"), with a legend, a tooltip for each day and a TABLE view. A name keeps its colour while the panel is open. The columns are one control read with the arrow keys (or a hover or a tap), and on a phone the chart is laid out again at 320 wide with fewer day labels, as HOURS is. Every pair of the seven colours is told apart from every other, and they skip whichever ones sit near your accent colour, because the accent means "needs you"; change the accent and the chart is drawn again without them. A green accent leaves too few, so then the fifth colour may be one that is only a little nearer to the accent (never under 13, where 15 is "near"). Every pair is at least 15 apart for full colour vision and at least 6 apart under protan or deutan simulation, the floor for charts that also have a legend, a tooltip and a table.

## The TOOLS view

USAGE has two views, COST (the cost panel above) and TOOLS, and the WEEK and MONTH buttons set the window of both. TOOLS shows the tool calls of the window and what each agent carries, from `GET /api/tools`; every number and sentence in it is the server's, and the board only lays them out. It is wider than the cost view. Under 901 px it is the full screen and each row of the table stacks, and under 761 px the name of each bar row takes the whole width with the bar and its counts under it.

- **CARRIED** leads. One table of what each agent loads into a session before you type: agent, kind (instructions, memory, MCP, skill), name, where it comes from, about how many tokens it takes ("unknown" when eye cannot see that) and in how many of its sessions it was used ("not reported" when eye cannot see use: never 0, and "always loaded" for instructions and memory, which nothing counts). Each fact is said once, and by the server: the two cells are its `size_text` and `used_text`, and the note under a row says only what they do not (where the row comes from, why use is not reported) and is left out when they say it all. Carried but unused rows come first, and there is an agent filter. A help line, the server's `carried_text`, says where to switch things off (`/doctor` in Claude Code, the config file in the other agents) and that loaded and used are seen only for the agents whose sessions list what they loaded (Claude Code). eye only reports; it never switches anything off. **Size**, **Used** and **Sessions** (how many sessions of the window carried it) sort: each is a button in the header cell, and the first press puts the biggest number first, a second flips it, and `aria-sort` says which column is sorted and which way. They sort by the numbers the server sent (`tokens`, `used`, `sessions`), never by the cell's words, and the sort covers the whole list before `+N MORE` cuts it. A size eye cannot see (`unknown`) and a use it cannot see (`not reported`, `always loaded`, `not loaded`) are last whichever way a column goes, and rows with the same number keep the server's order. With no column picked the server's order stays (carried but unused first). Where the table's head row is not drawn (under 901 px) the three buttons are one line of their own above the table. The sort is not kept: closing the panel or the view clears it.
- **CALLS** gives each agent the server's sentence about its calls, then a row per tool with a bar of its calls and the calls, failed and blocked counts. The tools of an MCP server are one folded row, the server's own row with the counts the server sent for it (`servers`), and a press opens the tools under it. A tool that does not exist is marked "not a real tool". An outcome an agent's records cannot show (Codex never reports blocked, for one) reads "not reported" in the columns, the tooltip and the table, never 0; the server's sentence names it too. Every row has a tooltip (hover, focus or the arrow keys) that also says how many calls were declined, stopped by you or went to a tool that does not exist, and TABLE shows the same numbers with a column for each.
- **PROGRAMS** ranks the shell programs by how often each one starts a command. The programs used mostly after a pipe are named in the server's one line under the list. A note says why there is no failure rate per program.

The bars follow the chart rules: one axis, thin bars and a hairline baseline, a tooltip on every row, a table view, colours from the look's tokens and text in text colours.

## The DECISIONS view

The DECISIONS button opens what was decided and what is still open across every project: the log `eye decisions --everywhere` prints (`decisions.md`), from `GET /api/decisions`, so the view and the command always agree. It has two tabs, **DECIDED** (your picks and the decisions the nightly pass found: `picked`, `accepted`, `rejected`, `deferred`) and **STILL OPEN** (questions nobody answered, each `open as of <day>`: a later session may have settled it), each with its count as the server counted it, and it starts on STILL OPEN when nothing is decided yet. A search box over the items' words asks the server (the same rule as `eye decisions <words>`) a moment after you stop typing, narrows both tabs, marks the words, and is the only place decisions are searched: the main search above the board still finds sessions and is never touched. Each tab groups its items by project, the project with the newest item first and each project's items newest first; an item shows its day, its status, the item, your words under it as a session's panel shows them (your pick and note, or the words a found decision rests on) and the title of its session. Clicking an item, or pressing the session's title, closes the view and opens that session's panel. A long tab shows its first 20 items and `+N MORE` opens the rest. The board asks for up to 5,000 items; when more matched, the view says how many are not loaded and a search narrows them. Every day and status label is the server's text (`date`, `label`): the board writes none. Archived and hidden sessions are left out, like in the command. Its ESC button keeps its band above the title like TONIGHT's, so nothing scrolls under it, and nothing in it is smaller than 14.5 px or in muted capitals. The header is one row from 1280 px up, with DECISIONS between HOURS and the gear. Under 1280 px, in both looks, the search has a row of its own and DECISIONS sits beside it, so the buttons above (`+ IDEA` among them) never wrap; on a phone they wrap as they always did.

## Settings

The gear (or the `,` key) opens SETTINGS. Its sections fold: only LOOK is open when the panel opens, and a folded heading says what is inside (`SUMMARIES  ON · haiku`, `NIGHT SHIFT  OFF`, `AGENTS  Claude Code, Codex CLI`), so the panel reads at a glance. A heading opens or folds its section. Every change applies at once and the panel says **Saved**.

- **Look**: the skin (INK or IRIS), the eight accent colours, Lanes or Grid, and light, dark or auto.
- **Summaries**: on or off, and the agent and model that write them (`[summary] enabled`, `agent`, `model`). The choice is one list of `agent · model` pairs: for each agent eye follows, its default first (`Claude Code · haiku`), then the other names it takes (`sonnet`, `opus`) or lists itself (Codex's model list, OpenCode's `models`), and the pairs that passed the decisions check; **Other…** opens a field for any other model name of the agent in use. Each option says what it covers: `summaries and decisions` for a pair that passed (`Claude Code · sonnet`, `Codex CLI · gpt-5.6-terra`), `summaries only: …` with the reason for the rest. The same pair runs the corrections check and the nightly decisions pass (`decisions.md`), which is off until you pick one that passed. An agent that may not be asked is listed with the reason and cannot be picked.
- **Started by programs**: a switch for each kind of program that started sessions on this machine, App (an app on an agent's SDK) and Headless (`claude -p`, `codex exec`), each with how many sessions it has and how many quiet takes out of Needs you (`[board] quiet`, off by default). Its folded heading says what it found (`5 FOUND · OFF`, `QUIET`). A quiet session is Running while it works and in the archive otherwise, never in Needs you by itself; it gets no summary and stays out of HOURS. It is still found and resumable, and a reminder or a move by hand still puts it where you want it. The board follows the switch at once. With none found, the section says so and has no switch; an origin that is quiet keeps its switch when none of its sessions are left.
- **Night shift**: on or off, the window, how many runs at once and where runs work (`[night] enabled`, `window`, `parallel`, `isolation`). The window is checked as `eye night window` checks it.
- **Reminders**: the desktop notice (`[remind] notify`).
- **Hours**: judging corrections, the hint on HOURS, how long a gap counts as a break, and idle time (`[clock] llm`, `hints`, `break_minutes`, `idle`; see `clock.md`). They count at once, and are off while the clock is. The steering clock itself is shown as ON or OFF, not changed here: it needs the background service to restart, so the row says to set `[clock] enabled` in `config.toml` and run `eye restart`.
- **Agents**: the agents eye follows, in the order of the file (the first is the default), and, quieter, the ones it knows but does not follow. They are shown, not changed here, for the same reason: set `[agents] enabled` in `config.toml`, then run `eye restart`.

Lanes fold on the board itself: a click on a lane's head folds it, and a click on the folded lane opens it again.

The settings are written into `config.toml` (comments and other keys stay), through `/api/settings` (see `api.md`). The background service reads the night shift, reminder, clock and quiet keys again on each pass; summaries count after it restarts, and the panel says so. Folders, prices, exclude lists and the night sandbox switches are not in the panel: they stay in `config.toml` (see `config.md`). On the sample board (the site's demo) the settings are shown, but nothing is saved.

**Looks.** Ink is pixel art on warm paper. Iris draws the board as a technical drawing in one-pixel lines: header cells, big condensed counts, and under each lane name one fact (how long the oldest ask has waited, who you are waiting on, how many are working) and a timeline with one tick per session, two weeks ago on the left, now on the right. A title block under the board counts what is on it. Its drawings move a little: the eye blinks, the bell rings while something waits on you, the hourglass turns over while you wait on others; with reduced motion set in your system, nothing moves on its own. Both have the same cards, panel, keys and colours. Switching looks loads the page again; `?look=iris` in the address shows one for that page only and saves nothing.
