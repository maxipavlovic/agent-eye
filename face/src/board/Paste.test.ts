// @vitest-environment happy-dom
import { h, render } from 'preact';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { forgetToken, LINK_USED, NOT_A_LINK } from '../data/auth';
import { PasteLink } from './Paste';

const TOKEN = 'b'.repeat(64);
const CODE = 'a'.repeat(32);

let root: HTMLElement;

function draw(done = vi.fn()) {
  root = document.createElement('div');
  document.body.appendChild(root);
  render(h(PasteLink, { done }), root);
  return done;
}

const input = () => root.querySelector<HTMLInputElement>('form.paste input')!;
const button = () => root.querySelector<HTMLButtonElement>('form.paste button')!;
const msg = () => root.querySelector('.pastemsg');
const settle = () => vi.waitFor(() => expect(button().disabled).toBe(true));

async function paste(text: string) {
  input().value = text;
  input().dispatchEvent(new Event('input', { bubbles: true }));
  await vi.waitFor(() => expect(button().disabled).toBe(false));
  root.querySelector('form')!.dispatchEvent(new Event('submit', { bubbles: true, cancelable: true }));
}

beforeEach(() => { localStorage.clear(); forgetToken(); });
afterEach(() => {
  render(null, root);
  root.remove();
  vi.unstubAllGlobals();
});

describe('the field for a link from eye board', () => {
  it('is one field and one button, and the button waits for something to open', async () => {
    draw();
    expect(input().placeholder).toBe('Paste the link from `eye board`');
    expect(input().getAttribute('aria-label')).toBe('Paste the link from eye board');
    expect(button().textContent).toBe('OPEN');
    await settle();
    expect(msg()).toBeNull();
  });

  it('opens the board with a link: the token is kept after an answer that is not a 401, then the page is told to reload', async () => {
    const calls: string[] = [];
    vi.stubGlobal('fetch', vi.fn(async (path: string, init?: RequestInit) => {
      calls.push(path);
      if (path === '/api/landing') {
        expect(JSON.parse(String(init?.body))).toEqual({ code: CODE });
        return new Response(JSON.stringify({ token: TOKEN }));
      }
      return new Response('{}');
    }));
    const done = draw();
    await paste(`http://127.0.0.1:7420/?code=${CODE}`);
    await vi.waitFor(() => expect(done).toHaveBeenCalledOnce());
    expect(calls).toEqual(['/api/landing', '/api/prefs']);
    expect(localStorage.getItem('eye.token')).toBe(TOKEN);
  });

  it('says why when the engine will not take the code, and keeps nothing', async () => {
    vi.stubGlobal('fetch', vi.fn(async () => new Response('{}', { status: 401 })));
    const done = draw();
    await paste(CODE);
    await vi.waitFor(() => expect(msg()?.textContent).toBe(LINK_USED));
    expect(msg()?.getAttribute('role')).toBe('alert');
    expect(done).not.toHaveBeenCalled();
    expect(localStorage.getItem('eye.token')).toBeNull();
    // typing again takes the message away
    input().value = 'x';
    input().dispatchEvent(new Event('input', { bubbles: true }));
    await vi.waitFor(() => expect(msg()).toBeNull());
  });

  it('says so when what was pasted is not from eye board, and asks the engine nothing', async () => {
    const f = vi.fn();
    vi.stubGlobal('fetch', f);
    const done = draw();
    await paste('hello');
    await vi.waitFor(() => expect(msg()?.textContent).toBe(NOT_A_LINK));
    expect(f).not.toHaveBeenCalled();
    expect(done).not.toHaveBeenCalled();
  });
});
