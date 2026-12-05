// @vitest-environment happy-dom
import { afterEach, beforeAll, describe, expect, it, vi } from 'vitest';
import type { DecisionsLog, DecisionsQuery, LogItem, Source } from '../api/types';
import { fixtureSource } from '../data/fixture';
import { ApiError } from '../data/live';
import { keepPrefsLocal } from '../prefs';
import { LOOKS } from '../testing/looks';
import { mountBoard, unmount } from '../testing/mount';
import { decisionsPanel } from './Decisions';
import { SHOWN } from './decisionsModel';

describe.each(LOOKS)('$name', ({ Root }) => {
  beforeAll(() => {
    keepPrefsLocal();
    globalThis.matchMedia ??= ((q: string) => ({ matches: false, media: q, addEventListener() {}, removeEventListener() {}, addListener() {}, removeListener() {}, onchange: null, dispatchEvent: () => false })) as typeof matchMedia;
    Element.prototype.scrollIntoView ??= () => {};
    Element.prototype.scrollTo ??= () => {};
  });

  afterEach(() => {
    decisionsPanel.value = false;
    unmount();
  });

  /** The board over the sample, with `decisions` watched (or replaced). */
  async function mount(over: Partial<Source> = {}) {
    const base = fixtureSource();
    const decisions = vi.fn((q: DecisionsQuery) => base.decisions(q));
    const m = await mountBoard(Root, { ...base, decisions, ...over });
    return { ...m, decisions };
  }

  const button = (root: HTMLElement) => [...root.querySelectorAll('header.hd button')].find((b) => b.textContent === 'DECISIONS') as HTMLButtonElement;
  const panel = (root: HTMLElement) => root.querySelector('.decisions') as HTMLElement | null;
  const tabs = (root: HTMLElement) => [...root.querySelectorAll('.decisions [role=tab]')] as HTMLButtonElement[];
  const open = async (m: { root: HTMLElement }) => {
    button(m.root).click();
    await vi.waitFor(() => expect(m.root.querySelector('.decisions .dlog')).not.toBeNull());
  };
  const headings = (root: HTMLElement) => [...root.querySelectorAll('.decisions .sec h4')].map((h) => [h.firstChild!.textContent, h.querySelector('b')!.textContent]);
  const type = (root: HTMLElement, words: string) => {
    const input = root.querySelector('.decisions input') as HTMLInputElement;
    input.value = words;
    input.dispatchEvent(new Event('input', { bubbles: true }));
  };

  /** A made-up log of `n` decisions in one project, newest first, as the server would send it. */
  const logOf = (n: number, over: Partial<LogItem> = {}): DecisionsLog => ({
    header: `bulk · ${n} decisions, 0 open questions`, project: null, words: [], decisions: n, open: 0, more: 0,
    items: Array.from({ length: n }, (_, k): LogItem => ({
      status: 'accepted', at: 1_795_000_000_000 - k * 3_600_000, date: '18 Nov', label: 'accepted', text: `Decision ${k}`, question: `Decision ${k}`, answer: null, note: null,
      source: 'read', quote: `words of ${k}`, session: { id: `s${k % 2}`, short_id: 's', title: `Session ${k % 2}`, project: 'bulk', agent: 'claude' }, line: '', ...over,
    })),
  });

  describe('the DECISIONS view', () => {
    it('opens from the header with DECIDED and STILL OPEN, each with its count from the server', async () => {
      const m = await mount();
      const want = await fixtureSource().decisions({});
      expect(panel(m.root)).toBeNull();
      await open(m);
      expect(m.decisions).toHaveBeenCalledWith({ words: '', limit: 5000 });
      expect(tabs(m.root).map((t) => [t.getAttribute('role'), t.getAttribute('aria-selected'), t.textContent!.replace(/\s+/g, ' ')])).toEqual([
        ['tab', 'true', `DECIDED ${want.decisions}`],
        ['tab', 'false', `STILL OPEN ${want.open}`],
      ]);
      expect(panel(m.root)!.querySelector('.umeta')!.textContent).toBe(want.header);
    });

    it('lists the items by project, newest first, each with its day, status, item, your words and the session', async () => {
      const m = await mount();
      await open(m);
      // the sample has decisions in four projects or more
      const groups = headings(m.root);
      expect(groups.length).toBeGreaterThanOrEqual(3);
      expect(new Set(groups.map(([t]) => t)).size).toBe(groups.length);
      const first = m.root.querySelector('.decisions .dlog > li')!;
      const want = (await fixtureSource().decisions({})).items.find((i) => i.question === first.querySelector('.dtext')!.textContent)!;
      expect(first.querySelector('time')!.textContent).toBe(want.date);
      expect(first.querySelector('.dstat')!.textContent).toBe(want.label);
      expect(first.querySelector('.dsess')!.textContent).toBe(want.session.title);
      // a decision the pass found shows the words it rests on; a pick shows the answer
      const quoted = [...m.root.querySelectorAll('.decisions .dlog > li')].find((li) => li.querySelector('.dquote'))!;
      expect(quoted.querySelector('.dquote')!.textContent).not.toBe('');
      const picked = [...m.root.querySelectorAll('.decisions .dlog > li.picked')][0]!;
      expect(picked.querySelector('.dstat')!.textContent).toBe('picked');
      expect(picked.querySelector('.dans')!.textContent).not.toBe('');
      // newest first inside a group
      const days = [...m.root.querySelectorAll('.decisions .sec')[0]!.querySelectorAll('time')].map((t) => Date.parse(t.getAttribute('datetime')!));
      expect(days).toEqual([...days].sort((a, b) => b - a));
    });

    it('shows STILL OPEN as "open as of <day>" with the note that a later session may have settled it', async () => {
      const m = await mount();
      await open(m);
      tabs(m.root)[1]!.click();
      await vi.waitFor(() => expect(tabs(m.root)[1]!.getAttribute('aria-selected')).toBe('true'));
      const stats = [...m.root.querySelectorAll('.decisions .dlog .dstat')].map((s) => s.textContent!);
      expect(stats.length).toBeGreaterThan(2);
      for (const s of stats) expect(s).toMatch(/^open as of \d+ [A-Z][a-z]{2}/);
      expect(m.root.querySelector('.decisions .dnote')!.textContent).toContain('a later session may have settled');
      expect(m.root.querySelectorAll('.decisions time')).toHaveLength(0);
    });

    it('searches the items\' words on the server, after the typing pauses, and marks them; the board\'s own search is left alone', async () => {
      const search = vi.fn(async () => ({ results: [] }));
      const m = await mount({ search });
      await open(m);
      m.decisions.mockClear();
      type(m.root, 'brand');
      type(m.root, 'brand accent');
      expect(m.decisions).not.toHaveBeenCalled();
      await vi.waitFor(() => expect(m.decisions).toHaveBeenCalledWith({ words: 'brand accent', limit: 5000 }));
      expect(m.decisions).toHaveBeenCalledTimes(1);
      await vi.waitFor(() => expect(m.root.querySelector('.decisions .umeta')!.textContent).toContain('matching "brand accent"'));
      expect(m.root.querySelector('.decisions mark')).not.toBeNull();
      expect(search).not.toHaveBeenCalled();
      expect(m.store.query.value).toBe('');
      // words nothing matches say so, in the tab
      type(m.root, 'zzzzzz');
      await vi.waitFor(() => expect(m.root.querySelector('.decisions .uempty')!.textContent).toBe('Nothing matches those words in this tab.'));
    });

    it('opens the session of an item and closes itself, and a selected word of its text does not open it', async () => {
      const m = await mount();
      await open(m);
      const li = m.root.querySelector('.decisions .dlog > li') as HTMLElement;
      const want = (await fixtureSource().decisions({})).items.find((i) => i.question === li.querySelector('.dtext')!.textContent)!;
      const selection = vi.spyOn(globalThis, 'getSelection').mockReturnValue({ toString: () => 'some words' } as Selection);
      li.click();
      expect(m.store.selected.value).toBeNull();
      selection.mockRestore();
      (li.querySelector('.dsess') as HTMLButtonElement).click();
      await vi.waitFor(() => expect(m.store.selected.value).toBe(want.session.id));
      expect(panel(m.root)).toBeNull();
    });

    it('closes with Esc', async () => {
      const m = await mount();
      await open(m);
      window.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape' }));
      await vi.waitFor(() => expect(panel(m.root)).toBeNull());
    });

    it('starts on STILL OPEN when nothing is decided yet, and says so when nothing is logged', async () => {
      const onlyOpen: DecisionsLog = { ...logOf(1), decisions: 0, open: 1, items: logOf(1, { status: 'open', label: 'open as of 18 Nov', quote: null }).items };
      const m = await mount({ decisions: async () => onlyOpen });
      button(m.root).click();
      await vi.waitFor(() => expect(tabs(m.root)[1]!.getAttribute('aria-selected')).toBe('true'));
      unmount();
      decisionsPanel.value = false;
      const none = await mount({ decisions: async () => ({ ...logOf(0), header: 'all projects · 0 decisions, 0 open questions' }) });
      button(none.root).click();
      await vi.waitFor(() => expect(none.root.querySelector('.decisions .uempty')!.textContent).toContain('Nothing is logged yet'));
    });

    it('shows the first part of a long list and "+N MORE" opens the rest', async () => {
      const m = await mount({ decisions: async () => logOf(SHOWN + 5) });
      await open(m);
      expect(m.root.querySelectorAll('.decisions .dlog > li')).toHaveLength(SHOWN);
      const more = m.root.querySelector('.decisions .dmore button') as HTMLButtonElement;
      expect(more.textContent).toBe('+5 MORE');
      more.click();
      await vi.waitFor(() => expect(m.root.querySelectorAll('.decisions .dlog > li')).toHaveLength(SHOWN + 5));
      expect((m.root.querySelector('.decisions .dmore button') as HTMLButtonElement).textContent).toBe('SHOW LESS');
    });

    it('says how many matched but were not sent, when the server cut its list', async () => {
      const cut = { ...logOf(3), decisions: 10, more: 7 };
      const m = await mount({ decisions: async () => cut });
      await open(m);
      expect(m.root.querySelector('.decisions .unote')!.textContent).toContain('7 more matched and are not loaded');
    });

    it('says so when the engine cannot list decisions', async () => {
      const m = await mount({ decisions: async () => { throw new ApiError('HTTP 404', 404); } });
      button(m.root).click();
      await vi.waitFor(() => expect(panel(m.root)!.textContent).toContain('cannot list decisions'));
    });

    it('shows the engine\'s reason when it refuses a search, and does not blame the version', async () => {
      const base = fixtureSource();
      const m = await mount({
        decisions: async (q) => {
          if (q.words === '?') throw new ApiError('nothing to search for in those words', 400);
          return base.decisions(q);
        },
      });
      await open(m);
      type(m.root, '?');
      await vi.waitFor(() => expect(panel(m.root)!.textContent).toContain('nothing to search for in those words'));
      expect(panel(m.root)!.textContent).not.toContain('cannot list decisions');
      type(m.root, 'tokens');
      await vi.waitFor(() => expect(panel(m.root)!.textContent).not.toContain('nothing to search for'));
    });
  });
});
