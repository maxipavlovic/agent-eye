// The ESC button stays at a panel's top right while the panel scrolls. Scrolled from top to bottom, it never meets a
// control, a row or a line of text, whatever the width: 360 px (the whole screen), 901 px (the first width with a side
// panel, 700 px wide) and 1440 px. USAGE, TOOLS and HOURS are in usage.spec.ts, tools.spec.ts and hours.spec.ts.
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
