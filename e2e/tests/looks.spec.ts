// The two looks: the picker, each look's own state, and the chart text that must stay readable in both.
import { demoClock } from '../../face/src/data/clockSample';
import { hintClock } from '../../face/src/data/clockStates';
import { answerClock, card, done, expect, lane, problems, test } from '../support';

/** Forget what the page keeps as settings, but not its token: that is how it gets in (the link is not opened again). */
const forgetSettings = (p: import('@playwright/test').Page) =>
  p.evaluate(() => { const t = localStorage.getItem('eye.token')!; localStorage.clear(); localStorage.setItem('eye.token', t); });

// It is evening and hints are on: the engine says so in the words it uses.
const evening = () => {
  const c = hintClock();
  return { ...c, now: { ...c.now, hint: { text: 'Evening: your corrections usually run 1.8x now.', offer: true } } };
};

test.describe('looks', () => {
  test('the settings panel switches the look, and the engine remembers it for the next page', async ({ board, eye, look }) => {
    const other = look === 'ink' ? 'iris' : 'ink';
    await board.getByRole('button', { name: 'Settings', exact: true }).click();
    const looks = board.getByRole('group', { name: 'Look' });
    await expect(looks.getByRole('button', { name: look.toUpperCase() })).toHaveAttribute('aria-pressed', 'true');
    await looks.getByRole('button', { name: other.toUpperCase() }).click();
    await expect(board.locator('html')).toHaveAttribute('data-look', other);
    await expect(board.getByRole('region', { name: /^needs you/i })).toBeVisible();
    expect((await eye.api('/api/prefs'))['eye.look']).toBe(other);
    // a new page without ?look= opens in the saved look: the engine's, with this browser's copy gone
    await forgetSettings(board);
    await board.goto(eye.base + '/');
    await expect(board.locator('html')).toHaveAttribute('data-look', other);
    await expect(board.getByRole('region', { name: /^needs you/i })).toBeVisible();
    // leaving a page cancels its event stream (WebKit reports that); anything else is a problem
    expect(problems(board).filter((p) => !/\/api\/events .*(cancelled|ERR_ABORTED)/i.test(p))).toEqual([]);
  });

  test('iris: each lane head says one fact and draws one tick per session', async ({ board, look }) => {
    test.skip(look !== 'iris', 'the lane facts and timelines are iris parts');
    const head = (name: RegExp) => lane(board, name).locator('.chead');
    await expect(head(/^needs you/i).locator('.lfact')).toHaveText('oldest ask 1d');
    await expect(head(/^waiting/i).locator('.lfact')).toHaveText('on Dana');
    await expect(head(/^running/i).locator('.lfact')).toHaveText('2 working now');
    await expect(head(/^paused/i).locator('.lfact')).toHaveText('2 this week');
    for (const [name, n] of [['ideas', 3], ['running', 2], ['needs you', 5], ['waiting', 3], ['paused', 2]] as const) {
      await expect(head(new RegExp(`^${name}`, 'i')).locator('.tline .tk')).toHaveCount(n);
    }
    // the title block under the board counts what is open and what is done
    await expect(board.locator('.tblock')).toContainText('15 open · 4 done · 0 archived');
    // no stamps per session in iris: a card is told apart by its words
    await expect(board.locator('.sigil')).toHaveCount(0);
  });

  test('each look keeps its own layout: Grid in one, Lanes in the other, both back after switching', async ({ board, eye, look }) => {
    const other = look === 'ink' ? 'iris' : 'ink';
    const pick = async (name: string) => {
      await board.getByRole('button', { name: 'Settings', exact: true }).click();
      await board.getByRole('group', { name: 'Look' }).getByRole('button', { name: name.toUpperCase() }).click();
      await expect(board.locator('html')).toHaveAttribute('data-look', name);
    };
    await board.getByRole('button', { name: 'Settings', exact: true }).click();
    await board.getByRole('group', { name: 'Layout' }).getByRole('button', { name: 'Grid' }).click();
    await expect(board.locator('.board.gridview')).toBeVisible();
    await board.keyboard.press('Escape');
    await pick(other);
    await expect(board.locator('.board.lanes')).toBeVisible();
    // the layout comes back from the engine, not only from this browser
    await forgetSettings(board);
    await pick(look);
    await expect(board.locator('.board.gridview')).toBeVisible();
    const prefs = await eye.api('/api/prefs');
    expect(prefs[`eye.${look}.layout`]).toBe('grid');
    expect(prefs[`eye.${other}.layout`]).toBeUndefined();
  });

  test('a look in the address holds for that page only; an unknown one falls back to the saved look', async ({ board, eye, look }) => {
    // the board was opened with ?look=<look> (iris) or without it (ink): nothing was saved either way
    expect(await board.evaluate(() => localStorage.getItem('eye.look'))).toBeNull();
    expect((await eye.api('/api/prefs'))['eye.look']).toBeUndefined();
    await eye.api('/api/prefs', { 'eye.look': look });
    await board.goto(`${eye.base}/?look=nope`);
    await expect(board.locator('html')).toHaveAttribute('data-look', look);
    await board.goto(`${eye.base}/?look=constructor`);
    await expect(board.locator('html')).toHaveAttribute('data-look', look);
    await expect(board.getByRole('region', { name: /^needs you/i })).toBeVisible();
  });

  test('hint: HOURS carries the mark and opens with the words, the card you work in has its mark, and its menu offers Continue tonight first', async ({ board }) => {
    await answerClock(board, evening());
    await board.reload();
    const hours = board.getByRole('button', { name: /^HOURS: Evening: your corrections usually run 1\.8x now/ });
    await expect(hours).toBeVisible();
    await expect(hours.locator('.hmark')).toBeVisible();
    await hours.click();
    const panel = board.getByRole('complementary', { name: 'Hours' });
    await expect(panel).toBeVisible();
    await expect(panel.locator('.hhint')).toHaveText('Evening: your corrections usually run 1.8x now.');
    await board.keyboard.press('Escape');
    // only the card you have open carries the mark
    await expect(board.getByRole('img', { name: /^Evening: your corrections/ })).toHaveCount(0);
    await card(board, /Fix stale tokens/).click();
    await expect(board.getByRole('heading', { level: 2, name: /Fix stale tokens/ })).toBeVisible();
    await expect(board.getByRole('img', { name: /^Evening: your corrections/ })).toHaveCount(1);
    await board.keyboard.press('Escape');
    await card(board, /Fix stale tokens/).click({ button: 'right' });
    const items = board.getByRole('menu').getByRole('menuitem');
    await expect(items.first()).toHaveText('CONTINUE TONIGHT…');
    await expect(board.getByRole('menu')).toContainText('Evening: your corrections usually run 1.8x now.');
    await expect(board.getByRole('menu')).not.toContainText('Hand this to the night shift');
    // a card that is not waiting on you gets the usual menu
    await board.keyboard.press('Escape');
    await card(board, /Add dark mode/).click({ button: 'right' });
    await expect(board.getByRole('menu').getByRole('menuitem').first()).toHaveText('MARK DONE');
  });
});

