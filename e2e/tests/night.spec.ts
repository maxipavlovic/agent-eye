// The Tonight list.
import { expect, test } from '../support';

test.describe('night', () => {
  test('the Tonight chip opens the list with the planned and the finished runs', async ({ board, eye }) => {
    await board.getByRole('button', { name: /Tonight: 2/ }).click();
    const panel = board.getByRole('complementary', { name: 'Tonight' });
    await expect(panel.getByRole('heading', { name: /PLANNED AND RUNNING/ })).toBeVisible();
    await expect(panel.getByRole('button', { name: 'NIGHT SHIFT OFF' })).toBeVisible();
    for (const t of ['Planned', 'Running', 'Done', 'Failed', 'Skipped']) await expect(panel.getByText(new RegExp(`^${t}`)).first()).toBeVisible();
    // cancelling a planned run removes it; nothing ever starts because night is off
    await panel.getByRole('button', { name: 'CANCEL RUN' }).first().click();
    await expect.poll(async () => (await eye.api('/api/night')).planned).toBe(1);
    expect((await eye.api('/api/night')).enabled).toBe(false);
  });
});
