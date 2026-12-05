// The text floor, in both looks: no text under 14.5 px and no capitals in the muted colour, on the board and in every panel, menu,
// form, tooltip, toast and empty or loading state, at 360, 901 and 1440 px. A chart's words are drawn in SVG user units and scaled
// to the chart's box, so for them the size that counts is the font size times the scale on screen.
//
// Every state is read as it first shows, folded, empty or loading, and again with everything open: `unfoldAll` alone would hide
// what a folded heading says ("8 FOUND · OFF"), what a folded list says ("+2 DONE") and what an empty lane says.
import type { Locator, Page } from '@playwright/test';
import { demoClock, emptyClock } from '../../face/src/data/clockSample';
import { hintClock, tooFewClock } from '../../face/src/data/clockStates';
import { demoTools } from '../../face/src/data/toolsSample';
import { answerClock, answerTools, card, done, expect, NOW, test, unfoldAll } from '../support';

const FLOOR = 14.5;

/** Every text on the page that is under the floor, or in capitals in the muted colour, named with its size. */
const under = (p: Page) => p.evaluate((floor) => {
  const probe = document.createElement('i');
  probe.style.color = 'var(--mute)';
  document.body.append(probe);
  const mute = getComputedStyle(probe).color;
  probe.remove();
  const found = new Set<string>();
  for (const el of document.body.querySelectorAll('*')) {
    // text of its own, or a field that shows the user's text or a placeholder
    const field = el.matches('input:not([type=checkbox], [type=radio], [type=hidden]), textarea, select');
    if (!field && ![...el.childNodes].some((n) => n.nodeType === 3 && n.textContent!.trim() !== '')) continue;
    const css = getComputedStyle(el);
    const r = el.getBoundingClientRect();
    if (css.visibility === 'hidden' || css.display === 'none' || r.width <= 0 || r.height <= 0) continue;
    const text = field ? ((el as HTMLInputElement).value || (el as HTMLInputElement).placeholder || el.tagName.toLowerCase()) : el.textContent!.trim();
    const drawn = el.closest('svg') !== null;
    const scale = drawn ? ((el as SVGGraphicsElement).getScreenCTM()?.a ?? 1) : 1;
    const size = Math.round(Number.parseFloat(css.fontSize) * scale * 100) / 100;
    const name = `${el.tagName.toLowerCase()}.${String((el.className as unknown) instanceof SVGAnimatedString ? (el.className as unknown as SVGAnimatedString).baseVal : el.className).trim().replace(/\s+/g, '.')} "${text.slice(0, 20)}"`;
    if (size < floor) found.add(`${name} is ${size}px`);
    // capitals: set by the style, drawn by ink's pixel font (which has no lower case), or written that way (an acronym of up to three letters is a word, not a label)
    const caps = css.textTransform === 'uppercase' || /silkscreen/i.test(css.fontFamily) || (text === text.toUpperCase() && /[A-Z].*[A-Z].*[A-Z].*[A-Z]|[A-Z]{2,} [A-Z]{2,}/.test(text));
    if (!drawn && caps && css.color === mute) found.add(`${name} is muted capitals`);
  }
  return [...found].sort();
}, FLOOR);

/** A route that answers after `ms`, so a loading state can be read. */
const slow = (p: Page, glob: string, ms: number) => p.route(glob, async (route) => { await new Promise((ok) => setTimeout(ok, ms)); await route.continue(); });

