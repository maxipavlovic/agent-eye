// @vitest-environment happy-dom
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from 'vitest';
import { fixtureSource } from '../data/fixture';
import { keepPrefsLocal } from '../prefs';
import { LOOKS } from '../testing/looks';
import { mountBoard, sampleCards, unmount } from '../testing/mount';
import { resetFolds } from './Sections';

describe.each(LOOKS)('$name', ({ Root }) => {
  beforeAll(() => {
    keepPrefsLocal();
    globalThis.matchMedia ??= ((q: string) => ({ matches: false, media: q, addEventListener() {}, removeEventListener() {}, addListener() {}, removeListener() {}, onchange: null, dispatchEvent: () => false })) as typeof matchMedia;
    Element.prototype.scrollIntoView ??= () => {};
    Element.prototype.scrollTo ??= () => {};
  });
  beforeEach(() => { localStorage.clear(); resetFolds(); });
  afterEach(() => {
    unmount();
    document.body.innerHTML = '';
  });

  const text = (e: Element | null | undefined) => e?.textContent ?? '';
  // the panel shows the board's card at once and the full card when it arrives
  const open = async (title: RegExp, section: string | null = '#asked') => {
    const m = await mountBoard(Root, fixtureSource(true), (root) => sampleCards(root));
    m.$$('.card').find((c) => title.test(text(c)))!.click();
    await vi.waitFor(() => expect(m.$('.page .qmove')).not.toBeNull());
    if (section) await vi.waitFor(() => expect(m.$(`.page ${section}`)).not.toBeNull());
    else await new Promise((r) => setTimeout(r, 200));
    return m;
  };

  describe('ASKED & ANSWERED in the panel', () => {
    it('is one folded line with the number of questions, until it is opened', async () => {
      const m = await open(/Add dark mode to the checkout/);
      const sec = m.$('.page #asked')!;
      expect(text(sec.querySelector('h4'))).toContain('ASKED & ANSWERED');
      expect(text(sec.querySelector('.fsum'))).toBe('4');
      expect(sec.querySelector('.dasked')).toBeNull();
    });

    it('lists the questions newest first, each with what you picked and your note', async () => {
      const m = await open(/Add dark mode to the checkout/);
      m.$<HTMLButtonElement>('.page #asked .fhead')!.click();
      await vi.waitFor(() => expect(m.$('.page #asked .dasked')).not.toBeNull());
      const rows = m.$$('.page #asked .dasked li');
      expect(rows.map((r) => text(r.querySelector('b')))).toEqual([
        'Ship dark mode behind a flag?',
        'Should the toggle follow the system setting?',
        'How should the payment form handle contrast?',
        'Which colours should the dark theme keep from the light one?',
      ]);
      expect(rows.map((r) => text(r.querySelector('.qpick')))).toEqual([
        'no answer yet',
        'turned down',
        'Raise the error text, keep the field borders',
        'Brand accent; Error red',
      ]);
      // what you typed shows beside the pick, and only where there is one
      expect(rows.map((r) => text(r.querySelector('.qnote')))).toEqual(['', 'decide later', 'finance asked for the borders', '']);
      // the state is the row's class, so the style can tell a pick from "no answer yet"
      expect(rows.map((r) => r.className)).toEqual(['open', 'declined', 'answered', 'answered']);
      expect(rows.every((r) => /^\d{1,2} [A-Z][a-z]{2}$/.test(text(r.querySelector('time'))))).toBe(true);
    });

    it('opens by itself, with the words marked, when the search matched a question or an answer', async () => {
      const m = await open(/Add dark mode to the checkout/);
      expect(m.$('.page #asked .dasked')).toBeNull();
      // the panel marks the words of the search that opened it
      m.store.search('borders');
      await vi.waitFor(() => expect(m.$('.page #asked .dasked')).not.toBeNull());
      expect(m.$$('.page #asked .dasked mark').map(text)).toEqual(['borders', 'borders']);
    });

    it('is not there for a session that asked nothing', async () => {
      const m = await open(/Upgrade the date library/, null);
      expect(m.$('.page #asked')).toBeNull();
    });
  });
});
