// @vitest-environment happy-dom
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from 'vitest';
import type { Source } from '../../api/types';
import { fixtureSource } from '../../data/fixture';
import { NO_ACCESS } from '../../data/auth';
import { ApiError } from '../../data/live';
import { keepPrefsLocal } from '../../prefs';
import { resetFolds } from '../../board/Sections';
import { CODE } from './Header';
import { Root } from './Root';
import { mountBoard, sampleCards, unmount } from '../../testing/mount';
import { openFold } from '../../board/Sections';
import { settingsPanel } from '../../board/Settings';

const mount = (src: Source = fixtureSource(), ready: (root: HTMLElement) => void = sampleCards) => mountBoard(Root, src, ready);

beforeAll(() => {
  keepPrefsLocal();
  Element.prototype.scrollIntoView ??= () => {};
  Element.prototype.scrollTo ??= () => {};
});
beforeEach(() => { localStorage.clear(); resetFolds(); delete document.documentElement.dataset.look; });
afterEach(() => { settingsPanel.value = false; unmount(); });

describe('the iris board', () => {
  it('draws the header as cells with the eye, its code and the same controls as every look', async () => {
    const { $, $$ } = await mount();
    expect($('.hd .brand .code')!.textContent).toBe(CODE);
    expect($('.hd .brand svg.eye')).not.toBeNull();
    expect($<HTMLInputElement>('#q')!.placeholder).toBe('Search every session');
    const names = $$('.hd button').map((b) => b.textContent?.trim() || b.getAttribute('title'));
    for (const n of ['USAGE', 'Settings (,)', '+ IDEA']) expect(names).toContain(n);
    // the look, colour, layout and theme controls moved into the settings panel
    for (const n of ['Lanes', 'Grid', 'light', 'dark', 'auto']) expect(names).not.toContain(n);
    expect($('.hd .accpick')).toBeNull();
  });

  it('heads every lane with its count, object, one fact and a timeline with one tick per card', async () => {
    const { $$ } = await mount();
    const lanes = $$('.lanes .col');
    expect(lanes.length).toBeGreaterThanOrEqual(4);
    for (const lane of lanes) {
      const n = lane.querySelectorAll('.cbody [data-id]').length;
      expect(lane.querySelector('.chead .count')!.textContent).toBe(String(n));
      expect(lane.querySelector('.chead svg.lic')).not.toBeNull();
      expect(lane.querySelector('.chead .lfact')!.textContent!.length).toBeGreaterThan(3);
      expect(lane.querySelectorAll('.chead .tline .tk').length).toBe(n);
    }
  });

  it('draws no stamp per session, hangs the marks from the top rule and keeps the title block under the board', async () => {
    const { $, $$, store } = await mount();
    expect($$('.sigil')).toHaveLength(0);
    expect($$('.card .tabs .tab.need').length).toBe(store.needsYou.value);
    const cards = (id: string) => store.board.value!.columns.filter((c) => (c.id === 'done') === (id === 'done')).reduce((s, c) => s + c.cards.length, 0);
    expect($('.tblock')!.textContent).toContain(`${cards('open')} open · ${cards('done')} done · ${store.board.value!.archive_count} archived`);
    expect($('.tblock .code')!.textContent).toBe(CODE);
  });

  it('gives each project a strip: its length is the count, the signal part is what needs you', async () => {
    const { $$ } = await mount();
    const bars = $$('.pbar button');
    expect(bars.length).toBeGreaterThan(2);
    for (const b of bars) {
      const needs = Number(b.querySelector('em')?.textContent ?? 0);
      expect(b.querySelectorAll('.pstrip i.y').length).toBe(needs > 0 ? 1 : 0);
    }
  });

  it('switches to the grid with one-line heads that keep the fact, and keeps that choice as its own', async () => {
    const { $, $$ } = await mount();
    $<HTMLButtonElement>('button[aria-label=Settings]')!.click();
    await vi.waitFor(() => expect($('.settings')).not.toBeNull());
    ([...$$('.settings [aria-label=Layout] button')].find((b) => b.textContent === 'GRID') as HTMLButtonElement).click();
    await vi.waitFor(() => expect($('.gridview')).not.toBeNull());
    expect($$('.gridview .chead.inline small').length).toBeGreaterThan(2);
    expect(localStorage.getItem('eye.iris.layout')).toBe('grid');
    expect(localStorage.getItem('eye.ink.layout')).toBeNull();
  });

  it("takes none of ink's settings: lanes, Done folded and the panel sections shut", async () => {
    localStorage.setItem('eye.ink.layout', 'grid');
    localStorage.setItem('eye.ink.done', 'open');
    localStorage.setItem('eye.ink.panel', 'conversation');
    const { $, store } = await mount();
    expect($('.board.lanes')).not.toBeNull();
    expect($('.rail.folded.c-done')).not.toBeNull();
    store.open(store.board.value!.columns.find((c) => c.id === 'running')!.cards[0]!.id);
    await vi.waitFor(() => expect($('#conversation')).not.toBeNull());
    expect($('#conversation')!.classList.contains('open')).toBe(false);
  });

  it('keeps the open panel sections under its own name', async () => {
    await mount();
    openFold('iris', 'conversation');
    expect(localStorage.getItem('eye.iris.panel')).toContain('conversation');
    expect(localStorage.getItem('eye.ink.panel')).toBeNull();
  });

  it('offers the looks in the settings panel when the page has a look, iris pressed', async () => {
    document.documentElement.dataset.look = 'iris';
    const { $, $$ } = await mount();
    $<HTMLButtonElement>('button[aria-label=Settings]')!.click();
    await vi.waitFor(() => expect($('[aria-label=Look]')).not.toBeNull());
    const looks = $$('[aria-label=Look] button');
    expect(looks.map((b) => [b.textContent, b.getAttribute('aria-pressed')])).toEqual([['INK', 'false'], ['IRIS', 'true']]);
    expect($$('.accs .acc')).toHaveLength(8);
  });

  it('shows only the colours where the page has one look (the offline sample)', async () => {
    const { $ } = await mount();
    $<HTMLButtonElement>('button[aria-label=Settings]')!.click();
    await vi.waitFor(() => expect($('.accs')).not.toBeNull());
    expect($('[aria-label=Look]')).toBeNull();
  });

  it('welcomes a new user with the eye instead of empty lanes', async () => {
    const src = fixtureSource();
    const empty: Source = {
      ...src,
      board: async () => {
        const b = await src.board();
        return { ...b, columns: b.columns.map((c) => ({ ...c, cards: [] })), archive_count: 0 };
      },
    };
    const { $ } = await mount(empty, (root) => expect(root.querySelector('.welcome')).not.toBeNull());
    expect($('.welcome .weye svg')).not.toBeNull();
    expect($('.welcome h2')!.textContent).toBe('NO SESSIONS YET');
    expect($('.tblock')).toBeNull();
  });
});

describe('a board with no access', () => {
  it('says how to get in and gives a field to paste the link from `eye board` into, for an app that cannot open the link', async () => {
    const src: Source = { ...fixtureSource(), board: async () => { throw new ApiError(NO_ACCESS, 401); } };
    const { $, root } = await mount(src, (r) => expect(r.querySelector('.err')).not.toBeNull());
    expect($('.err')!.textContent).toContain('run `eye board`');
    const field = $<HTMLInputElement>('form.paste input')!;
    expect(field.placeholder).toBe('Paste the link from `eye board`');
    expect($('form.paste button')!.textContent).toBe('OPEN');
    // under the error line, above what the board shows while it waits
    expect($('.err')!.nextElementSibling).toBe($('form.paste'));
    expect(root.querySelectorAll('form.paste')).toHaveLength(1);
  });

  it('a board that loaded has no such field', async () => {
    const { $ } = await mount();
    expect($('form.paste')).toBeNull();
  });
});
