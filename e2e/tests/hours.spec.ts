// The HOURS panel, answered from the face's synthetic clock data, and the mark on its button.
import type { Locator, Page } from '@playwright/test';
import { demoClock, emptyClock } from '../../face/src/data/clockSample';
import { hintClock, tooFewClock } from '../../face/src/data/clockStates';
import { answerClock, escMeets, expect, settled, test } from '../support';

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

// The clock's hint is a mark on HOURS, not a box in the header: with it the row takes exactly the room it takes
// without, even with the longest hint the engine words (a break's, at the biggest ratio), and the words are in HOURS.
const LONGEST = 'An hour or more since a break: your corrections usually run 9.9x now.';
const withHint = (text: string) => {
  const c = hintClock();
  return { ...c, now: { ...c.now, hint: { text, offer: true } } };
};
const hoursButton = (board: Page) => board.locator('.hd button', { hasText: /^HOURS$/ });
// ink slides the panel in; measure where it comes to rest
const atRest = (panel: Locator) => panel.evaluate((el) => Promise.all(el.getAnimations({ subtree: true }).map((a) => a.finished)));
const headerBoxes = (board: Page) => board.locator('.hd button').evaluateAll((els) => els.map((el) => {
  const r = el.getBoundingClientRect();
  return { name: el.textContent || el.getAttribute('aria-label'), left: Math.round(r.left), right: Math.round(r.right) };
}));

test.describe('the header with the longest hint', () => {
  for (const width of [1000, 1280, 1440, 1600]) {
    test(`has no box for it, keeps every button where it was and in view at ${width}`, async ({ board }) => {
      await board.setViewportSize({ width, height: 900 });
      await expect(board.getByRole('button', { name: '+ IDEA' })).toBeVisible();
      await expect(board.locator('.hmark')).toHaveCount(0);
      await settled(board);
      const without = await headerBoxes(board);
      await answerClock(board, withHint(LONGEST));
      await board.reload();
      await expect(board.locator('.hd .hmark')).toBeVisible();
      await settled(board);
      await expect(board.locator('.hourhint')).toHaveCount(0);
      await expect(board.getByRole('button', { name: 'Settings', exact: true })).toBeInViewport({ ratio: 1 });
      await expect(board.getByRole('button', { name: '+ IDEA' })).toBeInViewport({ ratio: 1 });
      const out = await board.locator('.hd button').evaluateAll((els) => els.flatMap((el) => {
        const r = el.getBoundingClientRect();
        return r.width > 0 && (r.left < 0 || r.right > window.innerWidth) ? [`${el.textContent || el.getAttribute('aria-label')} ${Math.round(r.left)}-${Math.round(r.right)}`] : [];
      }));
      expect(out).toEqual([]);
      // the mark takes no room: every button is where it was without the hint (the accessible name of HOURS is the one thing that differs)
      const named = (boxes: typeof without) => boxes.map((b) => ({ ...b, name: b.name === `HOURS: ${LONGEST}` ? 'HOURS' : b.name }));
      expect(named(await headerBoxes(board))).toEqual(named(without));
    });
  }
});

