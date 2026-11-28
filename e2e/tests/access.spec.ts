// How the page gets in: the link's token, the manifest and the stream.
import { card, expect, test } from '../support';

test.describe('access', () => {
  test('the link\'s token is kept by the page, taken out of the address and never put in a cookie', async ({ board, eye, context }) => {
    expect(new URL(board.url()).searchParams.has('t')).toBe(false);
    expect(await board.evaluate(() => localStorage.getItem('eye.token'))).toBe(eye.token);
    expect(await context.cookies()).toEqual([]);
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
    }
    expect(await context.cookies()).toEqual([]);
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

  test('a token the engine refuses is dropped, and the page says the same words', async ({ page, eye }) => {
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

  test('the app manifest is linked with the token in its address, and bare it is refused', async ({ board, eye }) => {
    const href = await board.locator('link[rel=manifest]').getAttribute('href');
    expect(href).toBe(`/manifest.webmanifest?t=${eye.token}`);
    const m = await board.request.get(eye.base + href!);
    expect(m.ok()).toBe(true);
    expect((await m.json()).start_url).toBe(`/?t=${eye.token}`);
    expect((await board.request.get(`${eye.base}/manifest.webmanifest`)).status()).toBe(401);
  });
});
