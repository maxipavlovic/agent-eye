// Screenshots of the real page: the board in both layouts, the panel, an idea's panel, the menu, the idea form and
// the usage, hours and settings panels (folded, the model choice, the quiet switches, the rows left to the file), light
// and dark, at two widths (and five panels at phone width). Baselines are made by `scripts/e2e.sh --update`
// in the pinned Playwright container (see docs/testing.md). The server clock, the browser clock
// and the time zone are fixed, so what the page says about time is the same on every run.
import type { Page } from '@playwright/test';
import { hintClock } from '../../face/src/data/clockStates';
import { demoClock } from '../../face/src/data/clockSample';
import { demoTools } from '../../face/src/data/toolsSample';
import { card, done, expect, settled, test } from '../support';

const SCHEMES = ['light', 'dark'] as const;
const WIDTHS = [1440, 1000] as const;

// the layout lives in the settings panel: open it, press, and close it again
const layout = async (p: Page, name: 'Lanes' | 'Grid') => {
  await p.getByRole('button', { name: 'Settings', exact: true }).click();
  await p.getByRole('group', { name: 'Layout' }).getByRole('button', { name }).click();
  await p.keyboard.press('Escape');
  await expect(p.getByRole('complementary', { name: 'Settings' })).toHaveCount(0);
};

/** Every scrolled box back at its top. WebKit sometimes scrolls the panel a few pixels when a field takes focus, so
 * without this a shot of an open Settings section is not the same twice. */
const toTop = (p: Page) =>
  p.evaluate(() => {
    for (const el of document.querySelectorAll<HTMLElement>('*')) if (el.scrollTop) el.scrollTop = 0;
    window.scrollTo(0, 0);
  });

