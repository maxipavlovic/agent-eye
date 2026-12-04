// The board loads, and search finds sessions.
import { card, done, expect, lane, problems, settled, test } from '../support';

test.describe('board', () => {
  test('loads with every lane and no console problems', async ({ board }) => {
    for (const [name, n] of [['ideas', 3], ['running', 2], ['needs you', 5], ['waiting', 3], ['paused', 2]] as const) {
      await expect(lane(board, new RegExp(`^${name}`, 'i')).locator('[data-id]')).toHaveCount(n);
    }
    // Done starts folded to a rail that says how many it holds
    await expect(done(board)).toHaveAccessibleName('Done, 4 cards. Unfold');
    await expect(board.getByRole('button', { name: /Tonight: 2/ })).toBeVisible();
    await settled(board);
    expect(problems(board)).toEqual([]);
  });

  test('a page that stays busy fails with the requests still in flight, not with a bare timeout', async ({ board }) => {
    // a route that never answers keeps its request open for good
    await board.route('**/api/usage*', () => new Promise(() => {}));
    await board.getByRole('button', { name: 'USAGE' }).click();
    const failure = await settled(board, 1_500).then(() => '', (e: Error) => e.message);
    expect(failure).toMatch(/still busy after 1\.5 s/);
    expect(failure).toMatch(/In flight: GET \/api\/usage\?[^ ]* \(\d\.\d s\)/);
    // the finished ones are there with their times, and the event stream is not one of them
    expect(failure).toMatch(/Slowest finished of \d+: GET \/\S+ \(\d+ ms\)/);
    expect(failure).not.toContain('/api/events');
  });

  test('both agents, a remote session and the long project name show on their cards', async ({ board }) => {
    await expect(lane(board, /^running/i).getByText(/codex/i).first()).toBeVisible();
    // Remote Control is a mark on the card's top edge: its icon, its words in the title
    await expect(lane(board, /^waiting/i).getByTitle(/Remote Control is on/)).toBeVisible();
    await expect(lane(board, /^running/i)).toContainText('customer-billing');
  });
});

test.describe('search', () => {
  const box = (p: import('@playwright/test').Page) => p.getByPlaceholder('Search every session');

  test('words find the session, the best match first', async ({ board }) => {
    await box(board).fill('stale tokens');
    await expect(board.getByRole('heading', { name: /RESULTS?/ })).toBeVisible();
    await expect(board.locator('article[role=button]').first()).toContainText('Fix stale tokens in the account store');
  });

  test('a typo still finds it', async ({ board }) => {
    await box(board).fill('stael tokens');
    await expect(board.locator('article[role=button]').first()).toContainText('Fix stale tokens in the account store');
  });

  test('a pasted link finds the session that opened that pull request', async ({ board }) => {
    await box(board).fill('https://github.com/acme/payments-api/pull/412');
    await expect(board.locator('article[role=button]').first()).toContainText('Move invoices to the new queue');
  });

  test('Escape clears the search and the board comes back', async ({ board }) => {
    await box(board).fill('stale tokens');
    await expect(board.locator('article[role=button]').first()).toBeVisible();
    await board.keyboard.press('Escape');
    await expect(lane(board, /^running/i)).toBeVisible();
  });
});
