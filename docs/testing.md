# Testing

Four layers, from fastest to most realistic.

| Layer | Where | Run it | Covers |
|---|---|---|---|
| Rust unit and integration tests | `src/**/tests.rs`, `tests/*.rs` | `cargo test` | the engine, adapters, API routes; `tests/git_hostile.rs` runs eye's git commands on a repo whose config, hooks and attributes name a program for every key (plain git runs each, eye's runs none) and fails when any other code starts git |
| CLI end to end | `tests/cli_e2e/` | `cargo test --test cli_e2e` | the real binary on temporary homes: `usage`, `loose` (stop and remove on things the test made), `night`, `find`, `ls`, `show`, `pick`, `idea`, export and import through `-` |
| Face unit tests | `face/src/**/*.test.ts` (happy-dom) | `cd face && npm test` | components and the store, not the real page |
| Browser end to end | `e2e/` (Playwright) | `scripts/e2e.sh` | the real `agent-eye serve` and the real board in Chromium and WebKit, in both looks (ink and iris): flows and screenshots |

The face tests run in happy-dom, which has no layout. A wrapped card line, a broken form row or a
misaligned bar passes all of them. The browser suite exists for that.

## Browser suite

```
scripts/e2e.sh                 # everything, about a minute when the Rust build is warm
scripts/e2e.sh -g usage        # anything else goes to `playwright test`
scripts/e2e.sh --update        # make the screenshot baselines again
```

Needs docker and node (the board is built from `face/` on every run, so a `face/dist` left from another commit is never tested). The script runs two containers and removes both:
a Rust one builds the Linux binary with `--features fixed-clock`, and the pinned Playwright image
(the version in `e2e/package.json`) runs the tests. Fonts and rendering are the same on every
machine because every baseline is made in that image. On an Apple-silicon Mac that is arm64 Linux, so
CI runs the job on an arm64 runner; the same image on another CPU may draw a few pixels differently.

What a run does, per test: `examples/fixture_home.rs` makes a fresh made-up eye home, then a real
`agent-eye serve --port 0` starts on it. Nothing touches `~/.claude`, `~/.codex`, `~/.gemini` or
`~/.agent-eye`: `HOME`, `EYE_HOME` and `EYE_CLAUDE_DIR` are temporary folders, and `PATH` holds fake
agents that only exit. Tests that change things (a reminder, a new idea, a stopped process) cannot
affect each other.

The fixture has sessions in every lane, two agents, a Remote session, a very long project name, due
and later reminders, ideas, usage over ten days with plan limits, leftovers, a night run in
each status and a session waiting on a permission.

**Time is fixed.** The binary is built with the `fixed-clock` feature, which makes `EYE_FIXED_NOW_MS`
replace the clock (2026-11-20 12:00 UTC); the browser clock is pinned to the same instant and the
time zone is UTC. Ages, due reminders and usage windows come out the same every day. The feature
is never enabled in a release.

Flows, one file per panel in `e2e/tests/` (`board`, `panel`, `usage`, `hours`, `settings`, `night`, `access`, `looks`;
`support.ts` has what they share): board loads with no console problems; search (words, a typo, a pasted link); the panel and
its sections (ASKED & ANSWERED, and DECIDED and STILL OPEN with the reason Needs you gives); D in the panel; right-click menus; Remind me on the card and in the panel; the idea
form with TONIGHT; the usage panel; LEFTOVERS (Ignore asks first, Stop ends a process the test
started); the Tonight list; export (from MORE) downloads one HTML page with the secret masked; access
(the page trades the link's one-time code for the token and keeps it in localStorage, takes the code out of
the address, sends the token in a header on every call and sets no cookie; a link works once, and one any
website opens does not log the board out; the field on the no-token screen takes the whole link or just the
code; it says how to open the board without a token, ignores and clears an old cookie, keeps its event
stream live and serves a manifest with no secret in it); the
look picker (the engine remembers the look, each look keeps its own layout, an unknown `?look=` is
ignored); in iris, each lane's fact and timeline. Every flow runs in both looks: the projects
`chromium` and `webkit` open the board in ink, `chromium-iris` and `webkit-iris` in iris, and each test
checks the page really is in its look. The
worst-case card (every mark, a long project name and title) is screenshot at 260, 310 and 360 px in
light and dark: the card's frame must hold whatever a card carries.

