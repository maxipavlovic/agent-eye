// How the page gets in: the link's one-time code, the token, the manifest and the stream.
import { card, expect, test } from '../support';

test.describe('access', () => {
  test('the link\'s code is traded for the token, which the page keeps; the address, the history and every call never hold the token or the code', async ({ board, eye, context }) => {
    const search = new URL(board.url()).searchParams;
    expect(search.has('code') || search.has('t')).toBe(false);
    expect(await board.evaluate(() => localStorage.getItem('eye.token'))).toBe(eye.token);
    expect(await context.cookies()).toEqual([]);
    // the link held a code, and the code is gone from the address
    const code = new URL(eye.url).searchParams.get('code')!;
    expect(code).toHaveLength(32);
    expect(eye.url).not.toContain(eye.token);
    // every call of the page carries the token in a header, and no address does
    const calls: Array<{ url: string; token: string | undefined; cookie: string | undefined }> = [];
    board.on('request', (r) => {
      if (new URL(r.url()).pathname.startsWith('/api/')) calls.push({ url: r.url(), token: r.headers()['x-eye-token'], cookie: r.headers().cookie });
    });
    await board.reload();
    await expect(board.getByRole('region', { name: /^needs you/i })).toBeVisible();
    expect(calls.length).toBeGreaterThan(3);
    for (const c of calls) {
      expect(c.token, c.url).toBe(eye.token);
      expect(c.cookie, c.url).toBeUndefined();
      expect(c.url).not.toContain(eye.token);
      expect(c.url).not.toContain(code);
    }
    expect(await context.cookies()).toEqual([]);
  });

  test('a link works once: the same one opened again, anywhere, gets no token and the page says so', async ({ board, browser, eye }) => {
    const other = await browser.newContext();
    try {
      const page = await other.newPage();
      const asked: string[] = [];
      page.on('request', (r) => { if (new URL(r.url()).pathname.startsWith('/api/') && new URL(r.url()).pathname !== '/api/landing') asked.push(r.url()); });
      // the `board` fixture opened this very link before
      expect(new URL(board.url()).searchParams.has('code')).toBe(false);
      await page.goto(eye.url);
      await expect(page.getByText(/That link was already used or has run out/)).toBeVisible();
      expect(await page.evaluate(() => localStorage.getItem('eye.token'))).toBeNull();
      expect(new URL(page.url()).searchParams.has('code')).toBe(false);
      // it had no token, so it asked the engine for nothing else
      expect(asked).toEqual([]);
    } finally {
      await other.close();
    }
  });

  test('a new link from `eye board` opens the board in another browser, and the first browser keeps working', async ({ board, browser, eye }) => {
    const other = await browser.newContext();
    try {
      const page = await other.newPage();
      await page.goto(eye.link());
      await expect(page.getByRole('region', { name: /^needs you/i })).toBeVisible();
      expect(await page.evaluate(() => localStorage.getItem('eye.token'))).toBe(eye.token);
    } finally {
      await other.close();
    }
    await board.reload();
    await expect(board.getByRole('region', { name: /^needs you/i })).toBeVisible();
  });

  test('a link any website can open does not log the board out', async ({ board, eye }) => {
    for (const bad of ['?code=' + 'e'.repeat(32), '?code=x', '?t=x', `?t=${'f'.repeat(64)}`]) {
      await board.goto(`${eye.base}/${bad}`);
      await expect(board.getByRole('region', { name: /^needs you/i })).toBeVisible();
      expect(await board.evaluate(() => localStorage.getItem('eye.token')), bad).toBe(eye.token);
      expect(new URL(board.url()).search, bad).toBe('');
    }
    await expect(board.locator('.err')).toHaveCount(0);
  });

  test('a link an older eye printed, with the token in it, opens nothing and is taken out of the address', async ({ browser, eye }) => {
    const other = await browser.newContext();
    try {
      const page = await other.newPage();
      await page.goto(`${eye.base}/?t=${eye.token}`);
      await expect(page.getByRole('textbox', { name: 'Paste the link from eye board' })).toBeVisible();
      expect(new URL(page.url()).searchParams.has('t')).toBe(false);
      expect(await page.evaluate(() => localStorage.getItem('eye.token'))).toBeNull();
    } finally {
      await other.close();
    }
  });

  test('a page with no token has a field to paste the link from `eye board` into: the whole link or just its code opens the board', async ({ browser, eye }) => {
    for (const paste of [eye.link(), new URL(eye.link()).searchParams.get('code')!]) {
      const other = await browser.newContext();
      try {
        const page = await other.newPage();
        await page.goto(`${eye.base}/`);
        await expect(page.getByText(/run `eye board` in a terminal and open the link it prints/)).toBeVisible();
        await page.getByRole('textbox', { name: 'Paste the link from eye board' }).fill(paste);
        await page.getByRole('button', { name: 'OPEN' }).click();
        await expect(page.getByRole('region', { name: /^needs you/i })).toBeVisible();
        expect(await page.evaluate(() => localStorage.getItem('eye.token'))).toBe(eye.token);
        await expect(page.getByRole('textbox', { name: 'Paste the link from eye board' })).toHaveCount(0);
      } finally {
        await other.close();
      }
    }
  });

  test('a pasted link that was used already, or is not from eye board, says so and opens nothing', async ({ board, browser, eye }) => {
    const other = await browser.newContext();
    try {
      const page = await other.newPage();
      await page.goto(`${eye.base}/`);
      const field = page.getByRole('textbox', { name: 'Paste the link from eye board' });
      // `board` opened eye.url before: its code is used up
      expect(new URL(board.url()).searchParams.has('code')).toBe(false);
      await field.fill(eye.url);
      await page.getByRole('button', { name: 'OPEN' }).click();
      await expect(page.getByRole('alert')).toHaveText(/already used or has run out/);
      await field.fill('hello');
      await page.getByRole('button', { name: 'OPEN' }).click();
      await expect(page.getByRole('alert')).toHaveText(/not a link from `eye board`/);
      expect(await page.evaluate(() => localStorage.getItem('eye.token'))).toBeNull();
    } finally {
      await other.close();
    }
  });

  test('a page opened again without the link still has its token, as the installed app does after a restart', async ({ board, eye }) => {
    await board.goto(eye.base + '/');
    await expect(board.getByRole('region', { name: /^needs you/i })).toBeVisible();
    await expect(board.locator('.err')).toHaveCount(0);
  });

  test('a page that never had the link says how to open the board and asks the API for nothing', async ({ page, eye }) => {
    const asked: string[] = [];
    page.on('request', (r) => { if (new URL(r.url()).pathname.startsWith('/api/')) asked.push(r.url()); });
    await page.goto(eye.base + '/');
    await expect(page.getByText(/run `eye board` in a terminal and open the link it prints/)).toBeVisible();
    expect(asked).toEqual([]);
  });

  test('a page whose kept token the engine no longer takes, as an installed app after the upgrade, drops it and offers the paste field', async ({ page, eye }) => {
    await page.goto(`${eye.base}/`);
    await page.evaluate((t) => localStorage.setItem('eye.token', t), 'f'.repeat(64));
    await page.reload();
    await expect(page.getByText(/run `eye board` in a terminal and open the link it prints/)).toBeVisible();
    expect(await page.evaluate(() => localStorage.getItem('eye.token'))).toBeNull();
    await page.getByRole('textbox', { name: 'Paste the link from eye board' }).fill(eye.link());
    await page.getByRole('button', { name: 'OPEN' }).click();
    await expect(page.getByRole('region', { name: /^needs you/i })).toBeVisible();
    expect(await page.evaluate(() => localStorage.getItem('eye.token'))).toBe(eye.token);
  });

  test('a token the engine refuses is not kept, and the page says the same words', async ({ page, eye }) => {
    await page.goto(`${eye.base}/?t=${'f'.repeat(64)}`);
    await expect(page.getByText(/run `eye board` in a terminal and open the link it prints/)).toBeVisible();
    expect(new URL(page.url()).searchParams.has('t')).toBe(false);
    expect(await page.evaluate(() => localStorage.getItem('eye.token'))).toBeNull();
  });

  test('a cookie from an older eye opens nothing, and the next visit takes it away', async ({ page, context, eye }) => {
    await context.addCookies([{ name: 'eye_token', value: eye.token, url: eye.base }]);
    expect((await context.request.get(`${eye.base}/api/board`)).status()).toBe(401);
    await page.goto(`${eye.base}/`);
    await expect.poll(async () => (await context.cookies()).filter((c) => c.name === 'eye_token')).toEqual([]);
  });

  test('the event stream works with the header: a change made elsewhere shows without a reload', async ({ board, eye }) => {
    await expect(board.locator('.conn')).toHaveText(/LIVE/);
    const stale = (await eye.api('/api/search?q=stale%20tokens')).results[0].card.id;
    await expect(card(board, /Fix stale tokens/)).toBeVisible();
    // the engine looks at its database every 2 s and tells the page about a change it sees after its first look
    await board.waitForTimeout(2500);
    await eye.api(`/api/cards/${stale}/hidden`, { hidden: true });
    await expect(card(board, /Fix stale tokens/)).toHaveCount(0);
  });

  test('the app manifest holds nothing private: its start address is the bare page, and it needs no token', async ({ board, eye }) => {
    const href = await board.locator('link[rel=manifest]').getAttribute('href');
    expect(href).toBe('/manifest.webmanifest');
    const m = await board.request.get(eye.base + href!);
    expect(m.ok()).toBe(true);
    const text = await m.text();
    expect(JSON.parse(text).start_url).toBe('/');
    expect(text).not.toContain(eye.token);
  });
});
