# agent-eye face

The TypeScript front end of the agent-eye board: Preact + signals, built with Vite. The Rust engine serves the JSON API (`../docs/api.md`) and, once built, this app at `/`.

## Build

```
cd face
npm ci
npm run build          # -> dist/
cd .. && cargo build --release   # embeds face/dist in the binary
```

`cargo build` works without node or a built face: with no `face/dist/index.html` it embeds nothing and `/` serves a plain page saying the board was not built in. Rebuild cargo after changing `face/dist`.

## Dev loop

```
cd face && npm run watch                       # vite build --watch -> dist/
EYE_FACE_DIR=face/dist eye serve --port 7441   # reads dist/ on every request, no cargo rebuild
```

Open the URL `eye serve` prints (`/?t=<token>`: the page keeps the token in localStorage and sends it as `X-Eye-Token`). Reload after each rebuild. Use a temporary `EYE_HOME` and `EYE_CLAUDE_DIR` when experimenting.

## Layout

- `index.html`, `src/main.tsx`: the real app. `createStore(liveSource())`, then the look.
- `src/api/`: the API shapes, one file per area: `board.ts` (cards, ideas, `Source`, the one interface the store reads from), `night.ts`, `usage.ts`, `clock.ts` and `settings.ts`. `types.ts` only re-exports them, so imports name `api/types`.
- `src/data/live.ts`: `Source` over the API and `/api/events`. `src/data/fixture.ts`: `Source` over `fixtures/sample/` (synthetic, committed), or over `fixtures/real/` (a git-ignored snapshot of your own board) when that exists.
- `src/store.ts`: signals and actions. Looks never fetch. The parts with their own actions live in `src/store/`: `night.ts`, `loose.ts`, `ideas.ts` and `settings.ts`, each `(src, state, toast) => actions` that `createStore` composes (`state.ts` holds what they share, `plan.ts` the one-sentence note of a resume or a start). The `Store` type is in `store.ts`. `src/format.ts`: pure helpers (ages, "next" owners, paths, tokens).
- `src/pixel/`: `sprite.ts` turns text rows into SVG; `Pix.tsx` is the component.
- `src/board/`: the board every look shares, one module per part:
  - `look.tsx`: what a look gives (`Look`: its header, project bar, lane head, welcome, loading, footer and `Art`, the drawings the shared parts ask for); `LookProvider` and `useLook()`.
  - `Board.tsx` composes the page from the look's parts. `Lanes.tsx`, `Grid.tsx`, `Paused.tsx`: the two layouts. `Card.tsx`: a card, its marks and its "next" line (the fixed frame). `Results.tsx`: search results.
  - `Detail.tsx` with `Sections.tsx`, `Conversation.tsx`, `Move.tsx`: the side panel. `CardMenu.tsx`: the right-click menu.
  - `Settings.tsx`: the settings gear's panel, whose LOOK section picks the look, the accent colour, the layout and the theme. `SettingsAgent.tsx`, `SettingsModel.tsx` and `SettingsQuiet.tsx` are the sections that save to `config.toml`; `SettingsParts.tsx` is what every row is made of; `switchLook.ts` changes the look.
  - `Hours.tsx`: the HOURS panel. `ClockChart.tsx` draws its diagrams and `clockModel.ts` works out their words and ranges from what the engine sent.
  - `CostChart.tsx` and `dailyCost.ts`: the daily cost columns of the USAGE panel.
  - `chartParts.tsx` (the column path, the tooltip and the colours every chart shares), `chartPalette.ts` (the categorical colours) and `charts.css`: no chart library, inline SVG.
  - `board.css`, `modal.css` and `charts.css`: the styles of these parts. **A class that `board/` uses is styled here; the looks set tokens and ornament only.** See "Styles" below.
  - `HeaderParts.tsx`: the header's controls, the same in every look. `gaze.ts`: where the eyes look.
  - Small helpers: `pieces.tsx` (the sigil, token counts and marks), `WorkedRows.tsx`, `usageText.ts`, `hint.ts`, `highlight.tsx`, `copy.ts`, `save.ts`, `panelEsc.ts`.
  - `IdeaForm.tsx`, `Remind.tsx`, `DatePick.tsx`, `Night.tsx`, `Usage.tsx`, `Loose.tsx`, `Forget.tsx`, `KeyHelp.tsx`, `Toasts.tsx`: forms and panels.
  - `keys.ts` (board keys), `walk.ts` (arrows step through cards), `layout.ts` (layout and folded lanes, per look), `columns.ts`, `model.ts` (projects), `folder.ts`, `worked.ts`.
- `src/looks/names.ts`: the looks' names and the settings picker's labels. `src/looks/index.ts`: the loaders. Each look is a folder with a `Root.tsx` (its `Look` in a `LookProvider` around `Board`), its parts and its styles:
  - `src/looks/ink/`: `look.tsx` (the parts and the pixel `Art`), `Header.tsx`, `Head.tsx`, `Eye.tsx` with `eyeArt.ts` and `eyeTracker.ts`, `Welcome.tsx`, `art.ts` (the sprites), `tokens.css`, `eye.css`, `ink.css`.
  - `src/looks/iris/`: `look.tsx` (the parts, the welcome and the title block), `art.tsx` (hairline drawings), `Header.tsx` (cells and the project strips), `Head.tsx` (count, fact, timeline), `facts.ts`, `Eye.tsx` with `eyeFollow.ts`, `tokens.css`, `iris.css`.

