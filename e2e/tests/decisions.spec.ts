// The DECISIONS view: what was decided and what is still open, across every project, from the real route on the fixture
// home (decisions in five projects, one with a very long name). The view and `eye decisions` are one log, so the flows check
// the route against the command, then the tabs, the search, an item that opens its session, and the header it opens from.
import type { Page } from '@playwright/test';
import { escMeets, expect, settled, sid, test } from '../support';

const openView = async (board: Page) => {
  await board.getByRole('button', { name: 'DECISIONS', exact: true }).click();
  const panel = board.getByRole('complementary', { name: 'Decisions' });
  await expect(panel.locator('.dlog').first()).toBeVisible();
  return panel;
};

const tab = (panel: ReturnType<Page['locator']>, name: 'DECIDED' | 'STILL OPEN') => panel.getByRole('tab', { name: new RegExp(`^${name}`) });

test.describe('decisions', () => {
  test('the route is the log `eye decisions --everywhere --json` prints, and needs the token', async ({ eye }) => {
    const route = await eye.api('/api/decisions?limit=5000');
    const command = JSON.parse(eye.cli('decisions', '--everywhere', '--limit', '5000', '--json'));
    expect(route).toEqual(command);
    expect(route.header).toBe('all projects · 14 decisions, 5 open questions');
    expect(new Set(route.items.map((i: { session: { project: string } }) => i.session.project))).toEqual(new Set(['web-shop', 'payments-api', 'infra', 'ops-notes', 'customer-billing-reconciliation-service-monorepo']));
    const bare = await fetch(`${eye.base}/api/decisions`);
    expect(bare.status).toBe(401);
  });

  test('the tabs count what the server counted; DECIDED lists the projects newest first, each item with its day, status, words and session', async ({ board }) => {
    const panel = await openView(board);
    await expect(tab(panel, 'DECIDED')).toHaveText(/DECIDED\s*14/);
    await expect(tab(panel, 'STILL OPEN')).toHaveText(/STILL OPEN\s*5/);
    await expect(tab(panel, 'DECIDED')).toHaveAttribute('aria-selected', 'true');
    // the project with the newest item is first; a group's number is all of its items
    const groups = await panel.locator('.sec h4').evaluateAll((hs) => hs.map((h) => [h.firstChild!.textContent, h.querySelector('b')!.textContent]));
    expect(groups).toEqual([['web-shop', '2'], ['payments-api', '7'], ['infra', '2'], ['ops-notes', '2'], ['customer-billing-reconciliation-service-monorepo', '1']]);
    const first = panel.locator('.dlog > li').first();
    await expect(first.locator('time')).toHaveText('19 Nov');
    await expect(first.locator('.dstat')).toHaveText('accepted');
    await expect(first.locator('.dtext')).toHaveText('Freeze the clock in the checkout fixture');
    await expect(first.locator('.dquote')).toHaveText('freeze the clock');
    await expect(first.locator('.dsess')).toHaveText('Fix the flaky checkout test');
    // a pick is the answer you gave, and a rejected decision says so
    const pick = panel.locator('.dlog > li.picked', { hasText: 'Which backoff' });
    await expect(pick.locator('.dstat')).toHaveText('picked');
    await expect(pick.locator('.dans')).toHaveText('Exponential, capped at 1 hour');
    await expect(panel.locator('.dlog > li.rejected .dstat').first()).toHaveText('rejected');
  });

  test('STILL OPEN says "open as of <day>" and that a later session may have settled it', async ({ board }) => {
    const panel = await openView(board);
    await tab(panel, 'STILL OPEN').click();
    await expect(tab(panel, 'STILL OPEN')).toHaveAttribute('aria-selected', 'true');
    await expect(panel.locator('.dlog > li')).toHaveCount(5);
    await expect(panel.locator('.dlog .dstat')).toHaveText(['open as of 20 Nov', 'open as of 20 Nov', 'open as of 20 Nov', 'open as of 19 Nov', 'open as of 19 Nov']);
    await expect(panel.locator('.dnote')).toContainText('a later session may have settled them');
    await expect(panel.locator('.dlog time')).toHaveCount(0);
  });

  test('a search narrows both tabs with the server\'s counts, marks the words, and leaves the board\'s own search alone', async ({ board }) => {
    const panel = await openView(board);
    const asked: string[] = [];
    board.on('request', (r) => { if (new URL(r.url()).pathname === '/api/decisions') asked.push(new URL(r.url()).search); });
    await panel.getByRole('searchbox', { name: 'Search the decisions' }).fill('clock');
    await expect(tab(panel, 'DECIDED')).toHaveText(/DECIDED\s*1$/);
    await expect(tab(panel, 'STILL OPEN')).toHaveText(/STILL OPEN\s*1$/);
    await expect(panel.locator('.umeta')).toHaveText('matching "clock" · 1 decision, 1 open question');
    await expect(panel.locator('.dlog mark').first()).toHaveText('clock');
    expect(asked).toEqual(['?q=clock&limit=5000']);
    // the main search field still finds sessions, and was never typed in
    await expect(board.locator('#q')).toHaveValue('');
    await panel.getByRole('searchbox').fill('zzzzzz');
    await expect(panel.locator('.uempty')).toHaveText('Nothing matches those words in this tab.');
    await panel.getByRole('searchbox').fill('');
    await expect(tab(panel, 'DECIDED')).toHaveText(/DECIDED\s*14/);
  });

  test('an item opens its session\'s panel and the view closes', async ({ board }) => {
    const panel = await openView(board);
    await panel.locator('.dlog > li', { hasText: 'Share one dead-letter queue' }).click();
    await expect(panel).toHaveCount(0);
    const detail = board.getByRole('complementary', { name: 'Session detail' });
    await expect(detail.getByRole('heading', { level: 2, name: /Write the Terraform module for queues/ })).toBeVisible();
    // the panel of that session lists the same decision
    await detail.getByRole('button', { name: /^DECIDED/ }).click();
    await expect(detail).toContainText('Share one dead-letter queue');
  });

  test('the session button opens it from the keyboard, and Esc closes the view', async ({ board }) => {
    const panel = await openView(board);
    await panel.locator('.dsess', { hasText: 'Draft the Q4 incident review' }).first().focus();
    await board.keyboard.press('Enter');
    await expect(board.getByRole('complementary', { name: 'Session detail' }).getByRole('heading', { level: 2, name: /Draft the Q4 incident review/ })).toBeVisible();
    await board.keyboard.press('Escape');
    await expect(board.getByRole('complementary', { name: 'Session detail' })).toHaveCount(0);
    await board.getByRole('button', { name: 'DECISIONS', exact: true }).click();
    await expect(board.getByRole('complementary', { name: 'Decisions' })).toBeVisible();
    await board.keyboard.press('Escape');
    await expect(board.getByRole('complementary', { name: 'Decisions' })).toHaveCount(0);
  });

  test('a hidden session\'s items leave the view, and an older engine\'s missing route says so', async ({ board, eye }) => {
    await eye.api(`/api/cards/${sid(8)}/hidden`, { hidden: true });
    await board.reload();
    const panel = await openView(board);
    await expect(tab(panel, 'DECIDED')).toHaveText(/DECIDED\s*13/);
    await board.keyboard.press('Escape');
    await board.route('**/api/decisions*', (r) => r.fulfill({ status: 404, contentType: 'application/json', body: '{"error":"no"}' }));
    await board.getByRole('button', { name: 'DECISIONS', exact: true }).click();
    await expect(board.getByRole('complementary', { name: 'Decisions' })).toContainText('This engine cannot list decisions.');
  });
});

