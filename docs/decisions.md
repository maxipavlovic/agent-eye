# Decisions and open questions

eye keeps, for each session, the decisions you made and the questions still open when it ended, and lists them across sessions with `eye decisions`. The pick you make in a multiple-choice question is kept as it is (`agents.md`). This page is about the other source: a pass that reads a whole conversation once a night.

## What the pass sees

- **The whole conversation, without tool output.** What you typed, what the agent replied in words, and, for Claude Code, the agent's multiple-choice questions with their options, what came back for each, and the plans it proposed. Not a tool call, not a tool result, not a file. Each agent's own reader makes it (`read_dialogue`), so Claude Code, Codex CLI, agy and OpenCode all feed the same pass. Claude Code's reader gives each thing the agent said as its own message, in the order it was written, so a question sits between the words before it and the words after your answer; the other three give a turn's replies as one message. Every reader gives its messages whole, and the pass alone cuts them (`decisions/convo.rs`): a message of yours keeps its first 6,000 characters, and a message of the agent's (for Claude Code one line of the transcript, for the others one turn) that is over 1,500 characters keeps its first and last 750; in a session so long that the whole would pass 450,000 characters, they are cut to 600. Secrets are masked first, the way summary excerpts are. The conversation in the panel is cut separately, at 4,000 characters a message, and the pass does not read that one.
- **Only what is new, after the first read.** The first night a session is read whole. After that the pass sends the items it already found and only the messages added since, so a long session costs once and each later day costs its own length. A session whose transcript was rewritten (it now has fewer messages than were read) is read again from its first message, shown the items already found like a later part. A reply the agent went on with after it was read (an agent that speaks again when a background task ends adds to the reply it had begun) is sent again from its start, as the next part, so what it said after the task is not lost. A session too long for one call is read a part a night. `decision_state` keeps how far each session was read and how long the last reply was.
- **Which sessions.** Those whose conversation grew since they were last read, active in the last 12 weeks, quiet for `[summary] quiet_minutes` and not busy. Not read at all: a folder `[exclude]` keeps out (temp folders too), hidden sessions, and sessions a program started (a script, the night shift, `[board] quiet`). `eye forget` removes a session's items and its marker, and a pack carries both.
- **A night's budget.** At most 30 sessions and 3,000,000 characters (newest first). What does not fit waits for the next night.
- **Not waiting for the night.** `eye decisions --read` runs the same pass now, with the same budget, and says how many sessions are still to read; run it again for the next ones. The night reads only what is left.

## Which models run it, and why

One choice serves summaries, the corrections check and this pass: `[summary] agent` and `model`, picked together in the settings gear from a list of `agent · model` pairs. The pass is the most demanding of the three: it must list the decisions you made, not the agent's proposals or one-off requests, and the questions that really were open at the end. So it runs only with a pair that was checked and passed.

The check was fixed before it ran: **90%** of the decisions listed right and **80%** of the open questions. A stronger model read each session whole, under six rules you gave (lasting decisions only; no one-off requests; no temporary holds; an unanswered agent suggestion is an open question; "No X" counts as decided; a caveat is not a question) and marked every item. With those rules it agreed with you on 20 of 20 made-up cases.

| Pair | Decisions right | Open questions right | Sessions | Result |
|---|---|---|---|---|
| Claude Code `sonnet`, whole | 96% | 95% | 60 | passed |
| Claude Code `sonnet`, in two parts (how a night reads) | 96% | 91% | 60 | passed |
| Claude Code `haiku`, whole | 83% | 79% | 60 | too weak |
| Codex CLI `gpt-5.6-terra`, medium effort | 89.96% | 89% | 26 of 60 | accepted by you on 29 Nov 2026; the other 34 are still to run |
| Codex CLI `gpt-6-luna`, low effort | 73% | 74% | 26 of 60 | too weak |

The gear says what each pair covers: `summaries and decisions` for `sonnet` and `gpt-5.6-terra`; `summaries only: decisions need a stronger model` for `haiku` and `gpt-6-luna`; `summaries only: decisions not checked with this model yet` for any other; and for an agent whose locked-down run has not been checked (Antigravity CLI), the reason. The default stays the agent's cheap model, so **the pass is off until you pick a pair that passed**. Codex reads the pass at medium reasoning effort, the effort `gpt-5.6-terra` was checked at; summaries and the corrections check keep their low effort. `[summary] enabled = false` stops summaries, the corrections check and this pass.

The run is as locked down as the summaries': no tools, no MCP servers, no hooks, no session left behind, through each agent's own headless call (`security.md`).

## What it costs

About $0.18 of API-equivalent cost for the first read of a session on Sonnet; after that, only the new part. A night is capped (above), so switching the pair on spends at most about 30 first reads a night while the backlog of the last 12 weeks is read. On Codex there is no cost figure: it counts against your plan.

## What it can miss

The check measured how many of the items it listed were right, not how many it missed: **recall was not measured**. It lists about 10 decisions and 6 open questions per session, and it prefers fewer, solid ones. It can fail to list a decision. It cannot see what is not in the conversation (a choice made in a meeting, in another tool, or in a tool result). For Claude Code the conversation it reads is the one the check read, byte for byte on a test file (`tests/decisions.rs`), with three differences on purpose: a prompt you typed while the agent worked is read too, an answer that a transcript repeats is read once, and what you typed when you turned a question down is read in the record of that answer. Codex CLI, agy and OpenCode report no questions, and their readers give one message per turn, so a turn of theirs over 1,500 characters is cut once, in the middle, where Claude Code's lines are cut one by one; the end of the turn is read however long its replies are (tests: `tests/decisions_dialogue.rs`). A question the later part of a session answered is marked `resolved` and not listed, and a decision you reversed shows only its final state, the earlier one kept as `superseded`. The model decides what counts as the same item between two reads. It is shown the items found so far, in a later part and in a session read again from the start (a rewritten transcript), and told to keep them, but a decision it words differently can still be listed twice when its quote is under 12 characters, such as "yes": a rule on shared words would sometimes join two different decisions, which is worse.

## Where it shows

- **The panel**: DECIDED and STILL OPEN, folded, with your words under each item.
- **Needs you**: a card that is in Needs you says `2 questions still open` as part of why. It never moves a card.
- **`eye show <id>`**: the lists. **`eye decisions`**: the statuses and the open questions of every project, each saying `open as of <day>`: a later session may have settled it.