for (const width of [360, 901, 1440]) {
  test.describe(`the text floor at ${width}`, () => {
    test.use({ viewport: { width, height: 900 } });

    test('the board, in lanes and in a grid, with its empty lanes', async ({ board }) => {
      expect(await under(board)).toEqual([]);
      await board.getByRole('button', { name: 'Settings', exact: true }).click();
      await board.getByRole('group', { name: 'Layout' }).getByRole('button', { name: 'GRID' }).click();
      await board.keyboard.press('Escape');
      await expect(board.locator('.board.gridview')).toBeVisible();
      expect(await under(board)).toEqual([]);
      // a project with empty lanes: the drawers and rails of what is empty
      await board.locator('.pbar button').nth(3).click();
      expect(await under(board)).toEqual([]);
      await board.getByRole('button', { name: 'Settings', exact: true }).click();
      await board.getByRole('group', { name: 'Layout' }).getByRole('button', { name: 'LANES' }).click();
      await board.keyboard.press('Escape');
      await expect(board.locator('.board.lanes')).toBeVisible();
      expect(await under(board)).toEqual([]);
    });

    test('Settings and Tonight, with every section open, and Settings while it loads', async ({ board }) => {
      await slow(board, '**/api/settings*', 1500);
      await board.getByRole('button', { name: 'Settings', exact: true }).click();
      const settings = board.getByRole('complementary', { name: 'Settings' });
      await expect(settings.getByText('Loading…')).toBeVisible();
      expect(await under(board)).toEqual([]);
      await expect(settings.getByRole('heading', { name: 'AGENTS' })).toBeVisible();
      // as it opens, every section folded to its heading and the summary beside it
      await expect(settings.locator('.fsum').first()).toBeVisible();
      expect(await under(board)).toEqual([]);
      await unfoldAll(settings);
      expect(await under(board)).toEqual([]);
      await board.keyboard.press('Escape');
      await board.getByRole('button', { name: /Tonight: 2/ }).click();
      const night = board.getByRole('complementary', { name: 'Tonight' });
      await expect(night.getByRole('heading', { name: /PLANNED AND RUNNING/ })).toBeVisible();
      expect(await under(board)).toEqual([]);
      await unfoldAll(night);
      expect(await under(board)).toEqual([]);
    });

    test('a session and an idea in the panel, its conversation while it loads, MORE open, and the card menus', async ({ board }) => {
      await slow(board, '**/api/cards/*/conversation*', 1500);
      await card(board, /Retry failed webhook/).click();
      const panel = board.getByRole('complementary', { name: 'Session detail' });
      await expect(panel.getByRole('heading', { level: 2 })).toBeVisible();
      // as it opens, its details folded
      await expect(panel.locator('.fsec:not(.open)').first()).toBeVisible();
      expect(await under(board)).toEqual([]);
      await panel.getByRole('button', { name: /^CONVERSATION/ }).click();
      await expect(panel.getByText('Loading the conversation')).toBeVisible();
      expect(await under(board)).toEqual([]);
      await unfoldAll(panel);
      await panel.getByRole('button', { name: /MORE/ }).click();
      expect(await under(board)).toEqual([]);
      await board.keyboard.press('Escape');
      await board.keyboard.press('Escape');
      await card(board, /Write a changelog generator/).click();
      await expect(board.getByRole('complementary', { name: 'Session detail' }).getByRole('heading', { level: 2, name: /Write a changelog generator/ })).toBeVisible();
      expect(await under(board)).toEqual([]);
      await board.keyboard.press('Escape');
      await card(board, /Fix stale tokens/).click({ button: 'right' });
      await expect(board.getByRole('menu')).toBeVisible();
      expect(await under(board)).toEqual([]);
    });

    test('the forms: a new idea, a reminder with its date picker, forget and the keys', async ({ board }) => {
      await board.getByRole('button', { name: '+ IDEA' }).click();
      await expect(board.getByRole('form', { name: 'New idea' })).toBeVisible();
      expect(await under(board)).toEqual([]);
      await board.keyboard.press('Escape');
      await card(board, /Fix stale tokens/).click({ button: 'right' });
      await board.getByRole('menuitem', { name: 'PICK A DATE…' }).click();
      await expect(board.getByRole('form', { name: 'Remind me' })).toBeVisible();
      expect(await under(board)).toEqual([]);
      await board.keyboard.press('Escape');
      await card(board, /Fix stale tokens/).click({ button: 'right' });
      await board.getByRole('menuitem', { name: 'FORGET…' }).click();
      await expect(board.getByRole('form', { name: 'Forget this session' })).toBeVisible();
      expect(await under(board)).toEqual([]);
      await board.keyboard.press('Escape');
      await board.keyboard.press('?');
      await expect(board.getByRole('dialog', { name: 'Keyboard shortcuts' })).toBeVisible();
      expect(await under(board)).toEqual([]);
    });

    test('the DECISIONS view: while it loads, both tabs, a search that finds something and one that finds nothing', async ({ board }) => {
      await slow(board, '**/api/decisions*', 1500);
      await board.getByRole('button', { name: 'DECISIONS', exact: true }).click();
      const view = board.getByRole('complementary', { name: 'Decisions' });
      await expect(view.getByText('Loading…')).toBeVisible();
      expect(await under(board)).toEqual([]);
      await expect(view.locator('.dlog').first()).toBeVisible();
      expect(await under(board)).toEqual([]);
      await view.getByRole('tab', { name: /^STILL OPEN/ }).click();
      await expect(view.locator('.dnote')).toBeVisible();
      expect(await under(board)).toEqual([]);
      await view.getByRole('searchbox').fill('clock');
      await expect(view.locator('.dlog mark').first()).toBeVisible();
      expect(await under(board)).toEqual([]);
      await view.getByRole('searchbox').fill('zzzzzz');
      await expect(view.locator('.uempty')).toBeVisible();
      expect(await under(board)).toEqual([]);
    });

    test('search results, and TOOLS under the pointer', async ({ board }) => {
      await board.getByPlaceholder('Search every session').fill('tokens');
      await expect(board.locator('.results .card').first()).toBeVisible();
      expect(await under(board)).toEqual([]);
      // a search that finds nothing
      await board.getByPlaceholder('Search every session').fill('zzzqqq');
      await expect(board.locator('.results .empty')).toBeVisible();
      expect(await under(board)).toEqual([]);
      await board.getByPlaceholder('Search every session').fill('');
      await answerTools(board, demoTools(7));
      await board.getByRole('button', { name: 'USAGE' }).click();
      const usage = board.getByRole('complementary', { name: 'Usage' });
      await usage.getByRole('button', { name: 'TOOLS' }).click();
      const row = usage.locator('.tvrow').first();
      await row.scrollIntoViewIfNeeded();
      await row.hover();
      await expect(board.locator('.ctip').first()).toBeVisible();
      expect(await under(board)).toEqual([]);
    });

    test('an empty board: the empty lanes, in lanes and in a grid, and the header that says all is clear', async ({ board }) => {
      await board.route('**/api/board*', async (route) => {
        const res = await route.fetch();
        const body = await res.json();
        for (const c of body.columns) c.cards = [];
        // the archive is not empty, so this is a quiet board and not a new user's welcome
        await route.fulfill({ response: res, json: { ...body, archive_count: Math.max(1, body.archive_count) } });
      });
      await board.reload();
      await expect(board.getByRole('button', { name: /ALL CLEAR/ })).toBeVisible();
      expect(await under(board)).toEqual([]);
      // Done is the one lane that stays a lane with nothing in it
      await done(board).click();
      await expect(board.locator('.board.lanes .empty')).toBeVisible();
      expect(await under(board)).toEqual([]);
      await board.getByRole('button', { name: 'Settings', exact: true }).click();
      await board.getByRole('group', { name: 'Layout' }).getByRole('button', { name: 'GRID' }).click();
      await board.keyboard.press('Escape');
      await expect(board.locator('.board.gridview .empty')).toBeVisible();
      expect(await under(board)).toEqual([]);
    });

    test('a session whose sub-agents are mostly done, folded behind "+N DONE", and its older messages while they load', async ({ board }) => {
      await board.route(/\/api\/cards\/[^/?]+$/, async (route) => {
        if (route.request().method() !== 'GET') return route.fallback();
        const res = await route.fetch();
        const body = await res.json();
        const kid = (n: number, status: string) => ({ kind: 'child', key: `kid${n}`, title: `Sub-agent ${n}`, status, detail: '', link: null });
        await route.fulfill({ response: res, json: { ...body, child_count: 3, streams: [...body.streams, kid(1, 'running'), kid(2, 'done'), kid(3, 'done')] } });
      });
      // the first page says there is more; the older one is slow, so the link can be read while it loads
      await board.route('**/api/cards/*/conversation*', async (route) => {
        const older = new URL(route.request().url()).searchParams.has('before');
        if (older) await new Promise((ok) => setTimeout(ok, 4000));
        const messages = [{ role: 'user', text: 'Please look at the webhook retries.', ts: NOW - 60_000, tools: 0, truncated: false }];
        await route.fulfill({ json: { messages, more: !older, next_before: older ? null : 3 } });
      });
      await card(board, /Retry failed webhook/).click();
      const panel = board.getByRole('complementary', { name: 'Session detail' });
      await expect(panel.getByRole('button', { name: '+2 DONE' })).toBeVisible();
      expect(await under(board)).toEqual([]);
      await panel.getByRole('button', { name: '+2 DONE' }).click();
      await expect(panel.getByRole('button', { name: 'HIDE DONE' })).toBeVisible();
      expect(await under(board)).toEqual([]);
      await panel.getByRole('button', { name: /^CONVERSATION/ }).click();
      await panel.getByRole('button', { name: 'SHOW EARLIER' }).click();
      await expect(panel.getByRole('button', { name: 'LOADING…' })).toBeVisible();
      expect(await under(board)).toEqual([]);
    });

    test('the welcome page of a board with no sessions, and the board while it loads', async ({ board }) => {
      await board.route('**/api/board*', async (route) => {
        await new Promise((ok) => setTimeout(ok, 1500));
        await route.fulfill({ json: { columns: [], archive_count: 0, generated_at: Date.now() } });
      });
      await board.reload();
      await expect(board.locator('.loading')).toBeVisible();
      expect(await under(board)).toEqual([]);
      await expect(board.locator('.welcome')).toBeVisible();
      expect(await under(board)).toEqual([]);
    });

    test('a toast with its undo button', async ({ board }) => {
      await card(board, /Fix the flaky checkout/).click({ button: 'right' });
      await board.getByRole('menuitem', { name: 'MARK DONE' }).click();
      await expect(board.locator('.toast').first()).toBeVisible();
      expect(await under(board)).toEqual([]);
    });

    test('USAGE, its tooltip and table, and TOOLS', async ({ board }) => {
      await board.getByRole('button', { name: 'USAGE' }).click();
      const usage = board.getByRole('complementary', { name: 'Usage' });
      await expect(usage.getByRole('heading', { name: /BY PROJECT/ })).toBeVisible();
      await hoverChart(board, usage.locator('.cdiagram').first());
      await expect(board.locator('.ctip').first()).toBeVisible();
      expect(await under(board)).toEqual([]);
      await usage.getByRole('button', { name: 'TABLE' }).first().click();
      await expect(usage.locator('.ctable').first()).toBeVisible();
      expect(await under(board)).toEqual([]);
    });

    test('TOOLS, in its bars and in its tables', async ({ board }) => {
      await answerTools(board, demoTools(7));
      await board.getByRole('button', { name: 'USAGE' }).click();
      const usage = board.getByRole('complementary', { name: 'Usage' });
      await usage.getByRole('button', { name: 'TOOLS' }).click();
      await expect(usage.locator('.tvagent').first()).toBeVisible();
      expect(await under(board)).toEqual([]);
      await usage.locator('.tvagent').first().getByRole('button', { name: /Slack/ }).click();
      await usage.getByRole('button', { name: 'TABLE' }).first().click();
      await expect(usage.locator('.ctable').first()).toBeVisible();
      expect(await under(board)).toEqual([]);
    });

    test('HOURS, with its tooltip, its table and its empty, short and hint states', async ({ board }) => {
      await answerClock(board, demoClock(4));
      await board.getByRole('button', { name: 'HOURS', exact: true }).click();
      const hours = board.getByRole('complementary', { name: 'Hours' });
      await expect(hours.locator('.cdiagram')).toBeVisible();
      await hoverChart(board, hours.locator('.cdiagram').first());
      await expect(board.locator('.ctip').first()).toBeVisible();
      expect(await under(board)).toEqual([]);
      await hours.getByRole('button', { name: 'TABLE' }).first().click();
      await expect(hours.locator('.ctable').first()).toBeVisible();
      expect(await under(board)).toEqual([]);
      for (const body of [emptyClock(4), tooFewClock(), hintClock()]) {
        await board.keyboard.press('Escape');
        await board.unroute('**/api/clock*');
        await answerClock(board, body);
        await board.getByRole('button', { name: 'HOURS', exact: true }).click();
        await expect(hours).toBeVisible();
        await board.waitForTimeout(300);
        expect(await under(board)).toEqual([]);
      }
    });
  });
}