// The Loading line, a refused search's reason and the empty line are set like USAGE's (17 px, 1.5 line, 66 characters wide, 18 px
// above), in both looks: each look's sheet names `.decisions` beside `.usage` for them.
test.describe('the lines of the DECISIONS view that say a state', () => {
  const look = (line: ReturnType<Page['locator']>) => line.evaluate((el) => {
    const c = getComputedStyle(el);
    return { size: c.fontSize, line: c.lineHeight, width: c.maxWidth, above: c.marginTop, face: c.fontFamily };
  });
  const slow = (board: Page, glob: string) => board.route(glob, async (r) => { await new Promise((ok) => setTimeout(ok, 1500)); await r.continue(); });

  test('are styled like the ones in USAGE', async ({ board }) => {
    await slow(board, '**/api/usage*');
    await board.getByRole('button', { name: 'USAGE' }).click();
    const usage = board.getByRole('complementary', { name: 'Usage' });
    const want = await look(usage.locator('.state'));
    expect(want.size).toBe('17px');
    await board.keyboard.press('Escape');
    await expect(usage).toHaveCount(0);
    // Loading
    await slow(board, '**/api/decisions*');
    await board.getByRole('button', { name: 'DECISIONS', exact: true }).click();
    const view = board.getByRole('complementary', { name: 'Decisions' });
    await expect(view.locator('.state')).toContainText('Loading');
    expect(await look(view.locator('.state'))).toEqual(want);
    // a search that finds nothing
    await expect(view.locator('.dlog').first()).toBeVisible();
    await view.getByRole('searchbox').fill('zzzzzz');
    await expect(view.locator('.uempty')).toBeVisible();
    expect(await look(view.locator('.uempty'))).toEqual(want);
    // a search the engine refuses: its reason, in the same line
    await view.getByRole('searchbox').fill('..');
    await expect(view.locator('.state')).toContainText('nothing to search for');
    expect(await look(view.locator('.state'))).toEqual(want);
  });
});

