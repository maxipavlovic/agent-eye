/**
 * The board's token. The link `eye board` prints carries a one-time code (`?code=`), never the token:
 * a link lingers in the browser's history, in the argument list of the browser it starts and in an
 * installed app's start address. The page trades the code for the token with one POST, which uses the
 * code up, and keeps the token in localStorage, which belongs to one scheme, host and port: no other
 * server on 127.0.0.1 can read it, and the board installed as an app still has it after a restart.
 * It takes the code out of the address first, and sends the token as `X-Eye-Token` with every call.
 * It is never put in a cookie: a cookie goes to every server on 127.0.0.1 whatever its port.
 *
 * A token is kept only after the engine has answered a call made with it without a 401, so a link that
 * any website can open (`/?code=x`, `/?t=x`) can never replace the token the page already has.
 */

const KEY = 'eye.token';
/** The engine's token: 32 random bytes as lowercase hex. Nothing else is ever kept. */
const TOKEN_SHAPE = /^[0-9a-f]{64}$/;
/** Where the token is held when the browser will not store it: it lasts until the page is closed. */
let held: string | null = null;
/** Why the link this page was opened with did not work, until a token is kept. */
let refusal: string | null = null;

function stored(): string | null {
  try { return localStorage.getItem(KEY); } catch { return null; }
}

/** The token this page has, or null when it was never opened with a good link. */
export function token(): string | null {
  return stored() ?? held;
}

/** What to say when there is no token, or the engine refused it. */
export const NO_ACCESS = 'No access yet: run `eye board` in a terminal and open the link it prints.';
/** What to say when the link's code was used already or has run out. */
export const LINK_USED = 'That link was already used or has run out. Run `eye board` in a terminal for a new one.';

/** What to say when what was pasted is not a link from `eye board`, and not its code. */
export const NOT_A_LINK = 'That is not a link from `eye board`. Paste the whole link, or just the code after `code=`.';

/** What the board says when it has no token: the way in, or why the link just opened did not work. */
export function noAccess(): string {
  return refusal ?? NO_ACCESS;
}

/** Ask the engine whether `candidate` is its token: any answer but a 401 says so. */
async function accepted(candidate: string): Promise<boolean> {
  try {
    const res = await fetch('/api/prefs', { headers: { 'X-Eye-Token': candidate }, credentials: 'omit' });
    return res.status !== 401;
  } catch {
    return false;
  }
}

/** Trade the code for the token. Null when the engine will not (used, run out) or cannot be reached. */
async function trade(code: string): Promise<string | null> {
  try {
    const res = await fetch('/api/landing', {
      method: 'POST',
      headers: { 'content-type': 'application/json' },
      body: JSON.stringify({ code }),
      credentials: 'omit',
    });
    if (!res.ok) {
      refusal = res.status === 401 ? LINK_USED : `The board answered ${res.status}. Run \`eye board\` in a terminal for a new link.`;
      return null;
    }
    const body: unknown = await res.json();
    const t = body && typeof body === 'object' ? (body as { token?: unknown }).token : undefined;
    return typeof t === 'string' && TOKEN_SHAPE.test(t) ? t : null;
  } catch {
    refusal = 'Cannot reach eye. Is `eye serve` running?';
    return null;
  }
}

/** Trade the code for the token and keep it once the engine accepts it. */
async function exchange(code: string): Promise<boolean> {
  const t = await trade(code);
  if (t === null || !(await accepted(t))) return false;
  keep(t);
  return true;
}

function keep(t: string): void {
  if (!TOKEN_SHAPE.test(t)) return;
  refusal = null;
  try {
    localStorage.setItem(KEY, t);
    held = null;
  } catch {
    held = t;
  }
}

/**
 * Open the board with the link it was opened with. The code goes out of the address and the history
 * entry first, so a reload never offers a used code again. A link an older eye printed held the token
 * itself (`?t=`); the upgrade replaced that token, so the page only takes `t` out of the address and
 * reads nothing from it. A code that is not accepted leaves the token the page already has alone.
 */
export async function signIn(): Promise<void> {
  const url = new URL(location.href);
  const code = url.searchParams.get('code');
  if (code === null && !url.searchParams.has('t')) return;
  url.searchParams.delete('code');
  url.searchParams.delete('t');
  history.replaceState(history.state, '', `${url.pathname}${url.search}${url.hash}`);
  if (code !== null) await exchange(code);
}

/** The code in what a person pasted: the whole link `eye board` printed, or just the code. */
export function codeOf(pasted: string): string | null {
  const text = pasted.trim();
  try {
    const code = new URL(text).searchParams.get('code');
    if (code) return code;
  } catch { /* not a link */ }
  return /^[0-9a-f]{32}$/i.test(text) ? text : null;
}

/**
 * The same way in as the link, for a page that was not opened with one (an installed app has storage of its
 * own): trade what was pasted. Null when the token is kept, else what to tell the person.
 */
export async function signInWith(pasted: string): Promise<string | null> {
  const code = codeOf(pasted);
  if (code === null) return NOT_A_LINK;
  refusal = null;
  return (await exchange(code)) ? null : noAccess();
}

/** The engine did not accept the token: drop it, so the page says how to get a good one. */
export function forgetToken(): void {
  held = null;
  refusal = null;
  try { localStorage.removeItem(KEY); } catch { /* blocked storage */ }
}

/** `fetch` for the engine's API: the token in a header, and no cookies sent. */
export function apiFetch(path: string, init: RequestInit = {}): Promise<Response> {
  const headers = new Headers(init.headers);
  const t = token();
  if (t) headers.set('X-Eye-Token', t);
  return fetch(path, { ...init, headers, credentials: 'omit' });
}
