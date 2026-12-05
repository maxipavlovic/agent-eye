// Iris: no text under 14.5 px and no capitals in the muted colour, on the board and in every panel and form, at 360 and 1440 px.
// The chart tables of USAGE and HOURS (14 px on a phone) and the text inside the charts have rules of their own (tools.spec.ts,
// visual.spec.ts); everything else the page draws counts, buttons and headings included.
import type { Page } from '@playwright/test';
import { answerClock, answerTools, card, expect, test, unfoldAll } from '../support';
import { demoClock } from '../../face/src/data/clockSample';
import { demoTools } from '../../face/src/data/toolsSample';

/** Every element with text of its own that is under 14.5 px, or in capitals in the muted colour, named with its size. */
const under = (p: Page) => p.evaluate(() => {
  const probe = document.createElement('i');
  probe.style.color = 'var(--mute)';
  document.body.append(probe);
  const mute = getComputedStyle(probe).color;
  probe.remove();
  const found = new Set<string>();
  for (const el of document.body.querySelectorAll('*')) {
    if (el.closest('svg, .ctable')) continue;
    if (![...el.childNodes].some((n) => n.nodeType === 3 && n.textContent!.trim() !== '')) continue;
    const css = getComputedStyle(el);
    const r = el.getBoundingClientRect();
    if (css.visibility === 'hidden' || css.display === 'none' || r.width <= 1 || r.height <= 1) continue;
    const text = el.textContent!.trim();
    const caps = css.textTransform === 'uppercase';
    const size = Number.parseFloat(css.fontSize);
    const name = `${el.tagName.toLowerCase()}.${String(el.className).trim().replace(/\s+/g, '.')} "${text.slice(0, 20)}"`;
    if (size < 14.5) found.add(`${name} is ${size}px`);
    if (caps && css.color === mute) found.add(`${name} is muted capitals`);
  }
  return [...found].sort();
});

for (const width of [360, 1440]) {
  test.describe(`the text floor in iris at ${width}`, () => {
    test.use({ viewport: { width, height: 900 } });
    test.beforeEach(({ look }) => { test.skip(look !== 'iris', 'ink draws its labels in the pixel font; this is the iris floor'); });

    test('the board, in lanes and in a grid', async ({ board }) => {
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

    test('Settings and Tonight, with every section open', async ({ board }) => {
      await board.getByRole('button', { name: 'Settings', exact: true }).click();
      const settings = board.getByRole('complementary', { name: 'Settings' });
      await expect(settings.getByRole('heading', { name: 'LOOK' })).toBeVisible();
      await unfoldAll(settings);
      expect(await under(board)).toEqual([]);
      await board.keyboard.press('Escape');
      await board.getByRole('button', { name: /Tonight: 2/ }).click();
      const night = board.getByRole('complementary', { name: 'Tonight' });
      await expect(night.getByRole('heading', { name: /PLANNED AND RUNNING/ })).toBeVisible();
      await unfoldAll(night);
      expect(await under(board)).toEqual([]);
    });

    test('a session and an idea in the panel, MORE open, and the card menu', async ({ board }) => {
      await card(board, /Retry failed webhook/).click();
      const panel = board.getByRole('complementary', { name: 'Session detail' });
      await expect(panel.getByRole('heading', { level: 2 })).toBeVisible();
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

    test('the forms: a new idea, the date picker and the keys', async ({ board }) => {
      await board.getByRole('button', { name: '+ IDEA' }).click();
      await expect(board.getByRole('form', { name: 'New idea' })).toBeVisible();
      expect(await under(board)).toEqual([]);
      await board.keyboard.press('Escape');
      await card(board, /Fix stale tokens/).click({ button: 'right' });
      await board.getByRole('menuitem', { name: 'PICK A DATE…' }).click();
      await expect(board.getByRole('form', { name: 'Remind me' })).toBeVisible();
      expect(await under(board)).toEqual([]);
      await board.keyboard.press('Escape');
      await board.keyboard.press('?');
      await expect(board.getByRole('dialog', { name: 'Keyboard shortcuts' })).toBeVisible();
      expect(await under(board)).toEqual([]);
    });

    test('USAGE, TOOLS and HOURS', async ({ board }) => {
      await board.getByRole('button', { name: 'USAGE' }).click();
      await expect(board.getByRole('heading', { name: /BY PROJECT/ })).toBeVisible();
      expect(await under(board)).toEqual([]);
      await board.keyboard.press('Escape');
      await answerTools(board, demoTools(7));
      await board.getByRole('button', { name: 'USAGE' }).click();
      await board.getByRole('complementary', { name: 'Usage' }).getByRole('button', { name: 'TOOLS' }).click();
      await expect(board.locator('.tvagent').first()).toBeVisible();
      expect(await under(board)).toEqual([]);
      await board.keyboard.press('Escape');
      await answerClock(board, demoClock(4));
      await board.getByRole('button', { name: 'HOURS', exact: true }).click();
      await expect(board.locator('.cdiagram')).toBeVisible();
      expect(await under(board)).toEqual([]);
    });
  });
}
