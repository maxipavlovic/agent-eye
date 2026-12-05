// What every test shares: a fresh fixture home and a real `agent-eye serve` on it, per test, so
// no test sees what another changed. Nothing here touches the real home of whoever runs it:
// HOME, EYE_HOME and EYE_CLAUDE_DIR are temporary folders and PATH holds only fake agents.
import { test as base, expect, type Locator, type Page, type Request } from '@playwright/test';
import { execFileSync, spawn, type ChildProcess } from 'node:child_process';
import { chmodSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { dirname, join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

export { expect };

/** The instant the fixture is made for: 2026-11-20 12:00:00 UTC. The server clock and the browser clock are both set to it. */
export const NOW = 1_795_176_000_000;

const here = dirname(fileURLToPath(import.meta.url));
const target = resolve(here, '../target/e2e-linux/debug');
const EYE = process.env.EYE_BIN ?? join(target, 'agent-eye');
const FIXTURE = process.env.EYE_FIXTURE_BIN ?? join(target, 'examples/fixture_home');

/** The fixture's sessions, by the number in their ids. */
export const sid = (n: number) => `e2e00000-0000-4000-8000-${String(n).padStart(12, '0')}`;

/** Answer the clock route from the face's synthetic data, so a flow can draw every state of HOURS. */
export const answerClock = (board: Page, body: unknown, status = 200) =>
  board.route('**/api/clock*', (r) => r.fulfill({ status, contentType: 'application/json', body: JSON.stringify(body) }));

/** Answer the tools route from the face's synthetic data, so a flow can draw what the fixture home does not hold (what each agent carries). */
export const answerTools = (board: Page, body: unknown, status = 200) =>
  board.route('**/api/tools*', (r) => r.fulfill({ status, contentType: 'application/json', body: JSON.stringify(body) }));

const FAKE_AGENT = '#!/bin/sh\necho "fake agent: not run" >&2\nexit 1\n';

export interface Eye {
  dir: string;
  /** `http://127.0.0.1:<port>` */
  base: string;
  /** The token, read from the home's `board.token`: the link has only a one-time code. */
  token: string;
  /** The board's address with a one-time code: the page trades it for the token and drops it from the address. It works once. */
  url: string;
  /** Another link, with a new code, as `eye board` prints it. */
  link: () => string;
  env: NodeJS.ProcessEnv;
  /** GET or POST a JSON route. */
  api: (path: string, body?: unknown) => Promise<any>;
  /** Run the CLI on the same home. */
  cli: (...args: string[]) => string;
  /** Store a "left behind" item for a process the test started; returns its key. */
  addProcess: (pid: number) => string;
}

function startServer(dir: string, env: NodeJS.ProcessEnv): Promise<{ child: ChildProcess; url: string }> {
  return new Promise((ok, fail) => {
    const child = spawn(EYE, ['serve', '--port', '0'], { env, stdio: ['ignore', 'pipe', 'pipe'] });
    let seen = '';
    const timer = setTimeout(() => fail(new Error(`serve did not print its address in 10 s:\n${seen}`)), 10_000);
    const on = (b: Buffer) => {
      seen += b.toString();
      const m = /board: (http:\/\/127\.0\.0\.1:\d+\/\?code=[0-9a-f]+)/.exec(seen);
      if (m) { clearTimeout(timer); ok({ child, url: m[1]! }); }
    };
    child.stdout!.on('data', on);
    child.stderr!.on('data', on);
    child.on('exit', (code) => { clearTimeout(timer); fail(new Error(`serve exited with ${code}:\n${seen}`)); });
  });
}

export const test = base.extend<{ look: string; eye: Eye; board: Page }>({
  /** The look the board is drawn in (a project option: `chromium-iris` sets `iris`). */
  look: ['ink', { option: true }],

  eye: async ({}, use) => {
    const dir = mkdtempSync(join(tmpdir(), 'eye-e2e-'));
    const bin = join(dir, 'bin');
    mkdirSync(bin);
    for (const n of ['claude', 'codex', 'agy', 'opencode']) {
      const f = join(bin, n);
      writeFileSync(f, FAKE_AGENT);
      chmodSync(f, 0o755);
    }
    const env: NodeJS.ProcessEnv = {
      PATH: `${bin}:/usr/bin:/bin`,
      HOME: join(dir, 'home'),
      EYE_HOME: join(dir, 'eye'),
      EYE_CLAUDE_DIR: join(dir, 'claude'),
      EYE_FIXED_NOW_MS: String(NOW),
      TZ: 'UTC',
      NO_COLOR: '1',
    };
    execFileSync(FIXTURE, [dir], { env });
    const { child, url } = await startServer(dir, env);
    const base_ = new URL(url).origin;
    const token = readFileSync(join(env.EYE_HOME!, 'board.token'), 'utf8').trim();
    const api = async (path: string, body?: unknown) => {
      const r = await fetch(base_ + path, {
        method: body === undefined ? 'GET' : 'POST',
        headers: { 'X-Eye-Token': token, Origin: base_, 'Content-Type': 'application/json' },
        body: body === undefined ? undefined : JSON.stringify(body),
      });
      const text = await r.text();
      return text ? JSON.parse(text) : null;
    };
    await use({
      dir, base: base_, token, url, env, api,
      link: () => execFileSync(EYE, ['board', '--port', new URL(url).port], { env, encoding: 'utf8' }).trim(),
      cli: (...args) => execFileSync(EYE, args, { env, encoding: 'utf8' }),
      addProcess: (pid) => execFileSync(FIXTURE, [dir, '--proc', String(pid)], { env, encoding: 'utf8' }).trim(),
    });
    // the server writes as it stops: wait for it to be gone, then remove its home (retrying a late write)
    const gone = child.exitCode !== null || child.signalCode !== null
      ? Promise.resolve()
      : new Promise<void>((done) => { child.once('exit', () => done()); setTimeout(done, 5000); });
    child.kill('SIGTERM');
    await gone;
    rmSync(dir, { recursive: true, force: true, maxRetries: 5, retryDelay: 100 });
  },

  /** A page on the fixture board, in the project's look, with the browser clock pinned to NOW and every console problem recorded in `page.problems`. */
  board: async ({ page, eye, look }, use) => {
    const problems: string[] = [];
    page.on('console', (m) => { if (m.type() === 'error' || m.type() === 'warning') problems.push(`console ${m.type()}: ${m.text()}`); });
    page.on('pageerror', (e) => problems.push(`page error: ${e.message}`));
    page.on('requestfailed', (r) => problems.push(`request failed: ${r.url()} ${r.failure()?.errorText}`));
    page.on('response', (r) => { if (r.status() >= 400) problems.push(`http ${r.status()}: ${r.url()}`); });
    (page as Page & { problems: string[] }).problems = problems;
    // what is in flight, but the event stream, which stays open for good (see `settled`), and how long the rest took
    const flight: Flight = { open: new Map(), done: [] };
    const stream = (r: Request) => new URL(r.url()).pathname === '/api/events';
    page.on('request', (r) => { if (!stream(r)) flight.open.set(r, Date.now()); });
    const ended = (r: Request) => {
      const at = flight.open.get(r);
      if (at === undefined) return;
      flight.open.delete(r);
      flight.done.push({ what: what(r), ms: Date.now() - at });
    };
    page.on('requestfinished', ended);
    page.on('requestfailed', ended);
    (page as Page & { flight: Flight }).flight = flight;
    await page.clock.setFixedTime(NOW);
    await page.goto(look === 'ink' ? eye.url : `${eye.url}&look=${look}`);
    // every test checks it really runs in its look, not in the default
    await expect(page.locator('html')).toHaveAttribute('data-look', look);
    await expect(page.getByRole('region', { name: /^needs you/i })).toBeVisible();
    await use(page);
  },
});

export const problems = (p: Page) => (p as Page & { problems: string[] }).problems;

/** The requests of a page that are not the event stream: when each open one started, and what the finished ones took. */
interface Flight {
  open: Map<Request, number>;
  done: { what: string; ms: number }[];
}

/** A request as a line of a failure: its method and path, and no one-time code. */
const what = (r: Request) => {
  const u = new URL(r.url());
  return `${r.method()} ${u.pathname}${u.search.replace(/code=[0-9a-f]+/, 'code=...')}`;
};

/** The longest a page may stay busy before `settled` gives up: the suite's own `expect` timeout. */
const BUSY_MS = 8_000;

/**
 * Wait until the page has nothing in flight for half a second: what `networkidle` means, but the
 * event stream, which the page reads with `fetch` and keeps open, does not count (the browser would
 * never call the page idle). A page that stays busy for `busyMs` fails with the requests still in
 * flight and their ages, and the slowest that finished, so a flake names its route.
 */
export async function settled(p: Page, busyMs = BUSY_MS) {
  const { open, done } = (p as Page & { flight: Flight }).flight;
  await p.waitForLoadState('load');
  for (;;) {
    const until = Date.now() + busyMs;
    while (open.size > 0) {
      if (Date.now() > until) {
        const now = Date.now();
        const stuck = [...open].map(([r, at]) => `${what(r)} (${((now - at) / 1000).toFixed(1)} s)`);
        const slow = [...done].sort((a, b) => b.ms - a.ms).slice(0, 5).map((d) => `${d.what} (${d.ms} ms)`);
        throw new Error(`the page was still busy after ${busyMs / 1000} s.\nIn flight: ${stuck.join(', ')}.\nSlowest finished of ${done.length}: ${slow.join(', ') || 'none'}.`);
      }
      await p.waitForTimeout(50);
    }
    await p.waitForTimeout(500);
    if (open.size === 0) return;
  }
}

/**
 * Scroll the panel `scroller` (a `.page`) from top to bottom, 40 px at a time, and name every control and row the ESC button's
 * box meets on the way. Only what the scroll area shows counts, so what the panel clips under its top band is not met. An empty
 * list means the button never covers anything.
 *
 * `pinned` is what stays put at the panel's top right (the ESC button by default; a session's panel pins MORE, ? and ESC
 * together, `.ptop`). With `text`, every line of text counts too, measured line by line, so a heading or a sentence that runs
 * under the button is met even where its box only reaches there.
 */
export function escMeets(p: Page, scroller: string, opts: { pinned?: string; text?: boolean } = {}): Promise<string[]> {
  return p.locator(scroller).evaluate((page, { pinned = ':scope > .x', text = false }) => {
    const esc = page.querySelector(pinned)!.getBoundingClientRect();
    const box = page.getBoundingClientRect();
    const shown = { left: box.left + page.clientLeft, top: box.top + page.clientTop, right: box.left + page.clientLeft + page.clientWidth, bottom: box.top + page.clientTop + page.clientHeight };
    const over = (r: { left: number; right: number; top: number; bottom: number }) =>
      Math.min(r.right, shown.right, esc.right) - Math.max(r.left, shown.left, esc.left) > 1
      && Math.min(r.bottom, shown.bottom, esc.bottom) - Math.max(r.top, shown.top, esc.top) > 1;
    const name = (el: Element) => `${(el.textContent ?? '').trim().replace(/\s+/g, ' ').slice(0, 30)} (${el.tagName.toLowerCase()}.${el.className})`;
    const words: Text[] = [];
    if (text) {
      const walk = document.createTreeWalker(page, NodeFilter.SHOW_TEXT);
      for (let n = walk.nextNode(); n; n = walk.nextNode()) {
        const at = n.parentElement!;
        if (n.textContent!.trim() !== '' && !at.closest('.x, .ptop') && getComputedStyle(at).visibility !== 'hidden') words.push(n as Text);
      }
    }
    const met = new Set<string>();
    for (let y = 0; y <= page.scrollHeight; y += 40) {
      page.scrollTop = y;
      for (const el of page.querySelectorAll('button:not(.x), a[href], input, select, textarea, summary, .tvrow, .tvc, tr')) {
        if (el.closest('.x, .ptop')) continue;
        if (over(el.getBoundingClientRect())) met.add(`at ${Math.round(page.scrollTop)} px: ${name(el)}`);
      }
      for (const n of words) {
        const range = document.createRange();
        range.selectNodeContents(n);
        if ([...range.getClientRects()].some(over)) met.add(`at ${Math.round(page.scrollTop)} px: text ${name(n.parentElement!)}`);
      }
    }
    return [...met].slice(0, 10);
  }, opts);
}

/**
 * Open every folded section and every "show more" link of a panel until none is left. Sections fill their rows after they open, so
 * the loop looks twice, a moment apart, before it stops: a panel read half unfolded would let a check pass over what it never saw.
 */
export async function unfoldAll(panel: Locator) {
  const folded = panel.locator('button[aria-expanded="false"]:is(.fhead, .lnk)');
  for (let quiet = 0, n = 0; quiet < 2 && n < 40; n++) {
    if ((await folded.count()) > 0) { await folded.first().click(); quiet = 0; } else { await panel.page().waitForTimeout(150); quiet++; }
  }
}

/** A card on the board by part of its title. */
export const card = (p: Page, title: RegExp | string) => p.getByRole('button', { name: title }).first();

/** A lane by its title. */
export const lane = (p: Page, name: RegExp | string) => p.getByRole('region', { name });

/** The Done rail (Done starts folded; its name says how many it holds). */
export const done = (p: Page) => p.getByRole('button', { name: /^Done, \d+ cards?\. Unfold/ });
