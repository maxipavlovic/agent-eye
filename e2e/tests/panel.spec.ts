// What a card opens and offers: the panel, the right-click menu, reminders, ideas, leftovers and the export.
import { spawn } from 'node:child_process';
import { card, done, expect, lane, sid, test } from '../support';

test.describe('panel', () => {
  test('a card opens its panel with the sections that belong to it', async ({ board }) => {
    await card(board, /Fix stale tokens/).click();
    await expect(board.getByRole('heading', { level: 2, name: 'Fix stale tokens in the account store' })).toBeVisible();
    await expect(board.getByRole('button', { name: 'Close (Esc)' })).toBeVisible();
    for (const t of ['LEFTOVERS', 'REMINDER']) await expect(board.getByRole('heading', { name: new RegExp(t) })).toBeVisible();
    await expect(board.getByRole('button', { name: 'MORE ▾' })).toBeVisible();
    await board.keyboard.press('Escape');
    await expect(board.getByRole('button', { name: 'Close (Esc)' })).toHaveCount(0);
  });

  test('ASKED & ANSWERED lists what the agent asked, newest first, with your picks and notes', async ({ board }) => {
    await card(board, /Retry failed webhook/).click();
    const sec = board.locator('#asked');
    const head = sec.getByRole('button', { name: /^ASKED & ANSWERED/ });
    // folded to one line with the number of questions
    await expect(head).toContainText('4');
    await expect(sec.locator('.dasked')).toHaveCount(0);
    await head.click();
    const rows = sec.locator('.dasked li');
    await expect(rows).toHaveCount(4);
    const said: Array<[question: string, pick: string, note: string | null, date: string]> = [
      ['How many retries before giving up?', 'no answer yet', null, '20 Nov'],
      ['Tell the customer after the last retry?', 'turned down', 'ask support first', '18 Nov'],
      ['Keep failed deliveries for the audit trail?', 'Yes, 30 days', 'support asks for them', '17 Nov'],
      ['Which backoff should webhook retries use?', 'Exponential, capped at 1 hour', null, '17 Nov'],
    ];
    for (const [i, [question, pick, note, date]] of said.entries()) {
      const row = rows.nth(i);
      await expect(row.locator('b')).toHaveText(question);
      await expect(row.locator('.qpick')).toHaveText(pick);
      await expect(row.locator('.qnote')).toHaveCount(note ? 1 : 0);
      if (note) await expect(row.locator('.qnote')).toHaveText(note);
      await expect(row.locator('time')).toHaveText(date);
    }
  });

  test('DECIDED and STILL OPEN list what the nightly pass found, newest first, with your words under each, and Needs you says why', async ({ board, eye }) => {
    await card(board, /Retry failed webhook/).click();
    // the open questions are part of why the card is in Needs you, said under its next step
    // the question the agent asked and nobody answered is in ASKED & ANSWERED: the pass's copy of it is not listed or counted again
    await expect(board.locator('.page .qopen')).toHaveText('1 question still open');
    const decided = board.locator('#decided');
    const head = decided.getByRole('button', { name: /^DECIDED/ });
    await expect(head).toContainText('4');
    await expect(decided.locator('.dfound')).toHaveCount(0);
    await head.click();
    const said: Array<[title: string, status: string | null, quote: string]> = [
      ['Retry on every 4xx response', 'rejected', 'no, only 408 and 429'],
      ['Page the on-call after the last retry', 'deferred', 'later, once the dashboard exists'],
      ['Keep failed deliveries for 30 days', null, 'yes, 30 days is fine for the audit trail'],
      ['Retry with exponential backoff, capped at one hour', null, 'exponential, capped at an hour'],
    ];
    const rows = decided.locator('.dfound li');
    await expect(rows).toHaveCount(4);
    for (const [i, [title, status, quote]] of said.entries()) {
      await expect(rows.nth(i).locator('b')).toContainText(title);
      await expect(rows.nth(i).locator('.dstat')).toHaveCount(status ? 1 : 0);
      if (status) await expect(rows.nth(i).locator('.dstat')).toHaveText(status);
      await expect(rows.nth(i).locator('.dquote')).toHaveText(quote);
    }
    const open = board.locator('#stillopen');
    await expect(open.getByRole('button', { name: /^STILL OPEN/ })).toContainText('1');
    await open.getByRole('button', { name: /^STILL OPEN/ }).click();
    await expect(open.locator('.dfound li b')).toHaveText(['Who owns the dead-letter table?']);
    await expect(open.locator('.dnote')).toContainText('Open as of the date shown');
    // an earlier state of a reversed decision and a settled question are kept and shown nowhere, and q1 is the
    // agent's own unanswered question, which the server sends once, as the asked one
    const detail = await eye.api(`/api/cards/${sid(3)}`);
    const found = detail.streams.filter((s: { kind: string }) => s.kind === 'decision' || s.kind === 'question');
    expect(found.map((s: { key: string }) => s.key).sort()).toEqual(['d1', 'd2', 'd3', 'd4', 'q2', 'q3']);
    expect(detail.streams.filter((s: { title: string }) => s.title === 'How many retries before giving up?')).toHaveLength(1);
    expect(detail.open_questions).toEqual({ count: 1, text: '1 question still open' });
    // and nothing of it is on the board's card
    await board.keyboard.press('Escape');
    await expect(card(board, /Retry failed webhook/)).not.toContainText('still open');
  });

  test('D moves the open session to Done', async ({ board, eye }) => {
    await card(board, /Retry failed webhook/).click();
    await expect(board.getByRole('heading', { level: 2, name: /Retry failed webhook/ })).toBeVisible();
    await board.keyboard.press('d');
    await expect(done(board)).toHaveAccessibleName('Done, 5 cards. Unfold');
    await expect.poll(async () => (await eye.api(`/api/cards/${sid(3)}`)).column).toBe('done');
  });

  test('? lists the keys, T opens CONTINUE TONIGHT and N still moves to Needs you', async ({ board, eye }) => {
    await card(board, /Fix stale tokens/).click();
    await expect(board.getByRole('heading', { level: 2, name: /Fix stale tokens/ })).toBeVisible();
    await board.keyboard.press('?');
    const keys = board.getByRole('dialog', { name: 'Keyboard shortcuts' });
    await expect(keys).toBeVisible();
    for (const k of ['N', 'T', 'X', 'R']) await expect(keys.getByText(k, { exact: true })).toBeVisible();
    await board.keyboard.press('Escape');
    await expect(keys).toHaveCount(0);
    await board.keyboard.press('t');
    await expect(board.getByRole('form', { name: 'Continue tonight' })).toBeVisible();
    await board.getByRole('form', { name: 'Continue tonight' }).getByRole('textbox').first().blur();
    await board.keyboard.press('n');
    await expect.poll(async () => (await eye.api(`/api/cards/${sid(4)}`)).column).toBe('needs_you');
  });
});