// The ESC button stays at the panel's top right while the panel scrolls: scrolled from top to bottom, on either tab, it never
// meets a control, a row or a line of text, at 360 px (the whole screen), 901 px (the first width with a side panel) and 1440 px.
for (const width of [360, 901, 1440]) {
  test.describe(`the ESC button on the DECISIONS view at ${width}`, () => {
    test.use({ viewport: { width, height: 700 } });

    test('never covers anything, on DECIDED and on STILL OPEN', async ({ board }) => {
      const panel = await openView(board);
      expect(await escMeets(board, '.page.decisions', { text: true })).toEqual([]);
      await tab(panel, 'STILL OPEN').click();
      await expect(panel.locator('.dlog .dstat').first()).toContainText('open as of');
      expect(await escMeets(board, '.page.decisions', { text: true })).toEqual([]);
      await board.keyboard.press('Escape');
      await expect(panel).toHaveCount(0);
    });
  });
}

// The header is never more than its designed rows, DECISIONS in it, with and without the Tonight chip (the chip is the widest thing in
// the row, which needs about 1260 px). Under 1280 px, in both looks, the search has a row of its own and holds DECISIONS beside it, so
// `+ IDEA` stays on the first row with the other buttons; from 1280 up the header is one row. On a phone the buttons wrap as they
// always did, and DECISIONS is still on the search's row. Every box is inside the screen at every width.
const HEADER_WIDTHS = [360, 901, 1000, 1100, 1101, 1240, 1241, 1279, 1280, 1440];

/** The header's boxes by name, each with the row it is on (boxes whose middles are within 20 px share a row). */
const headerRows = (board: Page) => board.locator('.hd > *').evaluateAll((els) => {
  const boxes = els.filter((el) => (el as HTMLElement).offsetWidth > 0).map((el) => {
    const r = el.getBoundingClientRect();
    const name = el.classList.contains('search') ? 'search' : el.classList.contains('brand') ? 'brand' : (el.textContent || el.getAttribute('aria-label') || '').trim();
    return { name, mid: (r.top + r.bottom) / 2, left: r.left, right: r.right };
  });
  const centres: number[] = [];
  for (const b of [...boxes].sort((x, y) => x.mid - y.mid)) if (!centres.some((c) => Math.abs(c - b.mid) <= 20)) centres.push(b.mid);
  return boxes.map((b) => ({ ...b, row: centres.findIndex((c) => Math.abs(c - b.mid) <= 20), rows: centres.length }));
});

for (const chip of [true, false]) {
  test.describe(`the header ${chip ? 'with' : 'without'} the Tonight chip`, () => {
    test('keeps its rows, with DECISIONS on the search\'s row and every box inside the screen', async ({ board, eye, look }) => {
      if (!chip) {
        const night = await eye.api('/api/night');
        await board.route('**/api/night', (r) => r.fulfill({ contentType: 'application/json', body: JSON.stringify({ ...night, planned: 0, open: [] }) }));
        await board.reload();
      }
      const split = (w: number) => w < 1280;
      for (const width of HEADER_WIDTHS) {
        await board.setViewportSize({ width, height: 900 });
        await settled(board);
        const boxes = await headerRows(board);
        const at = (name: string) => boxes.find((b) => b.name === name || (name === 'chip' && /^Tonight/.test(b.name)));
        const where = `${look} at ${width}${chip ? '' : ' without the chip'}`;
        expect.soft(!!at('chip'), `${where}: the chip`).toBe(chip);
        for (const b of boxes) {
          expect.soft(b.left, `${where}: ${b.name} left`).toBeGreaterThanOrEqual(0);
          expect.soft(b.right, `${where}: ${b.name} right`).toBeLessThanOrEqual(width + 0.5);
        }
        expect.soft(await board.evaluate(() => document.documentElement.scrollWidth <= document.documentElement.clientWidth), `${where}: sideways scroll`).toBe(true);
        const [search, decisions, idea] = [at('search')!, at('DECISIONS')!, at('+ IDEA')!];
        if (split(width)) {
          expect.soft(decisions.row, `${where}: DECISIONS is on the search's row`).toBe(search.row);
          expect.soft(decisions.left, `${where}: DECISIONS follows the search`).toBeGreaterThan(search.left);
          // two rows from 901 px up: the buttons, then the search with DECISIONS
          if (width >= 901) {
            expect.soft(boxes[0]!.rows, `${where}: rows`).toBe(2);
            expect.soft(idea.row, `${where}: + IDEA is on the first row`).toBe(0);
            expect.soft(search.row, `${where}: the search is on the second`).toBe(1);
          }
        } else {
          expect.soft(boxes[0]!.rows, `${where}: one row`).toBe(1);
          expect.soft(decisions.row, `${where}: DECISIONS is on the buttons' row`).toBe(idea.row);
        }
      }
    });
  });
}
