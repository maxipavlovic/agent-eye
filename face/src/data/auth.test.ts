// @vitest-environment happy-dom
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { apiFetch, codeOf, forgetToken, LINK_USED, NO_ACCESS, NOT_A_LINK, noAccess, signIn, signInWith, token } from './auth';

const TOKEN = 'b'.repeat(64);
const OTHER = 'c'.repeat(64);
const CODE = 'a'.repeat(32);

function at(url: string) {
  history.replaceState(null, '', url);
}

const json = (body: unknown, status = 200) => new Response(JSON.stringify(body), { status });

/**
 * An engine that knows one token and one code: the landing gives the token for the code once, and a call
 * answers 401 unless it carries the token. Returns the calls made, as `METHOD path`.
 */
function engine(opts: { token?: string; codes?: string[] } = {}) {
  const good = opts.token ?? TOKEN;
  const codes = new Set(opts.codes ?? [CODE]);
  const calls: string[] = [];
  const f = vi.fn(async (path: string, init?: RequestInit) => {
    calls.push(`${init?.method ?? 'GET'} ${path}`);
    if (path === '/api/landing') {
      const { code } = JSON.parse(String(init?.body)) as { code: string };
      return codes.delete(code) ? json({ token: good }) : json({ error: 'used' }, 401);
    }
    return new Headers(init?.headers).get('X-Eye-Token') === good ? json({}) : new Response('missing token', { status: 401 });
  });
  vi.stubGlobal('fetch', f);
  return { f, calls };
}

beforeEach(() => {
  localStorage.clear();
  forgetToken();
  at('/');
});
afterEach(() => {
  vi.unstubAllGlobals();
  vi.restoreAllMocks();
});

describe('the one-time code in the link', () => {
  it('is traded for the token, which is kept; the code goes out of the address with every other part of it left', async () => {
    const { calls } = engine();
    at(`/?code=${CODE}&look=iris#top`);
    await signIn();
    expect(token()).toBe(TOKEN);
    expect(localStorage.getItem('eye.token')).toBe(TOKEN);
    expect(location.pathname + location.search + location.hash).toBe('/?look=iris#top');
    // one POST for the token, then one call with it to be sure
    expect(calls).toEqual(['POST /api/landing', 'GET /api/prefs']);
  });

  it('leaves the address before the trade is answered, so a reload never offers a used code again', async () => {
    const seen: string[] = [];
    vi.stubGlobal('fetch', vi.fn(async (path: string) => {
      seen.push(location.search);
      return path === '/api/landing' ? json({ token: TOKEN }) : json({});
    }));
    at(`/?code=${CODE}`);
    await signIn();
    expect(seen[0]).toBe('');
  });

  it('sends the code in the body of a POST: it is in no address the page asks for', async () => {
    const { f } = engine();
    at(`/?code=${CODE}`);
    await signIn();
    const [url, init] = f.mock.calls[0]! as [string, RequestInit];
    expect(url).toBe('/api/landing');
    expect(init).toMatchObject({ method: 'POST', credentials: 'omit', body: JSON.stringify({ code: CODE }) });
    for (const [u] of f.mock.calls) expect(u).not.toContain(CODE);
  });

  it('a code that was used already or has run out gives no token, and the page says so', async () => {
    engine({ codes: [] });
    at(`/?code=${CODE}`);
    await signIn();
    expect(token()).toBeNull();
    expect(noAccess()).toBe(LINK_USED);
    expect(location.search).toBe('');
  });

  it('an engine that cannot be reached gives no token, and the page says so', async () => {
    vi.stubGlobal('fetch', vi.fn().mockRejectedValue(new TypeError('down')));
    at(`/?code=${CODE}`);
    await signIn();
    expect(token()).toBeNull();
    expect(noAccess()).toMatch(/Cannot reach eye/);
  });

  it('a page opened without a link keeps what it has, asks nothing, and with nothing says how to get in', async () => {
    const { f } = engine();
    await signIn();
    expect(f).not.toHaveBeenCalled();
    expect(token()).toBeNull();
    expect(noAccess()).toBe(NO_ACCESS);
    localStorage.setItem('eye.token', TOKEN);
    await signIn();
    expect(token()).toBe(TOKEN);
  });

  it('is found again by a page opened without it, which is how the installed app comes back after a restart', async () => {
    engine();
    at(`/?code=${CODE}`);
    await signIn();
    forgetToken();
    localStorage.setItem('eye.token', TOKEN);
    at('/');
    expect(token()).toBe(TOKEN);
  });
});

describe('a link that any website can open', () => {
  beforeEach(() => localStorage.setItem('eye.token', TOKEN));

  it('does not log the board out: a code the engine does not know leaves the token alone', async () => {
    engine();
    at('/?code=not-a-code');
    await signIn();
    expect(token()).toBe(TOKEN);
    expect(localStorage.getItem('eye.token')).toBe(TOKEN);
    expect(location.search).toBe('');
  });

  it('does not log the board out: a token in the address is not read, and the good one stays', async () => {
    const { calls } = engine();
    at(`/?t=${OTHER}`);
    await signIn();
    expect(token()).toBe(TOKEN);
    expect(localStorage.getItem('eye.token')).toBe(TOKEN);
    expect(location.search).toBe('');
    expect(calls).toEqual([]);
  });

  it('a token that was not accepted is not stored on a page that had none either', async () => {
    forgetToken();
    engine();
    at(`/?t=${OTHER}`);
    await signIn();
    expect(token()).toBeNull();
    expect(localStorage.getItem('eye.token')).toBeNull();
  });

  it('is not trusted before the engine has answered: nothing is stored while the call is out', async () => {
    forgetToken();
    let stored: string | null = 'unset';
    vi.stubGlobal('fetch', vi.fn(async () => {
      stored = localStorage.getItem('eye.token');
      return new Response('', { status: 401 });
    }));
    at(`/?code=${CODE}`);
    await signIn();
    expect(stored).toBeNull();
    expect(localStorage.getItem('eye.token')).toBeNull();
  });
});