test.describe('the hint on HOURS', () => {
  test('is one accent-coloured mark on the button, with the words in its tooltip and accessible name', async ({ board }) => {
    await answerClock(board, withHint(LONGEST));
    await board.reload();
    const mark = hoursButton(board).locator('.hmark');
    await expect(mark).toBeVisible();
    await expect(board.getByRole('button', { name: `HOURS: ${LONGEST}`, exact: true })).toHaveAttribute('title', `HOURS: ${LONGEST}`);
    // no text beside it, and nothing else in the header is a hint
    await expect(hoursButton(board)).toHaveText('HOURS');
    await expect(board.locator('.hd .hourhint')).toHaveCount(0);
    // the same accent as the rest of the look draws with, and it sits on the button's top edge
    const { colour, accent, top, box } = await mark.evaluate((el) => {
      const probe = document.createElement('i');
      probe.style.background = 'var(--accent)';
      document.body.appendChild(probe);
      const accent = getComputedStyle(probe).backgroundColor;
      probe.remove();
      const m = el.getBoundingClientRect();
      const b = el.parentElement!.getBoundingClientRect();
      return { colour: getComputedStyle(el).backgroundColor, accent, top: m.top + m.height / 2 - b.top, box: { w: m.width, h: m.height } };
    });
    expect(colour).toBe(accent);
    expect(top).toBeLessThan(16);
    expect(box.w).toBeLessThanOrEqual(10);
    expect(box.h).toBeLessThanOrEqual(10);
  });

  test('has no mark when the clock has no hint', async ({ board }) => {
    await answerClock(board, demoClock(4));
    await board.reload();
    await expect(hoursButton(board)).toBeVisible();
    await settled(board);
    await expect(board.locator('.hmark')).toHaveCount(0);
    await expect(board.getByRole('button', { name: 'HOURS', exact: true })).not.toHaveAttribute('aria-label');
  });

  test('opens with the whole hint on top, wrapped and never cut', async ({ board }) => {
    await answerClock(board, withHint(LONGEST));
    await board.reload();
    await board.getByRole('button', { name: `HOURS: ${LONGEST}`, exact: true }).click();
    const panel = board.getByRole('complementary', { name: 'Hours' });
    const line = panel.locator('.hhint');
    await expect(line).toHaveText(LONGEST);
    await expect(panel.locator('.cdiagram')).toBeVisible();
    await atRest(panel);
    const m = await line.evaluate((el) => {
      const r = el.getBoundingClientRect();
      const title = el.closest('header')!.querySelector('h2')!.getBoundingClientRect();
      const panelBox = el.closest('.pagewrap')!.getBoundingClientRect();
      return { right: r.right, panelRight: panelBox.right, above: title.top - r.bottom, cut: el.scrollWidth > el.clientWidth || el.scrollHeight > el.clientHeight, overflow: getComputedStyle(el).textOverflow };
    });
    expect(m.cut).toBe(false);
    expect(m.overflow).toBe('clip');
    expect(m.right).toBeLessThanOrEqual(m.panelRight);
    expect(m.above).toBeGreaterThanOrEqual(0);
  });

  test('wraps on a phone, inside the screen', async ({ board }) => {
    await board.setViewportSize({ width: 360, height: 800 });
    await answerClock(board, withHint(LONGEST));
    await board.reload();
    await board.getByRole('button', { name: `HOURS: ${LONGEST}`, exact: true }).click();
    const panel = board.getByRole('complementary', { name: 'Hours' });
    const line = panel.locator('.hhint');
    await expect(line).toHaveText(LONGEST);
    await atRest(panel);
    const m = await line.evaluate((el) => {
      const r = el.getBoundingClientRect();
      return { left: r.left, right: r.right, lines: Math.round(r.height / parseFloat(getComputedStyle(el).lineHeight)), cut: el.scrollWidth > el.clientWidth || el.scrollHeight > el.clientHeight };
    });
    expect(m.left).toBeGreaterThanOrEqual(0);
    expect(m.right).toBeLessThanOrEqual(360);
    expect(m.lines).toBeGreaterThanOrEqual(2);
    expect(m.cut).toBe(false);
  });

  test('has no line in the panel when there is no hint', async ({ board }) => {
    await answerClock(board, demoClock(4));
    await board.reload();
    await board.getByRole('button', { name: 'HOURS', exact: true }).click();
    const panel = board.getByRole('complementary', { name: 'Hours' });
    await expect(panel.locator('.cdiagram')).toBeVisible();
    await expect(panel.locator('.hhint')).toHaveCount(0);
  });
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

// The ESC button stays at the panel's top right while the panel scrolls; it never meets a button of the panel (the TABLE
// switch of the diagram, above all), whatever the width. The cost and TOOLS views of USAGE share the panel: tools.spec.
for (const width of [360, 1440]) {
  test.describe(`the ESC button on HOURS at ${width}`, () => {
    test.use({ viewport: { width, height: 900 } });

    test('never covers a control, however far the panel is scrolled', async ({ board }) => {
      await answerClock(board, demoClock(4));
      await board.getByRole('button', { name: 'HOURS', exact: true }).click();
      const panel = board.getByRole('complementary', { name: 'Hours' });
      await expect(panel.locator('.cdiagram')).toBeVisible();
      expect(await escMeets(board, '.page.hours')).toEqual([]);
      await panel.getByRole('button', { name: 'TABLE' }).first().click();
      await expect(panel.locator('.ctable tbody tr').first()).toBeVisible();
      expect(await escMeets(board, '.page.hours')).toEqual([]);
    });
  });
}

// The names above the diagram ("your morning", drawn in capitals and spaced out by iris) say which parts of the day are the bad
// ones. Two names that would touch go on separate rows, whatever the look draws and however wide the screen is: the width that
// counts is the one the text really has on screen, not a guess of it. Every row is read from the rendered words.
const BAD_DAYS = {
  'a morning and an afternoon': [{ from_h: 6, to_h: 8, label: 'morning' }, { from_h: 11, to_h: 13, label: 'afternoon' }],
  'an afternoon and an evening': [{ from_h: 12, to_h: 14, label: 'afternoon' }, { from_h: 16, to_h: 18, label: 'evening' }],
  'a night, a morning and an afternoon': [{ from_h: 22, to_h: 4, label: 'night' }, { from_h: 6, to_h: 8, label: 'morning' }, { from_h: 9, to_h: 11, label: 'afternoon' }],
  'an evening and a night': [{ from_h: 17, to_h: 19, label: 'evening' }, { from_h: 20, to_h: 23, label: 'night' }],
} as const;

/** The names that touch another on the same row, or run out of the drawing, as the page draws them. */
const touching = (panel: Locator) => panel.locator('.cdiagram').evaluate((svg) => {
  const frame = svg.getBoundingClientRect();
  const names = [...svg.querySelectorAll('.cband-label')].map((el) => ({ text: el.textContent!, box: el.getBoundingClientRect() }));
  const found: string[] = [];
  names.forEach((a, i) => {
    if (a.box.left < frame.left - 0.5 || a.box.right > frame.right + 0.5) found.push(`"${a.text}" runs out of the drawing`);
    for (const b of names.slice(i + 1)) {
      const sameRow = Math.min(a.box.bottom, b.box.bottom) - Math.max(a.box.top, b.box.top) > 2;
      const gap = Math.max(a.box.left, b.box.left) - Math.min(a.box.right, b.box.right);
      if (sameRow && gap < 2) found.push(`"${a.text}" and "${b.text}" are ${Math.round(gap * 10) / 10} px apart on one row`);
    }
  });
  return { found, rows: new Set(names.map((n) => Math.round(n.box.top))).size };
});

for (const width of [360, 700, 1000, 1440]) {
  test.describe(`the names of the bad stretches on HOURS at ${width}`, () => {
    test.use({ viewport: { width, height: 900 } });

    test('never touch each other or leave the drawing', async ({ board }) => {
      let first = true;
      for (const [what, bad] of Object.entries(BAD_DAYS)) {
        if (!first) {
          await board.keyboard.press('Escape');
          await board.unroute('**/api/clock*');
        }
        first = false;
        await answerClock(board, { ...demoClock(4), bad });
        await board.getByRole('button', { name: 'HOURS', exact: true }).click();
        const panel = board.getByRole('complementary', { name: 'Hours' });
        await expect(panel.locator('.cband-label')).toHaveCount(bad.length);
        await atRest(panel);
        await board.evaluate(() => document.fonts.ready.then(() => new Promise((ok) => requestAnimationFrame(() => requestAnimationFrame(ok)))));
        const { found } = await touching(panel);
        expect(found, what).toEqual([]);
      }
    });
  });
}