const VIEWS: Record<string, (p: Page) => Promise<void>> = {
  lanes: async (p) => { await layout(p, 'Lanes'); },
  grid: async (p) => { await layout(p, 'Grid'); },
  panel: async (p) => {
    await card(p, /Fix stale tokens/).click();
    await expect(p.getByRole('heading', { level: 2, name: /Fix stale tokens/ })).toBeVisible();
    await expect(p.getByRole('heading', { name: /LEFTOVERS/ })).toBeVisible();
  },
  // the panel of a session that asked questions, with ASKED & ANSWERED open and in view
  asked: async (p) => {
    await card(p, /Retry failed webhook/).click();
    await expect(p.getByRole('heading', { level: 2, name: /Retry failed webhook/ })).toBeVisible();
    await p.getByRole('button', { name: /^ASKED & ANSWERED/ }).click();
    await expect(p.getByText('How many retries before giving up?')).toBeVisible();
    // the section in the middle of the panel, clear of its top bar, so every question is in the shot
    await p.locator('#asked').evaluate((el) => el.scrollIntoView({ block: 'center' }));
  },
  // the same panel with DECIDED and STILL OPEN open, and the questions still open said in Needs you
  decided: async (p) => {
    await card(p, /Retry failed webhook/).click();
    await expect(p.getByRole('heading', { level: 2, name: /Retry failed webhook/ })).toBeVisible();
    await p.getByRole('button', { name: /^DECIDED/ }).click();
    await p.getByRole('button', { name: /^STILL OPEN/ }).click();
    await expect(p.getByText('Retry on every 4xx response')).toBeVisible();
    await expect(p.getByText('1 question still open')).toBeVisible();
    // STILL OPEN in the middle, so DECIDED above it is clear of the panel's top bar
    await p.locator('#stillopen').evaluate((el) => el.scrollIntoView({ block: 'center' }));
  },
  // the panel of a finished tidy of memory: its report in counts and names, with APPLY and SHOW DIFF, in view
  tidy: async (p) => {
    await done(p).click();
    await card(p, /Summarise the audit log export/).click();
    await expect(p.getByRole('heading', { level: 2, name: /Summarise the audit log export/ })).toBeVisible();
    await p.getByRole('button', { name: 'REVIEW', exact: true }).click();
    await expect(p.getByRole('button', { name: 'APPLY' })).toBeVisible();
    await p.locator('#night-run').evaluate((el) => el.scrollIntoView({ block: 'start' }));
  },
  menu: async (p) => {
    // a card that is fully in view at 1000 px, so the click does not scroll the lanes
    await card(p, /Fix stale tokens/).click({ button: 'right' });
    await expect(p.getByRole('menu')).toBeVisible();
  },
  'idea-panel': async (p) => {
    await card(p, /Write a changelog generator/).click();
    await expect(p.getByRole('heading', { level: 2, name: /Write a changelog generator/ })).toBeVisible();
  },
  'idea-form': async (p) => {
    await p.getByRole('button', { name: '+ IDEA' }).click();
    await expect(p.getByRole('form', { name: 'New idea' })).toBeVisible();
  },
  // the panel as it opens: LOOK open, every other section folded to its status
  settings: async (p) => {
    await p.getByRole('button', { name: 'Settings', exact: true }).click();
    await expect(p.getByRole('heading', { name: 'AGENTS' })).toBeVisible();
  },
  // SUMMARIES open, with the field Other… shows
  'settings-model': async (p) => {
    const panel = p.getByRole('complementary', { name: 'Settings' });
    await p.getByRole('button', { name: 'Settings', exact: true }).click();
    await panel.getByRole('button', { name: /^LOOK/ }).click();
    await panel.getByRole('button', { name: /^SUMMARIES/ }).click();
    await panel.getByRole('combobox', { name: 'AGENT · MODEL' }).selectOption({ label: 'Other…' });
    await expect(panel.getByRole('textbox', { name: 'MODEL NAME' })).toBeFocused();
    await toTop(p);
  },
  // STARTED BY PROGRAMS open: a quiet switch for each program origin the fixture has, with its counts
  'settings-quiet': async (p) => {
    const panel = p.getByRole('complementary', { name: 'Settings' });
    await p.getByRole('button', { name: 'Settings', exact: true }).click();
    await panel.getByRole('button', { name: /^LOOK/ }).click();
    await panel.getByRole('button', { name: /^STARTED BY PROGRAMS/ }).click();
    await expect(panel.getByRole('group', { name: 'Quiet Headless' })).toBeVisible();
    await toTop(p);
  },
  // HOURS and AGENTS open: the steering clock and the agents shown, with where to change them
  'settings-file': async (p) => {
    const panel = p.getByRole('complementary', { name: 'Settings' });
    await p.getByRole('button', { name: 'Settings', exact: true }).click();
    await panel.getByRole('button', { name: /^LOOK/ }).click();
    await panel.getByRole('button', { name: /^HOURS/ }).click();
    await panel.getByRole('button', { name: /^AGENTS/ }).click();
    await expect(panel.locator('.srow', { hasText: 'FOLLOWED' })).toBeVisible();
    // the heading before HOURS at the top, so HOURS and AGENTS are whole on screen
    await panel.getByRole('button', { name: /^REMINDERS/ }).evaluate((b) => b.scrollIntoView({ block: 'start' }));
  },
  hours: async (p) => {
    await p.route('**/api/clock*', (r) => r.fulfill({ contentType: 'application/json', body: JSON.stringify(demoClock(4)) }));
    await p.getByRole('button', { name: 'HOURS', exact: true }).click();
    await expect(p.locator('.hours .cdiagram')).toBeVisible();
  },
  usage: async (p) => {
    await p.getByRole('button', { name: 'USAGE' }).click();
    await expect(p.getByRole('heading', { name: /LAST 4 WEEKS/ })).toBeVisible();
  },
  // the TOOLS view, answered from the face's sample: CARRIED at the top
  tools: async (p) => {
    await p.route('**/api/tools*', (r) => r.fulfill({ contentType: 'application/json', body: JSON.stringify(demoTools(7)) }));
    await p.getByRole('button', { name: 'USAGE' }).click();
    await p.getByRole('complementary', { name: 'Usage' }).getByRole('button', { name: 'TOOLS' }).click();
    await expect(p.getByRole('heading', { name: /^CARRIED/ })).toBeVisible();
  },
  // the memory row of CARRIED opened: what eye found in the memory, and where its tidy stands (the fixture home's memory)
  'tools-memory': async (p) => {
    await VIEWS.tools!(p);
    const panel = p.getByRole('complementary', { name: 'Usage' });
    await panel.getByRole('button', { name: 'memory index' }).click();
    await expect(panel.getByText('A tidy has a result to review.')).toBeVisible();
    // the row in the middle, clear of the header's masked chip, so its whole note is in the shot
    await panel.getByRole('button', { name: 'memory index' }).evaluate((b) => b.scrollIntoView({ block: 'center' }));
  },
  // the same view scrolled to CALLS, with the Slack server opened
  'tools-calls': async (p) => {
    await VIEWS.tools!(p);
    const panel = p.getByRole('complementary', { name: 'Usage' });
    await panel.locator('.tvagent').first().getByRole('button', { name: /Slack/ }).click();
    await panel.getByRole('heading', { name: /^CALLS/ }).evaluate((h) => h.scrollIntoView({ block: 'start' }));
  },
};

