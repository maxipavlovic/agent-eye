// Nothing scrolls sideways on a phone, in either look: HOURS, USAGE, TOOLS, Settings, Tonight and a session's panel, at 360 and
// 390 px, in every state a panel has (folded and open, chart and table). A table keeps its text at 14.5 px or more, so one that does
// not fit its row wraps or stacks its cells. The only box that may scroll sideways is a TOOLS table's own, never the page.
import type { Page } from '@playwright/test';
import { demoClock } from '../../face/src/data/clockSample';
import { demoTools } from '../../face/src/data/toolsSample';
import { answerClock, answerTools, card, expect, test, unfoldAll } from '../support';

/** What sticks out of the screen: the page itself, a panel that scrolls sideways, or a table wider than the screen. */
const sideways = (p: Page) => p.evaluate(async () => {
  // a panel slides in (ink): measure where it comes to rest; what loops for good (the live marks) is not waited for
  await Promise.all(document.getAnimations().filter((a) => a.effect?.getComputedTiming().iterations !== Infinity).map((a) => a.finished.catch(() => undefined)));
  const out: string[] = [];
  const vw = document.documentElement.clientWidth;
  const name = (el: Element) => `${el.tagName.toLowerCase()}.${String(el.className).trim().replace(/\s+/g, '.')}`;
  if (document.documentElement.scrollWidth > vw) out.push(`the page is ${document.documentElement.scrollWidth} px wide on a ${vw} px screen`);
  for (const el of document.querySelectorAll('.page, .modal, .ctx, .menu, .tvscroll')) {
    const wide = el.scrollWidth - el.clientWidth;
    // a TOOLS table has a scroll box of its own: that box may scroll, as long as it is itself on the screen
    if (wide > 1 && !el.matches('.tvscroll')) out.push(`${name(el)} scrolls sideways by ${wide} px`);
    if (el.getBoundingClientRect().right > vw + 1) out.push(`${name(el)} ends ${Math.round(el.getBoundingClientRect().right - vw)} px past the screen`);
  }
  for (const t of document.querySelectorAll('.ctable')) {
    if (t.closest('.tvscroll')) continue;
    const r = t.getBoundingClientRect();
    if (r.width > 0 && (r.right > vw + 1 || t.scrollWidth > t.clientWidth + 1)) out.push(`a table (${(t.querySelector('caption')?.textContent ?? '').slice(0, 30)}) is ${Math.round(Math.max(r.right, t.scrollWidth))} px wide on a ${vw} px screen`);
  }
  return out;
});

/** Collects what sticks out in each state of a flow, so one failure names every state. */
const watch = (p: Page) => {
  const found: string[] = [];
  return { found, at: async (state: string) => { for (const f of await sideways(p)) found.push(`${state}: ${f}`); } };
};

for (const width of [360, 390]) {
  test.describe(`nothing scrolls sideways at ${width}`, () => {
    test.use({ viewport: { width, height: 800 } });

    test('HOURS: the diagram, the tables, with every agent', async ({ board }) => {
      await answerClock(board, demoClock(4));
      await board.getByRole('button', { name: 'HOURS', exact: true }).click();
      const hours = board.getByRole('complementary', { name: 'Hours' });
      await expect(hours.locator('.cdiagram')).toBeVisible();
      await expect(hours.locator('.ctable tbody tr').first()).toBeVisible();
      const w = watch(board);
      await w.at('the diagram');
      await hours.getByRole('button', { name: 'TABLE' }).first().click();
      await expect(hours.locator('.ctable').first()).toBeVisible();
      await w.at('the hours table');
      expect(w.found).toEqual([]);
    });

    test('USAGE: the cost chart and its tables, by project and by model', async ({ board }) => {
      await board.getByRole('button', { name: 'USAGE' }).click();
      const usage = board.getByRole('complementary', { name: 'Usage' });
      await expect(usage.getByRole('heading', { name: /DAILY COST/ })).toBeVisible();
      const w = watch(board);
      await w.at('the panel');
      for (const by of ['BY PROJECT', 'BY MODEL']) {
        await usage.getByRole('button', { name: by }).click();
        await usage.getByRole('button', { name: 'TABLE' }).first().click();
        await expect(usage.locator('.ctable').first()).toBeVisible();
        await w.at(`the cost table ${by.toLowerCase()}`);
        await usage.getByRole('button', { name: 'CHART' }).first().click();
        await w.at(`the cost chart ${by.toLowerCase()}`);
      }
      expect(w.found).toEqual([]);
    });

    test('TOOLS: the bars and the tables', async ({ board }) => {
      await answerTools(board, demoTools(7));
      await board.getByRole('button', { name: 'USAGE' }).click();
      const usage = board.getByRole('complementary', { name: 'Usage' });
      await usage.getByRole('button', { name: 'TOOLS' }).click();
      await expect(usage.locator('.tvagent').first()).toBeVisible();
      const w = watch(board);
      await w.at('the bars');
      await usage.getByRole('button', { name: 'TABLE' }).first().click();
      await expect(usage.locator('.ctable').first()).toBeVisible();
      await w.at('the tables');
      expect(w.found).toEqual([]);
    });

    test('DECISIONS: both tabs, with the longest project name', async ({ board }) => {
      await board.getByRole('button', { name: 'DECISIONS', exact: true }).click();
      const view = board.getByRole('complementary', { name: 'Decisions' });
      await expect(view.locator('.dlog').first()).toBeVisible();
      await expect(view.getByRole('heading', { name: /customer-billing-reconciliation-service-monorepo/ })).toBeVisible();
      const w = watch(board);
      await w.at('DECIDED');
      await view.getByRole('tab', { name: /^STILL OPEN/ }).click();
      await expect(view.locator('.dnote')).toBeVisible();
      await w.at('STILL OPEN');
      expect(w.found).toEqual([]);
    });

    test('Settings and Tonight, folded and with every section open', async ({ board }) => {
      const w = watch(board);
      await board.getByRole('button', { name: 'Settings', exact: true }).click();
      const settings = board.getByRole('complementary', { name: 'Settings' });
      await expect(settings.locator('.fsum').first()).toBeVisible();
      await w.at('Settings folded');
      await unfoldAll(settings);
      await w.at('Settings open');
      await board.keyboard.press('Escape');
      await board.getByRole('button', { name: /Tonight: 2/ }).click();
      const night = board.getByRole('complementary', { name: 'Tonight' });
      await expect(night.getByRole('heading', { name: /PLANNED AND RUNNING/ })).toBeVisible();
      await w.at('Tonight folded');
      await unfoldAll(night);
      await w.at('Tonight open');
      expect(w.found).toEqual([]);
    });

    test('a session and an idea in the panel, folded and with every section open', async ({ board }) => {
      const w = watch(board);
      for (const [title, state] of [[/Retry failed webhook/, 'a session'], [/Write a changelog generator/, 'an idea']] as const) {
        await card(board, title).click();
        const panel = board.getByRole('complementary', { name: 'Session detail' });
        await expect(panel.getByRole('heading', { level: 2 })).toBeVisible();
        await w.at(`${state} folded`);
        await unfoldAll(panel);
        await w.at(`${state} open`);
        await panel.getByRole('button', { name: /MORE/ }).click();
        await w.at(`${state} with MORE`);
        await board.keyboard.press('Escape');
        await board.keyboard.press('Escape');
      }
      expect(w.found).toEqual([]);
    });
  });
}