// A chart's words are drawn in SVG user units and the chart is scaled to its box, so the size that counts is the font size
// times the scale on screen. Nothing may be read at under 14.5 px, in either look, from a phone to a wide screen (the chart sets
// its own size to make it so: `useChartFont`). floor.spec.ts scans every state; these two read the whole of each chart.
const onScreenSizes = (p: import('@playwright/test').Page, selector: string) =>
  p.locator(selector).evaluateAll((els) => els.map((el) => Number.parseFloat(getComputedStyle(el).fontSize) * (el as SVGTextElement).getScreenCTM()!.a));

for (const width of [360, 640, 1000, 1440]) {
  test.describe(`readable size at ${width}`, () => {
    test.use({ viewport: { width, height: 900 } });

    test('every word in the HOURS charts is at least 14.5 px on screen', async ({ board }) => {
      await answerClock(board, demoClock(4));
      await board.getByRole('button', { name: 'HOURS', exact: true }).click();
      await expect(board.locator('.hours .cdiagram')).toBeVisible();
      const sizes = await onScreenSizes(board, 'aside[aria-label=Hours] svg text');
      expect(sizes.length).toBeGreaterThan(10);
      expect(Math.min(...sizes)).toBeGreaterThanOrEqual(14.5 - 0.005);
    });

    test('every word in the USAGE chart is at least 14.5 px on screen', async ({ board }) => {
      await board.getByRole('button', { name: 'USAGE' }).click();
      const panel = board.getByRole('complementary', { name: 'Usage' });
      await expect(panel.getByRole('heading', { name: /DAILY COST/ })).toBeVisible();
      const sizes = await onScreenSizes(board, 'aside[aria-label=Usage] svg text');
      expect(sizes.length).toBeGreaterThan(3);
      expect(Math.min(...sizes)).toBeGreaterThanOrEqual(14.5 - 0.005);
    });
  });
}
