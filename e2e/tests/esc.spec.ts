// The ESC button stays at a panel's top right while the panel scrolls. Scrolled from top to bottom, it never meets a
// control, a row or a line of text, whatever the width: 360 px (the whole screen), 901 px (the first width with a side
// panel, 700 px wide) and 1440 px. USAGE, TOOLS and HOURS are in usage.spec.ts, tools.spec.ts and hours.spec.ts.
import type { Locator } from '@playwright/test';
import { card, escMeets, expect, test, unfoldAll } from '../support';

for (const width of [360, 901, 1440]) {
  test.describe(`the ESC button on Settings, Tonight and a session's panel at ${width}`, () => {
    test.use({ viewport: { width, height: 900 } });

    test('Settings: nothing scrolls under it, with every section open', async ({ board }) => {
      await board.getByRole('button', { name: 'Settings', exact: true }).click();
      const panel = board.getByRole('complementary', { name: 'Settings' });
      await expect(panel.getByRole('heading', { name: 'LOOK' })).toBeVisible();
      await unfoldAll(panel);
      expect(await escMeets(board, '.page.settings', { text: true })).toEqual([]);
    });

    test('Tonight: nothing scrolls under it, with every run and memory shown', async ({ board }) => {
      await board.getByRole('button', { name: /Tonight: 2/ }).click();
      const panel = board.getByRole('complementary', { name: 'Tonight' });
      await expect(panel.getByRole('heading', { name: /PLANNED AND RUNNING/ })).toBeVisible();
      await unfoldAll(panel);
      expect(await escMeets(board, '.page.night', { text: true })).toEqual([]);
    });

    test('a session: nothing scrolls under MORE, ? and ESC, with every section open', async ({ board }) => {
      await card(board, /Retry failed webhook/).click();
      const panel = board.getByRole('complementary', { name: 'Session detail' });
      await expect(panel.getByRole('heading', { level: 2 })).toBeVisible();
      await unfoldAll(panel);
      expect(await escMeets(board, '.page:not(.settings):not(.night)', { pinned: '.ptop', text: true })).toEqual([]);
    });
  });
}

// The buttons of these panels are in the band above their title (the whole screen on a phone, a band of its own from 901 px up), so
// the title has the whole width and starts right under the band, in either look: it used to give up 90 or 200 px on the right for
// buttons that had moved, and iris put it 44 px lower than ink on a phone.
const header = (panel: Locator) => panel.locator('.dh').evaluate((el) => {
  const css = getComputedStyle(el);
  const wrap = el.closest('.pagewrap')!.getBoundingClientRect();
  return { padding: [css.paddingTop, css.paddingRight, css.paddingBottom, css.paddingLeft], titleTop: Math.round(el.querySelector('h2')!.getBoundingClientRect().top - wrap.top) };
});

for (const width of [901, 1000, 1440]) {
  test.describe(`the title of a panel at ${width}`, () => {
    test.use({ viewport: { width, height: 900 } });

    test('has the whole width in Settings, Tonight and a session', async ({ board }) => {
      await board.getByRole('button', { name: 'Settings', exact: true }).click();
      expect((await header(board.getByRole('complementary', { name: 'Settings' }))).padding).toEqual(['0px', '0px', '0px', '0px']);
      await board.keyboard.press('Escape');
      await board.getByRole('button', { name: /Tonight: 2/ }).click();
      expect((await header(board.getByRole('complementary', { name: 'Tonight' }))).padding).toEqual(['0px', '0px', '0px', '0px']);
      await board.keyboard.press('Escape');
      await card(board, /Retry failed webhook/).click();
      expect((await header(board.getByRole('complementary', { name: 'Session detail' }))).padding).toEqual(['0px', '0px', '0px', '0px']);
    });
  });
}

for (const width of [360, 390, 640, 900]) {
  test.describe(`the title of a panel on a phone, at ${width}`, () => {
    test.use({ viewport: { width, height: 800 } });

    test('starts right under the band, as far down in Settings and Tonight as in the other look', async ({ board }) => {
      await board.getByRole('button', { name: 'Settings', exact: true }).click();
      const settings = await header(board.getByRole('complementary', { name: 'Settings' }));
      await board.keyboard.press('Escape');
      await board.getByRole('button', { name: /Tonight: 2/ }).click();
      const night = await header(board.getByRole('complementary', { name: 'Tonight' }));
      // the band is 56 px, then the 8 px the page keeps under it
      for (const h of [settings, night]) {
        expect(h.padding).toEqual(['0px', '0px', '0px', '0px']);
        expect(h.titleTop).toBe(64);
      }
    });
  });
}
