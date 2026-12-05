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
    await expect(pick.locator('.dpick')).toHaveText('Exponential, capped at 1 hour');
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

// The header holds every button, DECISIONS among them, inside the screen: on a phone, where it wraps, and at 1440 px.
for (const width of [360, 1440]) {
  test.describe(`the header at ${width}`, () => {
    test.use({ viewport: { width, height: 800 } });

    test('has DECISIONS and every other button inside the screen', async ({ board }) => {
      await settled(board);
      const button = board.getByRole('button', { name: 'DECISIONS', exact: true });
      await expect(button).toBeVisible();
      await expect(button).toBeInViewport({ ratio: 1 });
      const out = await board.locator('.hd button').evaluateAll((els) => els.flatMap((el) => {
        const r = el.getBoundingClientRect();
        return r.width > 0 && (r.left < 0 || r.right > window.innerWidth) ? [`${el.textContent || el.getAttribute('aria-label')} ${Math.round(r.left)}-${Math.round(r.right)}`] : [];
      }));
      expect(out).toEqual([]);
      expect(await board.evaluate(() => document.documentElement.scrollWidth <= document.documentElement.clientWidth)).toBe(true);
    });
  });
}
