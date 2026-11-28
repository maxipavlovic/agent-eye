// The USAGE panel and its daily cost chart.
import { expect, test } from '../support';

test.describe('usage', () => {
  test('the panel has the totals, the rows and the plan limits', async ({ board }) => {
    await board.getByRole('button', { name: 'USAGE' }).click();
    const panel = board.getByRole('complementary', { name: 'Usage' });
    await expect(panel.getByRole('heading', { name: /THIS WEEK BY PROJECT/ })).toBeVisible();
    for (const t of ['BY AGENT', 'TOP 10 SESSIONS', 'LAST 4 WEEKS', 'PLAN LIMITS']) await expect(panel.getByRole('heading', { name: new RegExp(t) })).toBeVisible();
    await expect(panel).toContainText('$');
    await expect(panel).toContainText('payments-api');
    await panel.getByRole('button', { name: /month/i }).click();
    await expect(panel.getByRole('heading', { name: /THIS MONTH BY PROJECT/ })).toBeVisible();
    await board.keyboard.press('Escape');
    await expect(panel).toHaveCount(0);
  });
});

test.describe('usage chart', () => {
  test('draws the daily cost, splits by model and has a table twin', async ({ board }) => {
    await board.getByRole('button', { name: 'USAGE' }).click();
    const panel = board.getByRole('complementary', { name: 'Usage' });
    await expect(panel.getByRole('heading', { name: /DAILY COST/ })).toBeVisible();
    await panel.getByRole('button', { name: 'BY MODEL' }).click();
    await expect(panel.getByRole('button', { name: 'BY MODEL' })).toHaveAttribute('aria-pressed', 'true');
    await panel.getByRole('button', { name: 'TABLE' }).first().click();
    await expect(panel.locator('.ctable').first()).toBeVisible();
  });
});