## The looks

Two looks, picked in the settings gear (the LOOK section, or `,`: INK or IRIS, shared by every browser as `eye.look`) or with `?look=` for one page; an unknown name falls back to ink.

- `ink`: a one-bit printed board (warm paper, black ink, dithered greys, vermilion for what needs you). See `src/looks/ink/NOTES.md`.
- `iris`: the board as a technical drawing in one-pixel lines (header cells, condensed counts, a fact and a timeline under each lane, a title block). See `src/looks/iris/NOTES.md`.

Both have the Lanes and the Grid layout, the same cards, panel, forms, keys and the eight accent colours.

**Adding a look.**

1. Make `src/looks/<name>/` with a `Look` (`board/look.tsx` lists what it gives) and a `Root.tsx` that wraps `Board` in it. Build its header from `board/HeaderParts.tsx` and drive its eye with `board/gaze.ts`; the look only draws.
2. Write a style sheet that imports `board/modal.css`, `board/charts.css` and `board/board.css` first and then says only what is the look's own (see "Styles" below), and a `tokens.css` with the eight accents and the look's line (`--line`, `--line-heavy`), with a test like `iris/tokens.test.ts` (the checks are in `src/colourCheck.ts`).
3. Add the look to `LOOK_LIST` in `src/looks/names.ts` (the picker's label) and its loader to `looks` in `src/looks/index.ts`.
4. For the offline sample: `looks/<name>/index.html`, `src/looks/<name>/main.tsx` and a `look:<name>` script.
5. Add two Playwright projects in `e2e/playwright.config.ts`, make their baselines with `scripts/e2e.sh --update --project=…` and look at every one.
6. List any new font's license in `../licenses/`.

A look's chunk loads only when it is picked.

## Styles

A class that `board/` uses is styled in `board/`: `board.css` for the parts, `modal.css` for dialogs and menus, `charts.css` for the charts. A look's sheet imports them first and then sets two things only:

- **Tokens**, in its `tokens.css`: colours, fonts, `--line` (the border a look draws: ink two art pixels of ink, iris one hairline), `--hair`, `--inset`.
- **Ornament**: what makes the look itself, such as borders and shadows, type and spacing, the drawings. A look's rule has the weight of the shared rule and comes after it, so it wins.

Before a class is added to `board.css` or a look, grep the face (`.tsx` and every `.css`) for its name: one name with two meanings restyles a part nobody touched (the `.facts` list of the clock did that to the panel's meta line). A rule that moves from a look into `board.css` must not change which of two same-weight rules wins on an element both match; `scripts/e2e.sh` shows it as a changed screenshot.

17 rules are still written word for word in both looks, because moving them into `board.css` would change which rule wins or could not be shown safe; the top of each look's sheet names them and says why. The rest moved to `board.css` (XR-2, and five more after the 14.5 px floor). `looks/sheets.test.ts` finds them: it fails on a rule both sheets repeat that the comment on top does not name, and when this number is not the count.

## Agents and the user

The board does not assume a name or an agent. Next-step owners are `You` (the user), the card's agent (`Card.agent_name`, e.g. `Claude`) or another person. The idea form shows an agent picker only when `GET /api/agents` lists more than one agent.

## Offline sample board

```
npm run look           # -> dist-looks/ink/index.html
npm run look:iris      # -> dist-looks/iris/index.html
```

One self-contained file (sample data, fonts and sprites inlined) that opens from `file://`. The sample is a developer's week across five made-up projects; its times are moved on load, so it always looks fresh. The project site serves this file as its live demo.

## Screenshots and media

```
node tools/shot.mjs "file://$PWD/dist-looks/ink/index.html" shots/board.png --w 1440 --h 900
node tools/media.mjs ../assets   # board-light.png, board-dark.png, board-demo.gif
```

`tools/shot.mjs` options: `--dark`, `--w`, `--h`, `--dpr`, `--click`, `--type '#q=text'`, `--eval`, `--full`, `--reduced-motion`. Both tools need headless Chrome with remote debugging on port 9223 (see the top of `tools/cdp.mjs`); `media.mjs` also needs `ffmpeg`.

## Tests

```
npm test               # vitest (happy-dom): the live and fixture sources, the store, the looks
npm run typecheck      # strict TypeScript
npm run coverage       # coverage/lcov.info
```

A test of a shared part sits next to it, `board/<Part>.test.ts`, and runs under both looks: `describe.each(LOOKS)('$name', ({ Root }) => …)` with `LOOKS` from `src/testing/looks.ts`, and `mountBoard` from `src/testing/mount.ts`. A test that only makes sense in one look stays in that look's folder (`looks/ink/Root.test.ts`, `looks/iris/Root.test.ts`).

## Site

The project site lives in `../site` (a small Vite project). `npm run site:dev` and `npm run site:build` run it from here; the output is `../site/dist`.