### Screenshots

`e2e/tests/visual.spec.ts` takes the board (Lanes and Grid), the panel, the panel of a session that asked questions
(ASKED & ANSWERED open) and the same one with DECIDED and STILL OPEN open, an idea's panel, the menu and the
idea form at 1440 and 1000 px, and the settings (folded, the model choice, the quiet switches, the
rows left to the file), hours and usage panels, light and dark. Five of those panels are also shot at 360
px, the header with the clock's hint (the mark on HOURS) at 1440 and 1280 px, HOURS opening with the hint at 1440 px, and the worst-case card at 260, 310 and 360 px: 77
per project, in
`e2e/__screenshots__/<project>/` (`chromium`, `webkit`, `chromium-iris`, `webkit-iris`).

WebKit draws at 2x and the screenshots are kept at CSS size, so a line one device pixel wide (iris
on a Retina screen) can drop out of a WebKit baseline even though the browser draws it. Check such
lines at device scale (`scale: 'device'`) when one seems to be missing.

- **When a screenshot fails** the page changed. Look at the diff (`e2e/test-results/*/…-diff.png`;
  CI uploads them as the `e2e-diffs` artifact). A bug: fix it. A change you meant: update.
- **To update**: `scripts/e2e.sh --update`, then read every changed image (`git diff --stat
  e2e/__screenshots__`) before committing them with the change that caused them. Never update to
  make a red run green without looking.
- **When to update**: after a change to board layout, styles, copy or the fixture. Do not update
  for a different machine; a baseline made outside the container is wrong by definition.
- Selectors use roles and visible text, so a restyle does not break a flow. A screenshot of a view
  that scrolls sideways is taken with the target fully in view, so the click does not move the page.

## Rules

Each comes from a bug that came back more than once; every one is cheap to follow.

1. **Thresholds come from the spec**, not from what the code happens to reach: the validator's
   floors, a p-value, a pixel size. A test never builds in a miss it knows about.
2. **Fixtures copy real shapes.** Count the shape in local agent files first (read-only), sanitise
   it, and say in the test where it was seen. Never invent a record shape.
3. **A "nothing to find" test needs noise:** random data from a fixed seed, never identical hours.
4. **A screenshot proves layout, not size or fit.** Measure what you claim, and name each shot after
   what it shows.
5. **Every promise names its test.** A sentence in the docs, the CHANGELOG or `--help` that says
   what happens ("off stops X", "no tools") has a test that fails when it stops being true.
6. **One fact, one source.** The server works out a window, label, unit, range or reason once and
   sends it; the face and the CLI never recompute it or read English.
7. **Anything new that touches sessions goes through every gate:** exclude, temp, hidden, automated
   origin, the `[clock]` switch, `forget` and the pack. `tests/filters.rs` sweeps every table with
   a `session_id` for the sessions eye leaves out.
8. **Long-running parts read settings fresh on every tick.** A key that truly needs a restart says
   `restart: true`, and the settings panel writes the note from that flag.
9. **Safe by default.** A new agent's headless run is used for judging or summaries only once a
   lock-down test exists.
10. **A reader that carries state between reads** gets the every-split test
    (`assert_every_split_matches_whole` in `src/turns/testing.rs`) before it merges.

## Checks

Before a push, everything CI runs:

```
cargo fmt --all --check
cargo clippy --locked --all-targets -- -D warnings
cargo test --locked
cargo test --locked --lib -- --ignored   # the slow ones, about a minute and a half; the Linux job runs it
typos
cd face && npm run typecheck && npm test && npm run build && npm run site:build
scripts/e2e.sh        # when the board or the fixture changed
```

CI also type-checks the site (`npm --prefix ../site run typecheck`). The site imports from
`face/src`, so a face change can break it without breaking the face.