// The page is made at its width and scheme (not resized afterwards), so nothing re-lays out under
// the screenshot.
for (const scheme of SCHEMES) {
  for (const width of WIDTHS) {
    test.describe(`${scheme} ${width}`, () => {
      test.use({ colorScheme: scheme, viewport: { width, height: 900 } });
      for (const [name, open] of Object.entries(VIEWS)) {
        test(name, async ({ board }) => {
          await open(board);
          await settled(board);
          await board.evaluate(() => document.fonts.ready);
          await board.evaluate(() => new Promise<void>((done) => requestAnimationFrame(() => requestAnimationFrame(() => done()))));
          // the pointer rests in a corner, away from any hover state
          await board.mouse.move(width - 5, 895);
          // the connection chip and the header eye follow the live connection and the pointer
          await expect(board).toHaveScreenshot(`${name}-${scheme}-${width}.png`, {
            mask: [board.locator('.brand'), board.locator('.conn')],
          });
        });
      }
    });
  }
}

// The charts on a phone: 360 wide, where the drawings switch to their narrow layout so every word stays readable.
for (const scheme of SCHEMES) {
  test.describe(`${scheme} 360`, () => {
    test.use({ colorScheme: scheme, viewport: { width: 360, height: 800 } });
    for (const name of ['hours', 'usage', 'tools', 'tools-calls', 'settings', 'settings-model', 'settings-quiet']) {
      test(name, async ({ board }) => {
        await VIEWS[name]!(board);
        await settled(board);
        await board.evaluate(() => document.fonts.ready);
        await board.evaluate(() => new Promise<void>((done) => requestAnimationFrame(() => requestAnimationFrame(() => done()))));
        await board.mouse.move(355, 795);
        await expect(board).toHaveScreenshot(`${name}-${scheme}-360.png`, { mask: [board.locator('.brand'), board.locator('.conn')] });
      });
    }
  });
}

// The DECISIONS view as it opens (the DECIDED tab, grouped by project, the longest project name among them): light, at 1440 and on
// a phone. Both looks are the project's; the flows in decisions.spec.ts, floor.spec.ts and overflow.spec.ts hold the rest, dark included.
for (const width of [1440, 360]) {
  test.describe(`decisions light ${width}`, () => {
    test.use({ colorScheme: 'light', viewport: { width, height: width === 360 ? 800 : 900 } });
    test('the DECIDED tab', async ({ board }) => {
      await board.getByRole('button', { name: 'DECISIONS', exact: true }).click();
      await expect(board.locator('.decisions .dlog').first()).toBeVisible();
      await settled(board);
      await board.evaluate(() => document.fonts.ready);
      await board.evaluate(() => new Promise<void>((done) => requestAnimationFrame(() => requestAnimationFrame(() => done()))));
      await board.mouse.move(width - 5, width === 360 ? 795 : 895);
      await expect(board).toHaveScreenshot(`decisions-light-${width}.png`, { mask: [board.locator('.brand'), board.locator('.conn')] });
    });
  });
}

