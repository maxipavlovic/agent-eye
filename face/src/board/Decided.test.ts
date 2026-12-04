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
  const open = async (title: RegExp, section: string | null = '#decided') => {
    const m = await mountBoard(Root, fixtureSource(true), (root) => sampleCards(root));
    m.$$('.card').find((c) => title.test(text(c)))!.click();
    await vi.waitFor(() => expect(m.$('.page .qmove')).not.toBeNull());
    if (section) await vi.waitFor(() => expect(m.$(`.page ${section}`)).not.toBeNull());
    else await new Promise((r) => setTimeout(r, 200));
    return m;
  };

  describe('DECIDED and STILL OPEN in the panel', () => {
    it('are one folded line each with their number, until opened', async () => {
      const m = await open(/Add dark mode to the checkout/);
      const decided = m.$('.page #decided')!;
      expect(text(decided.querySelector('h4'))).toContain('DECIDED');
      expect(text(decided.querySelector('.fsum'))).toBe('4');
      expect(decided.querySelector('.dfound')).toBeNull();
      const still = m.$('.page #stillopen')!;
      expect(text(still.querySelector('h4'))).toContain('STILL OPEN');
      expect(text(still.querySelector('.fsum'))).toBe('2');
      expect(still.querySelector('.dfound')).toBeNull();
    });

    it('list the decisions newest first, each with its day, its status when it is not a yes, and your words under it', async () => {
      const m = await open(/Add dark mode to the checkout/);
      m.$<HTMLButtonElement>('.page #decided .fhead')!.click();
      await vi.waitFor(() => expect(m.$('.page #decided .dfound')).not.toBeNull());
      const rows = m.$$('.page #decided .dfound li');
      expect(rows.map((r) => text(r.querySelector('b')))).toEqual([
        'Add a per-user theme preference pagerejected',
        'Follow the system setting for the toggledeferred',
        'Payment form borders stay as they are',
        'Dark mode uses the brand accent, not a new colour',
      ]);
      // an accepted decision needs no word: the section is called DECIDED
      expect(rows.map((r) => text(r.querySelector('.dstat')))).toEqual(['rejected', 'deferred', '', '']);
      expect(rows.map((r) => text(r.querySelector('.dquote')))).toEqual([
        'no, a toggle is enough',
        'decide later, after the first release',
        'finance asked for the borders',
        'keep the brand accent, no new colour',
      ]);
      expect(rows.every((r) => /^\d{1,2} [A-Z][a-z]{2}$/.test(text(r.querySelector('time'))))).toBe(true);
      expect(rows.map((r) => r.className)).toEqual(['rejected', 'deferred', 'accepted', 'accepted']);
    });

    it('list the questions that are open, with the day they were last seen open and the words that raise them', async () => {
      const m = await open(/Add dark mode to the checkout/, '#stillopen');
      m.$<HTMLButtonElement>('.page #stillopen .fhead')!.click();
      await vi.waitFor(() => expect(m.$('.page #stillopen .dfound')).not.toBeNull());
      const rows = m.$$('.page #stillopen .dfound li');
      expect(rows.map((r) => text(r.querySelector('b')))).toEqual(['Ship dark mode behind a flag?', 'Who tests the contrast in the payment form?']);
      expect(rows.map((r) => text(r.querySelector('.dquote')))).toEqual(['Should we ship it behind a flag?', 'who checks the contrast on the payment form']);
      // it says what the date means
      expect(text(m.$('.page #stillopen .dnote'))).toContain('Open as of the date shown');
    });

    it('open by themselves, with the words marked, when the search matched a decision or a question', async () => {
      const m = await open(/Add dark mode to the checkout/);
      expect(m.$('.page #decided .dfound')).toBeNull();
      m.store.search('borders');
      await vi.waitFor(() => expect(m.$('.page #decided .dfound')).not.toBeNull());
      expect(m.$$('.page #decided .dfound mark').map(text)).toEqual(['borders', 'borders']);
      // the questions hold no such word: they stay folded
      expect(m.$('.page #stillopen .dfound')).toBeNull();
    });

    it('are not there for a session the pass has not read', async () => {
      const m = await open(/Upgrade the date library/, null);
      expect(m.$('.page #decided')).toBeNull();
      expect(m.$('.page #stillopen')).toBeNull();
    });

    it('leave out a question that was settled, and each is there only when it has something to list', async () => {
      // the dark mode card holds three questions, one of them resolved
      const dark = await open(/Add dark mode to the checkout/, '#stillopen');
      expect(text(dark.$('.page #stillopen .fsum'))).toBe('2');
      dark.$<HTMLButtonElement>('.page #stillopen .fhead')!.click();
      await vi.waitFor(() => expect(dark.$('.page #stillopen .dfound')).not.toBeNull());
      expect(text(dark.$('.page #stillopen'))).not.toContain('Which browsers');
      unmount();
      // the retry card has questions and no decisions
      const retry = await open(/Review the retry policy for webhooks/, '#stillopen');
      expect(retry.$('.page #decided')).toBeNull();
      expect(text(retry.$('.page #stillopen .fsum'))).toBe('2');
    });
  });

  describe('the questions still open in Needs you', () => {
    it("are a line under the card's next step in the panel, in the engine's words", async () => {
      const m = await open(/Review the retry policy for webhooks/, '#stillopen');
      expect(text(m.$('.page .qopen'))).toBe('2 questions still open');
    });

    it('add nothing to the card on the board', async () => {
      const m = await open(/Review the retry policy for webhooks/, '#stillopen');
      const card = m.$$('.card').find((c) => /Review the retry policy for webhooks/.test(text(c)))!;
      expect(card.textContent).not.toContain('still open');
      expect(card.querySelector('.qopen')).toBeNull();
    });

    it('are not said for a card that has none', async () => {
      const m = await open(/Fix the flaky login test/, null);
      expect(m.$('.page .qopen')).toBeNull();
    });
  });
});
