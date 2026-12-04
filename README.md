<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/banner-dark.svg">
    <img src="assets/banner-light.svg" alt="agent-eye" width="720">
  </picture>
</p>

<p align="center">
  <b>Keeps an eye on your agent sessions, even overnight.</b><br>
  A local index, a terminal picker and an optional board in two looks. macOS and Linux.
</p>

<p align="center">
  <a href="https://github.com/maxipavlovic/agent-eye/actions/workflows/ci.yml"><img alt="CI" src="https://github.com/maxipavlovic/agent-eye/actions/workflows/ci.yml/badge.svg"></a>
  <a href="https://sonarcloud.io/summary/overall?id=maxipavlovic_agent-eye"><img alt="Quality gate" src="https://sonarcloud.io/api/project_badges/measure?project=maxipavlovic_agent-eye&metric=alert_status"></a>
  <a href="https://sonarcloud.io/summary/overall?id=maxipavlovic_agent-eye"><img alt="Coverage" src="https://sonarcloud.io/api/project_badges/measure?project=maxipavlovic_agent-eye&metric=coverage"></a>
  <a href="https://crates.io/crates/agent-eye"><img alt="crates.io" src="https://img.shields.io/crates/v/agent-eye"></a>
  <a href="https://github.com/maxipavlovic/agent-eye/releases/latest"><img alt="Release" src="https://img.shields.io/github/v/release/maxipavlovic/agent-eye"></a>
  <a href="LICENSE"><img alt="License: MIT" src="https://img.shields.io/badge/license-MIT-blue"></a>
  <img alt="Platform: macOS | Linux" src="https://img.shields.io/badge/platform-macOS%20%7C%20Linux-lightgrey">
</p>

<p align="center">
  <img src="assets/picker-demo.gif" alt="The terminal picker: search by words, preview a session, read its conversation, press Ctrl-G to put the resume command on the prompt" width="800">
</p>

## Why

Coding agents forget, and they leave things behind. Claude Code deletes transcripts after 30 days, you lose track of which session did what, nothing says which one waits on you, and finished work leaves servers running and commits on no remote. agent-eye indexes every session on your machine, puts you back in one with one key, and shows what is left to finish.

## Features

<table>
<tr><td width="48"><img src="assets/icon-search.svg" width="32" alt=""></td><td><b>Search that understands you:</b> word forms, typos, and the PR and ticket links in a session.</td></tr>
<tr><td><img src="assets/icon-key.svg" width="32" alt=""></td><td><b>Resume from your prompt:</b> Ctrl-G, a few words, Enter. Ctrl-F forks.</td></tr>
<tr><td><img src="assets/icon-keep.svg" width="32" alt=""></td><td><b>Nothing lost:</b> a compressed copy of every transcript, and <code>eye export</code> to take it all to another machine.</td></tr>
<tr><td><img src="assets/icon-status.svg" width="32" alt=""></td><td><b>Know what needs you:</b> each session's state, next step and owner.</td></tr>
<tr><td><img src="assets/icon-tidy.svg" width="32" alt=""></td><td><b>Leftovers, cleaned up:</b> servers still running, commits on no remote. You stop, remove or copy, and eye asks first.</td></tr>
<tr><td><img src="assets/icon-night.svg" width="32" alt=""></td><td><b>Night shift:</b> planned work runs while you sleep, in its own worktree or copy, inside your plan. Its shell has no network by default and cannot push. Off until <code>eye night on</code> (<a href="docs/night.md">night</a>).</td></tr>
<tr><td><img src="assets/icon-cost.svg" width="32" alt=""></td><td><b>Cost and steering:</b> tokens and an API-equivalent estimate per session, project and agent, plus plan limits (<a href="docs/usage.md">usage</a>), and the <a href="docs/clock.md">steering clock</a>: when you steer worse, you or the model.</td></tr>
<tr><td><img src="assets/icon-board.svg" width="32" alt=""></td><td><b>An optional board:</b> cards in lanes that say who acts next (<a href="docs/board.md">board</a>).</td></tr>
<tr><td><img src="assets/icon-local.svg" width="32" alt=""></td><td><b>Local only:</b> no account, no telemetry, no network calls.</td></tr>
</table>

## Install

```sh
brew install maxipavlovic/tap/agent-eye   # or: cargo install agent-eye
agent-eye install                         # --dry-run shows what it changes
```

No Homebrew or Rust? Take the installer script from the [latest release](https://github.com/maxipavlovic/agent-eye/releases/latest). `agent-eye install` sets up the hooks, the background service and the `eye` command. Upgrade the way you installed; the background service moves to the new version by itself. After an upgrade, run `agent-eye install` once to update the `/eye` skills. Upgrading from 0.4? Run `eye board` once; old links stop working.

Needs macOS 11+ or Linux (glibc 2.35+), and Claude Code, Codex CLI, Antigravity CLI (`agy`) or OpenCode; it sits alongside T3 Code and `claude agents`. Codex runs eye's hooks after you approve them once with `/hooks`. Linux notes: [docs/linux.md](docs/linux.md).

## Use

```sh
eye                       # the picker: type to search, Enter resumes
eval "$(eye init zsh)"    # in ~/.zshrc: Ctrl-G opens the picker from your prompt
eye board on --open       # the board
eye decisions login       # what we decided about login: your picks and what the nightly pass found
eye memory                # how full your agents' memory is, what a cut would drop, what nobody opens
eye memory tidy --tonight # a night run proposes a tidier memory; you apply it, after a backup
eye usage                 # tokens, cost and plan limits (--by-day: one row per day)
eye clock                 # which hours you steer badly, you or the model (HOURS on the board)
eye loose                 # leftovers: what sessions left running or unpushed
eye night                 # work planned for tonight
eye export                # one file with everything, to move or keep
eye forget <id>           # remove a session (--transcript: from its agent too)
eye restart               # restart the background service after a change to config.toml
```

<p align="center"><a href="assets/board-demo.gif"><img src="assets/board-light.png" alt="The board: Needs you, Running, Waiting on others, Paused, Done and Ideas" width="860"></a></p>

`eye board` prints a link whose code works once (5 minutes): open it once per browser. `eye import <file>` reads an export back on another machine, paths rewritten ([docs/backups.md](docs/backups.md)).

## Privacy

eye sends only two things to a model, through your own agent's CLI and plan: summaries (a short, masked excerpt of a quiet session) and the steering clock's nightly check (short prompts that look like corrections). `[summary] enabled = false` stops both. The board listens on 127.0.0.1 only; its link never holds the token. A night run's shell has no network by default, but a Claude run keeps your MCP servers and web tools. `agent-eye uninstall` reverts every change. Details: [docs/security.md](docs/security.md).

Unofficial: not affiliated with Anthropic, OpenAI, Google or OpenCode.

## Docs

[Site](https://maxipavlovic.github.io/agent-eye/) · [Terminal](docs/terminal.md) · [Board](docs/board.md) · [Config](docs/config.md) · [Usage](docs/usage.md) · [Steering clock](docs/clock.md) · [Decisions](docs/decisions.md) · [Night shift](docs/night.md) · [Backups](docs/backups.md) · [Agents](docs/agents.md) · [API](docs/api.md) · [Security](docs/security.md) · [Testing](docs/testing.md) · [Changelog](CHANGELOG.md)

## License

[MIT](LICENSE). The board's fonts are under the SIL Open Font License ([licenses/](licenses/)).