// The card's frame holds whatever a card carries: the worst-case card (Needs you, a reminder, a night run,
// leftovers and Remote Control, an app origin, a long project name and a long title) at three widths, light
// and dark. A new state becomes a mark on the top edge or goes to the panel, never a new row or chip; if a
// change breaks that, these screenshots show it.
for (const scheme of SCHEMES) {
  test.describe(`worst-case card ${scheme}`, () => {
    test.use({ colorScheme: scheme, viewport: { width: 1440, height: 900 } });
    for (const w of [260, 310, 360]) {
      test(`${w} px`, async ({ board }) => {
        const c = card(board, /Rework the customer billing reconciliation/);
        await expect(c).toBeVisible();
        await c.evaluate((el, px) => { (el as HTMLElement).style.width = `${px}px`; }, w);
        await board.evaluate(() => document.fonts.ready);
        await board.evaluate(() => new Promise<void>((done) => requestAnimationFrame(() => requestAnimationFrame(() => done()))));
        await board.mouse.move(1435, 895);
        await expect(c).toHaveScreenshot(`worst-card-${scheme}-${w}.png`);
      });
    }
  });
}

// The clock's hint: the mark on HOURS in the header (the card's own mark shows only with its panel open, which
// covers the header, so hours.spec checks that one), the menu with Continue tonight first, and HOURS opening with
// the hint on top. Light; 1440 wide and 1280, where both looks are still on one row, so the header must hold
// the same row with the mark as without it.
const HINT = { text: 'Evening: your corrections usually run 1.8x now.', offer: true };
for (const width of [1440, 1280]) {
  test.describe(`the clock hint light ${width}`, () => {
    test.use({ colorScheme: 'light', viewport: { width, height: 900 } });
    for (const view of ['board', 'menu', 'hours'] as const) {
      if (view === 'hours' && width !== 1440) continue;
      test(view, async ({ board }) => {
        const c = hintClock();
        await board.route('**/api/clock*', (r) => r.fulfill({ contentType: 'application/json', body: JSON.stringify({ ...c, now: { ...c.now, hint: HINT } }) }));
        await board.reload();
        await expect(board.locator('.hd .hmark')).toBeVisible();
        await expect(board.getByRole('button', { name: 'Settings', exact: true })).toBeInViewport({ ratio: 1 });
        await expect(board.getByRole('button', { name: '+ IDEA' })).toBeInViewport({ ratio: 1 });
        if (view === 'menu') {
          await card(board, /Fix stale tokens/).click({ button: 'right' });
          await expect(board.getByRole('menu')).toBeVisible();
        }
        if (view === 'hours') {
          await board.getByRole('button', { name: `HOURS: ${HINT.text}`, exact: true }).click();
          await expect(board.locator('.hours .hhint')).toHaveText(HINT.text);
          await expect(board.locator('.hours .cdiagram')).toBeVisible();
        }
        await settled(board);
        await board.evaluate(() => document.fonts.ready);
        await board.evaluate(() => new Promise<void>((done) => requestAnimationFrame(() => requestAnimationFrame(() => done()))));
        await board.mouse.move(width - 5, 895);
        // the panel covers the connection state, and a mask would draw over the hint it opens with
        const mask = view === 'hours' ? [board.locator('.brand')] : [board.locator('.brand'), board.locator('.conn')];
        await expect(board).toHaveScreenshot(`hint-${view}-light-${width}.png`, { mask });
      });
    }
  });
}
