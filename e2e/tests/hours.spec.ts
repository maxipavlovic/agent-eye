// The HOURS panel, answered from the face's synthetic clock data, and the header around its hint.
import { demoClock, emptyClock } from '../../face/src/data/clockSample';
import { hintClock, tooFewClock } from '../../face/src/data/clockStates';
import { answerClock, expect, test } from '../support';

test.describe('hours', () => {
  test('data: the verdict, the diagram and a tooltip per hour', async ({ board }) => {
    await answerClock(board, demoClock(4));
    await board.getByRole('button', { name: 'HOURS', exact: true }).click();
    const panel = board.getByRole('complementary', { name: 'Hours' });
    await expect(panel.locator('.verdict')).toContainText('Mostly you.');
    await expect(panel.locator('.cdiagram')).toBeVisible();
    await panel.locator('.cfocus').focus();
    await board.keyboard.press('Home');
    await expect(panel.locator('.ctip')).toContainText('00:00–01:00');
    await panel.getByRole('button', { name: 'TABLE' }).first().click();
    await expect(panel.locator('.ctable tbody tr').first()).toBeVisible();
    await board.keyboard.press('Escape');
    await expect(panel).toHaveCount(0);
  });

  test('too few: a plain sentence and no chart', async ({ board }) => {
    await answerClock(board, tooFewClock());
    await board.getByRole('button', { name: 'HOURS', exact: true }).click();
    const panel = board.getByRole('complementary', { name: 'Hours' });
    await expect(panel).toContainText('Not enough data yet: 120 prompts, 6 corrections.');
    await expect(panel.locator('.cdiagram')).toHaveCount(0);
  });

  test('empty: says nothing is recorded; a missing route says not available', async ({ board }) => {
    await answerClock(board, emptyClock(4));
    await board.getByRole('button', { name: 'HOURS', exact: true }).click();
    await expect(board.getByRole('complementary', { name: 'Hours' })).toContainText('Nothing recorded yet');
    await board.keyboard.press('Escape');
    await board.unroute('**/api/clock*');
    await answerClock(board, { error: 'no' }, 404);
    await board.getByRole('button', { name: 'HOURS', exact: true }).click();
    await expect(board.getByRole('complementary', { name: 'Hours' })).toContainText('Not available in this version');
  });
});

// The longest hint the engine words (a break's, at the biggest ratio) must not push the gear or + IDEA out of the header.
test.describe('the header with the longest hint', () => {
  for (const width of [1000, 1280, 1440, 1600]) {
    test(`keeps every header button in view at ${width}`, async ({ board }) => {
      await board.setViewportSize({ width, height: 900 });
      const c = hintClock();
      const text = 'An hour or more since a break: your corrections usually run 9.9x now.';
      await answerClock(board, { ...c, now: { ...c.now, hint: { text, offer: true } } });
      await board.reload();
      await expect(board.locator('.hourhint')).toBeVisible();
      await expect(board.getByRole('button', { name: 'Settings', exact: true })).toBeInViewport({ ratio: 1 });
      await expect(board.getByRole('button', { name: '+ IDEA' })).toBeInViewport({ ratio: 1 });
      const out = await board.locator('.hd button').evaluateAll((els) => els.flatMap((el) => {
        const r = el.getBoundingClientRect();
        return r.width > 0 && (r.left < 0 || r.right > window.innerWidth) ? [`${el.textContent || el.getAttribute('aria-label')} ${Math.round(r.left)}-${Math.round(r.right)}`] : [];
      }));
      expect(out).toEqual([]);
    });
  }
});

test.describe('on a touch screen', () => {
  test.use({ hasTouch: true });

  test('tapping an HOURS column shows that hour', async ({ board }) => {
    await answerClock(board, demoClock(4));
    await board.getByRole('button', { name: 'HOURS', exact: true }).click();
    const panel = board.getByRole('complementary', { name: 'Hours' });
    await expect(panel.locator('.cdiagram')).toBeVisible();
    await expect(panel.locator('.ctip')).toHaveCount(0);
    // the middle of hour 12's column: the chart is 720 units wide, its plot starts at 48 and ends 8 short of the edge
    const tapHour12 = async () => {
      const svg = (await panel.locator('.cdiagram').boundingBox())!;
      const x = 48 + ((720 - 48 - 8) / 24) * 12.5;
      await board.touchscreen.tap(svg.x + (svg.width * x) / 720, svg.y + svg.height * 0.8);
      await expect(panel.locator('.ctip')).toContainText('12:00–13:00', { timeout: 1000 });
    };
    // the board's cards still settle into place under the panel for a moment: tap again until the chart holds still
    await expect(tapHour12).toPass();
  });
});