test.describe('menu', () => {
  test('right-click lists the actions of a session and Mark done moves it', async ({ board }) => {
    await card(board, /Fix the flaky checkout/).click({ button: 'right' });
    const menu = board.getByRole('menu', { name: /Actions for Fix the flaky checkout/ });
    for (const t of ['MARK DONE', 'OPEN DETAILS', 'HIDE (USELESS)', 'NEEDS YOU', 'WAITING', 'TOMORROW 9:00', 'PICK A DATE…'])
      await expect(menu.getByRole('menuitem', { name: t })).toBeVisible();
    await menu.getByRole('menuitem', { name: 'MARK DONE' }).click();
    await expect(done(board)).toHaveAccessibleName('Done, 5 cards. Unfold');
    await done(board).click();
    await expect(lane(board, /^done/i).getByRole('button', { name: /Fix the flaky checkout/ })).toBeVisible();
  });

  test('an idea card has its own menu', async ({ board }) => {
    await card(board, /Write a changelog generator/).click({ button: 'right' });
    const menu = board.getByRole('menu', { name: /Actions for Write a changelog/ });
    for (const t of ['EDIT', 'OPEN DETAILS']) await expect(menu.getByRole('menuitem', { name: t })).toBeVisible();
  });

  test('CONTINUE TONIGHT… in a session menu opens the form with its prompt focused', async ({ board }) => {
    // a laptop-height window: the panel is longer than the screen
    await board.setViewportSize({ width: 1280, height: 600 });
    await card(board, /Fix stale tokens/).click({ button: 'right' });
    const menu = board.getByRole('menu', { name: /Actions for Fix stale tokens/ });
    await menu.getByRole('menuitem', { name: 'CONTINUE TONIGHT…' }).click();
    const form = board.getByRole('form', { name: 'Continue tonight' });
    await expect(form).toBeVisible();
    await expect(form.getByRole('textbox').first()).toBeFocused();
    // in view, also after the panel's other sections have loaded above it
    await board.waitForTimeout(800);
    await expect(form.getByRole('textbox').first()).toBeInViewport();
  });
});