/** The owners' names on the cards' `→ OWNER words` lines that are cut short. */
const cutNames = (p: Page) => p.locator('.card .next .chip .lbl').evaluateAll((els) => els.flatMap((el) => (el.scrollWidth > el.clientWidth + 1 ? [`${el.textContent} is cut: ${el.scrollWidth} px of text in ${el.clientWidth}`] : [])));

// A name is never cut while the words after it still have room to give: they take the ellipsis, and the name only when it alone is
// wider than the line. Every card of the fixture that names an owner (ANTIGRAVITY is the longest), in lanes and in a grid.
for (const width of [360, 1440]) {
  test.describe(`the owner's name on a card at ${width}`, () => {
    test.use({ viewport: { width, height: 900 } });

    test('is whole, in lanes and in a grid, where the words after it are cut instead', async ({ board }) => {
      const names = board.locator('.card .next .chip .lbl');
      await expect(names.filter({ hasText: 'ANTIGRAVITY' })).toHaveCount(1);
      expect(await cutNames(board)).toEqual([]);
      await board.getByRole('button', { name: 'Settings', exact: true }).click();
      await board.getByRole('group', { name: 'Layout' }).getByRole('button', { name: 'GRID' }).click();
      await board.keyboard.press('Escape');
      await expect(board.locator('.board.gridview')).toBeVisible();
      await expect(names.filter({ hasText: 'ANTIGRAVITY' })).toHaveCount(1);
      expect(await cutNames(board)).toEqual([]);
      // the line holds the name and the start of the words, which end in the ellipsis
      const line = board.locator('.card', { hasText: 'Count the quokkas' }).locator('.next');
      const [name, words] = await line.evaluate((el) => {
        const chip = el.querySelector('.chip')!.getBoundingClientRect();
        return [Math.round(chip.right), Math.round(el.getBoundingClientRect().right)];
      });
      expect(name).toBeLessThan(words!);
    });
  });
}

/** Move the pointer over the middle of a chart, where a column or an hour has a tooltip. */
async function hoverChart(p: Page, chart: Locator) {
  await chart.scrollIntoViewIfNeeded();
  const box = (await chart.boundingBox())!;
  await p.mouse.move(box.x + box.width * 0.55, box.y + box.height * 0.5);
}
