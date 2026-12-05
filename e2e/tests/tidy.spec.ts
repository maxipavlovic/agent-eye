// Tidy memory tonight: a night run proposed a tidier copy of the fixture's memory; the board shows what it did in
// counts and names, shows the diff only when asked, and applies it (after a backup) or puts it back only when told.
import { existsSync, readdirSync, readFileSync } from 'node:fs';
import { join } from 'node:path';
import { demoTools } from '../../face/src/data/toolsSample';
import { answerTools, card, done, expect, test } from '../support';

const TITLE = /Summarise the audit log export/;

test.describe('tidy memory', () => {
  const memory = (dir: string) => readFileSync(join(dir, 'memory/MEMORY.md'), 'utf8');

  /** Opens the card of the tidy and its NIGHT RUN section. */
  async function review(board: import('@playwright/test').Page) {
    // the tidy's card is in Done, which starts folded
    await done(board).click();
    await card(board, TITLE).click();
    await expect(board.getByRole('heading', { level: 2, name: TITLE })).toBeVisible();
    await board.getByRole('button', { name: 'REVIEW', exact: true }).click();
    await expect(board.getByRole('button', { name: 'APPLY' })).toBeVisible();
  }

  test('the report is counts and names; the diff, which holds memory text, comes only when asked', async ({ board, eye }) => {
    await review(board);
    const lines = board.locator('.nreport.tidy li');
    await expect(lines.first()).toContainText(/^Index: \d+ → \d+ lines/);
    await expect(lines.filter({ hasText: 'Checked against your folder' })).toHaveCount(1);
    // a worktree run can be resumed in its worktree; a tidy has none, and its section says what it has instead
    await expect(board.locator('#night-run').getByRole('button', { name: 'RESUME' })).toHaveCount(0);
    await expect(board.locator('#night-run').getByRole('button', { name: 'APPLY' })).toBeVisible();
    // nothing on the card or in the API holds memory text, and none shows the memory folder
    const night = JSON.stringify(await eye.api('/api/night'));
    expect(night).not.toContain('the ledger balances before month end');
    expect(night).not.toContain(join(eye.dir, 'memory'));
    await expect(board.getByText('the ledger balances before month end')).toHaveCount(0);
    await board.getByRole('button', { name: 'SHOW DIFF' }).click();
    await expect(board.getByLabel('Diff')).toContainText('--- MEMORY.md (changed)');
    await expect(board.getByLabel('Diff')).toContainText('the ledger balances before month end');
    await board.getByRole('button', { name: 'HIDE DIFF' }).click();
    await expect(board.getByLabel('Diff')).toHaveCount(0);
  });

  test('APPLY asks, backs the memory up, replaces it, and UNDO brings back the same bytes', async ({ board, eye }) => {
    const before = memory(eye.dir);
    await review(board);
    await board.getByRole('button', { name: 'APPLY' }).click();
    const ask = board.getByRole('alertdialog');
    await expect(ask).toContainText('Back up your memory');
    // asking changes nothing; CANCEL leaves it as it is
    await ask.getByRole('button', { name: 'CANCEL' }).click();
    expect(memory(eye.dir)).toBe(before);
    await board.getByRole('button', { name: 'APPLY' }).click();
    await ask.getByRole('button', { name: 'YES' }).click();
    await expect(board.getByRole('button', { name: 'UNDO' })).toBeVisible();
    await expect(board.locator('.nreport.tidy li').last()).toContainText('Your memory was backed up first');
    const after = memory(eye.dir);
    expect(after).not.toBe(before);
    expect(after.indexOf('## Where things are')).toBeLessThan(after.indexOf('## Projects'));
    // the backup holds the folder as it was, next to eye's own snapshots
    const backups = join(eye.dir, 'eye/backups/memory');
    const [name] = readdirSync(backups);
    expect(readFileSync(join(backups, name!, 'files/MEMORY.md'), 'utf8')).toBe(before);
    expect((await eye.api('/api/night')).recent.find((r: any) => r.kind === 'memory').tidy.state).toBe('applied');
    // UNDO
    await board.getByRole('button', { name: 'UNDO' }).click();
    await ask.getByRole('button', { name: 'YES' }).click();
    await expect(board.getByRole('button', { name: 'APPLY' })).toBeVisible();
    expect(memory(eye.dir)).toBe(before);
  });

  test('APPLY is refused, and says why, when the memory changed after the run started', async ({ board, eye }) => {
    const { writeFileSync } = await import('node:fs');
    await review(board);
    writeFileSync(join(eye.dir, 'memory/user-role.md'), 'written by a session in the night\n');
    const before = memory(eye.dir);
    await board.getByRole('button', { name: 'APPLY' }).click();
    await board.getByRole('alertdialog').getByRole('button', { name: 'YES' }).click();
    await expect(board.getByText(/changed after the run started/).first()).toBeVisible();
    expect(memory(eye.dir)).toBe(before);
    expect(existsSync(join(eye.dir, 'eye/backups/memory'))).toBe(false);
  });

  test('the Tonight list names the store, and TIDY MEMORY TONIGHT plans another tidy once the last one is applied', async ({ board, eye }) => {
    // the fixture's tidy waits for review: the list offers REVIEW, not a second plan
    await board.getByRole('button', { name: /Tonight: 2/ }).click();
    const panel = board.getByRole('complementary', { name: 'Tonight' });
    const row = panel.locator('.tidymem');
    await expect(row).toContainText('Claude · memory index (global)');
    await expect(row).toContainText('A tidy has a result to review.');
    await expect(row.getByRole('button', { name: 'TIDY MEMORY TONIGHT' })).toHaveCount(0);
    expect((await eye.api('/api/memory')).stores[0].tidy.state).toBe('proposed');
    // apply it (through the API, as the panel does), and the store can be planned again
    const run = (await eye.api('/api/night')).recent.find((r: any) => r.kind === 'memory');
    await eye.api(`/api/night/${run.id}/apply`, { confirm: true });
    await board.keyboard.press('Escape');
    await board.getByRole('button', { name: /Tonight: 2/ }).click();
    await row.getByRole('button', { name: 'TIDY MEMORY TONIGHT' }).click();
    await expect(row).toContainText('A tidy is planned for the night of');
    await expect(row.getByRole('button', { name: 'CANCEL RUN' })).toBeVisible();
    const night = await eye.api('/api/night');
    expect(night.planned).toBe(3);
    expect(night.open.find((r: any) => r.kind === 'memory').prompt).toBe('Tidy memory: Claude · memory index (global)');
    // nothing starts: the night shift is off
    expect(night.enabled).toBe(false);
  });

  test('the memory row of CARRIED opens its detail, with what eye found and TIDY MEMORY TONIGHT', async ({ board, eye }) => {
    // the carried list is the face's sample (the fixture home has no configs for it); the memory detail is the engine's
    await answerTools(board, demoTools(7));
    await board.getByRole('button', { name: 'USAGE' }).click();
    const panel = board.getByRole('complementary', { name: 'Usage' });
    await panel.getByRole('button', { name: 'TOOLS' }).click();
    await expect(panel.getByRole('heading', { name: /^CARRIED/ })).toBeVisible();
    // only the memory row opens
    await expect(panel.locator('.tvtab .tvc:not(.head) button')).toHaveCount(1);
    await panel.getByRole('button', { name: 'memory index' }).click();
    const detail = panel.locator('.tvdetail');
    await expect(detail.getByLabel('What eye found in this memory')).toContainText('MEMORY.md loads');
    await expect(detail).toContainText('A tidy has a result to review.');
    await expect(detail.getByRole('button', { name: 'TIDY MEMORY TONIGHT' })).toHaveCount(0);
    // the fixture's tidy is applied, so the store can be planned again from here
    const run = (await eye.api('/api/night')).recent.find((r: any) => r.kind === 'memory');
    await eye.api(`/api/night/${run.id}/apply`, { confirm: true });
    await panel.getByRole('button', { name: 'memory index' }).click();
    await panel.getByRole('button', { name: 'memory index' }).click();
    await detail.getByRole('button', { name: 'TIDY MEMORY TONIGHT' }).click();
    await expect(detail).toContainText('A tidy is planned for the night of');
    const night = await eye.api('/api/night');
    expect(night.open.filter((r: any) => r.kind === 'memory')).toHaveLength(1);
    expect(night.enabled).toBe(false);
    await panel.getByRole('button', { name: 'memory index' }).click();
    await expect(detail).toHaveCount(0);
  });
});