test.describe('reminders', () => {
  test('Remind me shows on the card and in the panel', async ({ board, eye }) => {
    await card(board, /Fix the flaky checkout/).click({ button: 'right' });
    await board.getByRole('menuitem', { name: 'TOMORROW 9:00' }).click();
    await expect.poll(async () => (await eye.api(`/api/cards/${sid(8)}`)).remind_at).toBe(Date.UTC(2026, 10, 21, 9));
    await expect(card(board, /Fix the flaky checkout/).getByRole('img', { name: /remind/i })).toBeVisible();
    await card(board, /Fix the flaky checkout/).click();
    // folded with the details: what is set in its heading, the rest when opened
    const panel = board.locator('#reminder');
    await expect(panel).toContainText(/Sat.*9:00|9:00/);
    await panel.getByRole('button', { name: /^REMINDER/ }).click();
    await expect(panel).not.toContainText('No reminder.');
    await panel.getByRole('button', { name: 'CLEAR' }).click();
    await expect(panel).toContainText('No reminder.');
    expect((await eye.api(`/api/cards/${sid(8)}`)).remind_at).toBeNull();
  });
});

test.describe('ideas', () => {
  test('the idea form makes an idea and plans it for tonight', async ({ board, eye }) => {
    await board.getByRole('button', { name: '+ IDEA' }).click();
    const form = board.getByRole('form', { name: 'New idea' });
    await form.getByLabel('TITLE').fill('Try the new linter');
    await form.getByLabel(/^PROMPT FOR/).fill('Run the linter on the whole repo and list what it finds.');
    await form.getByRole('textbox', { name: 'FOLDER' }).fill('~/code/notes-app');
    await form.getByRole('button', { name: 'Run it tonight' }).click();
    await form.getByRole('button', { name: 'SAVE IDEA' }).click();
    await expect(form).toHaveCount(0);
    await expect(lane(board, /^ideas/i).getByRole('button', { name: /Try the new linter/ })).toBeVisible();
    const night = await eye.api('/api/night');
    expect(night.enabled).toBe(false);
    expect(night.planned).toBe(3);
    expect(night.open.map((r: any) => r.prompt)).toContain('Run the linter on the whole repo and list what it finds.');
    await expect(board.getByRole('button', { name: /Tonight: 3/ })).toBeVisible();
  });

  test("an idea's panel has one action row and takes its keys", async ({ board }) => {
    await card(board, /Write a changelog generator/).click();
    const page = board.locator('.page');
    await expect(page.getByRole('heading', { level: 2, name: /Write a changelog generator/ })).toBeVisible();
    // START, IN BACKGROUND, TONIGHT and EDIT on one line, ARCHIVE in MORE
    const mids = await page.locator(':scope > .acts .btn').evaluateAll((bs) => bs.map((b) => { const r = b.getBoundingClientRect(); return Math.round(r.top + r.height / 2); }));
    expect(mids.length).toBe(4);
    expect(new Set(mids).size).toBe(1);
    await page.getByRole('button', { name: 'MORE ▾' }).click();
    await expect(page.getByRole('menuitem', { name: /ARCHIVE/ })).toBeVisible();
    await board.keyboard.press('Escape');
    await expect(page.getByRole('menuitem', { name: /ARCHIVE/ })).toHaveCount(0);
    await board.keyboard.press('?');
    const keys = board.getByRole('dialog', { name: 'Keyboard shortcuts' });
    await expect(keys).toContainText('Start in the background');
    await board.keyboard.press('Escape');
    await expect(keys).toHaveCount(0);
    await board.keyboard.press('e');
    await expect(board.getByRole('form', { name: 'Edit idea' })).toBeVisible();
  });

  test('a title is required', async ({ board }) => {
    await board.getByRole('button', { name: '+ IDEA' }).click();
    const form = board.getByRole('form', { name: 'New idea' });
    await form.getByRole('button', { name: 'SAVE IDEA' }).click();
    await expect(form).toBeVisible();
  });
});