describe('a link an older eye printed, with the token in it', () => {
  it('opens nothing, asks the engine nothing and is taken out of the address', async () => {
    const { calls } = engine();
    at(`/?t=${TOKEN}&look=iris`);
    await signIn();
    expect(localStorage.getItem('eye.token')).toBeNull();
    expect(location.search).toBe('?look=iris');
    expect(calls).toEqual([]);
  });
});

describe('a link pasted into the page', () => {
  it('is read as the whole link or as the bare code, and as nothing else', () => {
    expect(codeOf(`http://127.0.0.1:7420/?code=${CODE}`)).toBe(CODE);
    expect(codeOf(`  http://localhost:7420/?look=iris&code=${CODE}\n`)).toBe(CODE);
    expect(codeOf(`  ${CODE}  `)).toBe(CODE);
    expect(codeOf(CODE.toUpperCase())).toBe(CODE.toUpperCase());
    for (const junk of ['', 'hello', 'http://127.0.0.1:7420/', `http://127.0.0.1:7420/?t=${TOKEN}`, TOKEN, CODE.slice(1), `${CODE}0`, 'eye board']) {
      expect(codeOf(junk), junk).toBeNull();
    }
  });

  it('is traded as the link is: the token is kept after the engine answers a call with it without a 401', async () => {
    const { calls } = engine();
    expect(await signInWith(`http://127.0.0.1:7420/?code=${CODE}`)).toBeNull();
    expect(token()).toBe(TOKEN);
    expect(localStorage.getItem('eye.token')).toBe(TOKEN);
    expect(calls).toEqual(['POST /api/landing', 'GET /api/prefs']);
  });

  it('works with the bare code, too', async () => {
    engine();
    expect(await signInWith(CODE)).toBeNull();
    expect(token()).toBe(TOKEN);
  });

  it('says what is wrong with something that is not a link, and asks the engine nothing', async () => {
    const { f } = engine();
    expect(await signInWith('hello')).toBe(NOT_A_LINK);
    expect(f).not.toHaveBeenCalled();
    expect(token()).toBeNull();
  });

  it('a code that was used already gives no token, and a token the page has stays', async () => {
    engine({ codes: [] });
    expect(await signInWith(CODE)).toBe(LINK_USED);
    expect(token()).toBeNull();
    localStorage.setItem('eye.token', TOKEN);
    expect(await signInWith(CODE)).toBe(LINK_USED);
    expect(token()).toBe(TOKEN);
  });

  it('is not kept when the engine refuses the token it gave, and the page says how to get in', async () => {
    vi.stubGlobal('fetch', vi.fn(async (path: string) => (path === '/api/landing' ? json({ token: TOKEN }) : new Response('', { status: 401 }))));
    expect(await signInWith(CODE)).toBe(NO_ACCESS);
    expect(token()).toBeNull();
    expect(localStorage.getItem('eye.token')).toBeNull();
  });
});

describe('the token', () => {
  it('is held for the page when the browser will not store it', async () => {
    engine();
    vi.spyOn(Storage.prototype, 'setItem').mockImplementation(() => { throw new Error('blocked'); });
    vi.spyOn(Storage.prototype, 'getItem').mockImplementation(() => { throw new Error('blocked'); });
    at(`/?code=${CODE}`);
    await signIn();
    expect(token()).toBe(TOKEN);
  });

  it('is dropped when forgotten', () => {
    localStorage.setItem('eye.token', TOKEN);
    forgetToken();
    expect(token()).toBeNull();
    expect(localStorage.getItem('eye.token')).toBeNull();
  });

  it('is never put in a cookie', async () => {
    engine();
    at(`/?code=${CODE}`);
    await signIn();
    expect(document.cookie).toBe('');
  });
});

describe('apiFetch', () => {
  it('sends the token in the header and no cookies, keeping the caller\'s own options', async () => {
    localStorage.setItem('eye.token', TOKEN);
    const f = vi.fn().mockResolvedValue(new Response('{}'));
    vi.stubGlobal('fetch', f);
    await apiFetch('/api/board', { method: 'POST', headers: { 'content-type': 'application/json' }, body: '{}' });
    const [url, init] = f.mock.calls[0] as [string, RequestInit];
    expect(url).toBe('/api/board');
    expect(init).toMatchObject({ method: 'POST', body: '{}', credentials: 'omit' });
    const h = new Headers(init.headers);
    expect(h.get('X-Eye-Token')).toBe(TOKEN);
    expect(h.get('content-type')).toBe('application/json');
  });

  it('sends no header without a token', async () => {
    const f = vi.fn().mockResolvedValue(new Response('{}'));
    vi.stubGlobal('fetch', f);
    await apiFetch('/api/board');
    expect(new Headers((f.mock.calls[0]![1] as RequestInit).headers).has('X-Eye-Token')).toBe(false);
  });
});

describe('what the engine answers for a code', () => {
  it('is kept only when it has the shape of a token', async () => {
    forgetToken();
    vi.stubGlobal('fetch', vi.fn(async (url: string) =>
      url === '/api/landing'
        ? new Response(JSON.stringify({ token: '<img src=x>' }), { status: 200 })
        : new Response('{}', { status: 200 })));
    at(`/?code=${CODE}`);
    await signIn();
    expect(localStorage.getItem('eye.token')).toBeNull();
  });
});