test.describe('leftovers', () => {
  test('Ignore asks first, and a yes removes the item', async ({ board, eye }) => {
    await card(board, /Fix stale tokens/).click();
    // the list is folded under the two-line summary
    await board.locator('#leftovers').getByRole('button', { name: 'SHOW' }).click();
    const items = board.locator('ul.dloose > li');
    await expect(items).toHaveCount(3);
    const git = items.filter({ hasText: '2 commits in auth-service' });
    await git.getByRole('button', { name: 'IGNORE' }).click();
    const ask = board.getByRole('alertdialog', { name: /Stop listing/ });
    await expect(ask).toBeVisible();
    await ask.getByRole('button', { name: 'CANCEL' }).click();
    await expect(items).toHaveCount(3);
    await git.getByRole('button', { name: 'IGNORE' }).click();
    await board.getByRole('alertdialog', { name: /Stop listing/ }).getByRole('button', { name: 'YES' }).click();
    await expect(items).toHaveCount(2);
    const loose = await eye.api(`/api/loose?session=${sid(4)}`);
    expect(loose.items).toHaveLength(2);
    expect(loose.ignored).toBe(1);
  });

  test('Stop asks first and ends a process the test started', async ({ board, eye }) => {
    const child = spawn('sleep', ['600'], { stdio: 'ignore' });
    const gone = new Promise<void>((ok) => child.on('exit', () => ok()));
    try {
      expect(eye.addProcess(child.pid!)).toMatch(/^proc:\d+:\d+$/);
      await board.reload();
      await card(board, /Fix stale tokens/).click();
      await board.locator('#leftovers').getByRole('button', { name: 'SHOW' }).click();
      const item = board.locator('ul.dloose > li').filter({ hasText: `sleep (pid ${child.pid})` });
      await item.getByRole('button', { name: 'STOP' }).click();
      const ask = board.getByRole('alertdialog', { name: `Stop sleep (pid ${child.pid})?` });
      await expect(ask).toBeVisible();
      expect(child.exitCode).toBeNull();
      await ask.getByRole('button', { name: 'YES' }).click();
      await gone;
      await expect(item).toHaveCount(0);
    } finally {
      child.kill('SIGKILL');
    }
  });
});

test.describe('export', () => {
  test('Export downloads one self-contained HTML page with the secret masked', async ({ board }) => {
    await card(board, /Fix stale tokens/).click();
    await board.getByRole('button', { name: 'MORE ▾' }).click();
    const [download] = await Promise.all([board.waitForEvent('download'), board.getByRole('menuitem', { name: /^EXPORT/ }).click()]);
    expect(download.suggestedFilename()).toMatch(/^eye-e2e00000.*\.html$/);
    const path = await download.path();
    const html = (await import('node:fs')).readFileSync(path, 'utf8');
    expect(html).toContain('Fix stale tokens in the account store');
    expect(html).toContain('expire them softly');
    expect(html).not.toContain('ghp_AAAAAAAA');
  });
});
