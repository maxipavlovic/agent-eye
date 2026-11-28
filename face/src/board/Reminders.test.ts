// @vitest-environment happy-dom
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from 'vitest';
import type { Source } from '../api/types';
import { fixtureSource } from '../data/fixture';
import { keepPrefsLocal } from '../prefs';
import { LOOKS } from '../testing/looks';
import { mountBoard, sampleCards, unmount } from '../testing/mount';
import { dateValue } from './DatePick';
import { remindForm } from './Remind';
import { resetFolds } from './Sections';

const key = (k: string) => document.body.dispatchEvent(new KeyboardEvent('keydown', { key: k, bubbles: true }));
const card = (root: HTMLElement, lane: string, title: string) =>
  [...root.querySelectorAll<HTMLElement>(`.c-${lane} .card`)].find((c) => c.textContent?.includes(title))!;

describe.each(LOOKS)('$name', ({ Root }) => {
  beforeAll(() => {
    keepPrefsLocal();
    // happy-dom has no layout; these only need to exist.
    Element.prototype.scrollIntoView ??= () => {};
    Element.prototype.scrollTo ??= () => {};
  });
  beforeEach(() => { localStorage.clear(); resetFolds(); });
  afterEach(() => {
    unmount();
    remindForm.value = null;
    document.body.innerHTML = '';
  });

  /** Draws the board over the sample data and waits until `ready` holds (default: the cards are there). */
  const mount = (src: Source = fixtureSource(), ready: (root: HTMLElement) => void = sampleCards) => mountBoard(Root, src, ready);

  describe('reminders', () => {
    it('puts a due card first in Needs you, its reason on the YOU line and a clock beside the ! tab', async () => {
      const { $$ } = await mount();
      const first = $$('.c-needs_you .card')[0]!;
      expect(first.textContent).toContain('Cache the product list');
      expect(first.querySelector('.next')!.textContent).toBe("YOUcheck on this: Dana's CDN rule");
      expect(first.querySelector('.next .chip.you.hot')).not.toBeNull();
      expect([...first.querySelectorAll('.tabs > .tab')].map((t) => t.className)).toEqual(['tab clock', 'tab need']);
      expect(first.querySelector('.tab.clock')!.getAttribute('title')).toMatch(/^Reminder due: .+ · Dana's CDN rule$/);
      // the YOU line says why; no second line for the time
      expect(first.querySelector('.when')).toBeNull();
    });

    it('marks a card with a reminder set by a clock tab only, the lines as on any other card', async () => {
      const { root } = await mount();
      const c = card(root, 'waiting', 'Move the state bucket');
      expect(c.querySelector('.tabs .tab.clock')!.getAttribute('title')).toMatch(/^Reminder: .+ · Sam's approval$/);
      expect(c.querySelector('.tabs .tab:not(.clock)')).toBeNull();
      expect([...c.children].map((e) => e.className)).toEqual(['tabs', 'meta', 'top', 'next', 'when']);
      expect(c.querySelector('.when b')!.textContent).toMatch(/^(Today|Tomorrow) \d{1,2}:\d\d$/);
      expect(c.querySelector('.when .wn')!.textContent).toBe(" · Sam's approval");
      expect(card(root, 'waiting', 'Add rate limits').querySelector('.tabs')).toBeNull();
    });

    it('gives an idea the clock tab and the time in words', async () => {
      const { root } = await mount();
      const c = card(root, 'ideas', 'Migration guide');
      expect(c.classList.contains('clock')).toBe(true);
      expect(c.querySelector('.tabs .tab.clock')!.getAttribute('title')).toMatch(/^Reminder: .+/);
      expect(c.querySelector('.when b')!.textContent).toMatch(/\d{1,2}:\d\d$/);
    });

    it('lets a row show the time under its title', async () => {
      const { root } = await mount();
      const r = card(root, 'paused', 'on-call handbook');
      expect(r.querySelector('.tw .when b')!.textContent).toMatch(/\d{1,2}:\d\d$/);
      expect(r.querySelector('.when .wn')).toBeNull();
    });

    it('pulses the border of the card whose session waits for your answer, and no other', async () => {
      const { root, $$ } = await mount();
      const asking = $$('.card.ask');
      expect(asking).toHaveLength(1);
      expect(asking[0]!.textContent).toContain('Upgrade the date library');
      expect(asking[0]!.querySelector('.chip.now')).not.toBeNull();
      expect(card(root, 'needs_you', 'Replace the staging queue').classList.contains('ask')).toBe(false);
    });

    it('sets a reminder from the menu, and clearing is offered once one is set', async () => {
      const { root, $, $$, store } = await mount();
      const open = (title: string) => {
        card(root, 'paused', title).dispatchEvent(new MouseEvent('contextmenu', { bubbles: true, cancelable: true, clientX: 200, clientY: 200 }));
        return vi.waitFor(() => expect($('.ctx')).not.toBeNull());
      };
      await open('Changelog generator');
      expect($$('.ctx button').map((b) => b.textContent)).not.toContain('CLEAR REMINDER');
      $$('.ctx button').find((b) => b.textContent === 'TOMORROW 9:00')!.click();
      await vi.waitFor(() => expect(store.toasts.value.some((t) => t.text.startsWith('Reminder set: tomorrow 9:00'))).toBe(true));
      await vi.waitFor(() => expect(card(root, 'paused', 'Changelog generator').querySelector('.when')!.getAttribute('title')).toBe('Reminder: tomorrow 9:00'));
      await open('Changelog generator');
      $$('.ctx button').find((b) => b.textContent === 'CLEAR REMINDER')!.click();
      await vi.waitFor(() => expect(card(root, 'paused', 'Changelog generator').querySelector('.when')).toBeNull());
    });

    const openForm = async (root: HTMLElement, $: (s: string) => HTMLElement | null, $$: (s: string) => HTMLElement[]) => {
      card(root, 'paused', 'Changelog generator').dispatchEvent(new MouseEvent('contextmenu', { bubbles: true, cancelable: true, clientX: 200, clientY: 200 }));
      await vi.waitFor(() => expect($('.ctx')).not.toBeNull());
      $$('.ctx button').find((b) => b.textContent === 'PICK A DATE…')!.click();
      await vi.waitFor(() => expect($('form.modal .dpgrid')).not.toBeNull());
      return $('form.modal') as HTMLFormElement;
    };

    it('picks a day in the ink month and a typed time, and sends them as words', async () => {
      const remind = vi.fn(fixtureSource().remind);
      const { root, $, $$ } = await mount({ ...fixtureSource(), remind });
      const f = await openForm(root, $, $$);
      expect(f.querySelector('input[type="date"], input[type="time"]')).toBeNull();
      f.querySelector<HTMLButtonElement>('[aria-label="Next month"]')!.click();
      await vi.waitFor(() => expect([...f.querySelectorAll('.dpgrid button')].some((b) => b.textContent === '4' && !(b as HTMLButtonElement).disabled)).toBe(true));
      [...f.querySelectorAll<HTMLButtonElement>('.dpgrid button')].find((b) => b.textContent === '4')!.click();
      const time = f.querySelector<HTMLInputElement>('#remind-time')!;
      expect(f.querySelector('label[for="remind-time"]')?.textContent).toBe('TIME');
      time.value = '1430';
      time.dispatchEvent(new Event('input', { bubbles: true }));
      (f.elements.namedItem('note') as HTMLInputElement).value = 'before the freeze';
      f.dispatchEvent(new Event('submit', { bubbles: true, cancelable: true }));
      await vi.waitFor(() => expect(remind).toHaveBeenCalled());
      const d = new Date();
      d.setDate(1);
      d.setMonth(d.getMonth() + 1);
      d.setDate(4);
      expect(remind.mock.calls[0]![1]).toEqual({ when: `${dateValue(d)} 14:30`, note: 'before the freeze' });
      await vi.waitFor(() => expect($('form.modal')).toBeNull());
    });

    it('keeps the form open and says why when the time does not read', async () => {
      const remind = vi.fn(fixtureSource().remind);
      const { root, $, $$ } = await mount({ ...fixtureSource(), remind });
      const f = await openForm(root, $, $$);
      const time = f.querySelector<HTMLInputElement>('#remind-time')!;
      time.value = '25:00';
      time.dispatchEvent(new Event('input', { bubbles: true }));
      f.dispatchEvent(new Event('submit', { bubbles: true, cancelable: true }));
      await vi.waitFor(() => expect(f.querySelector('[role="alert"]')!.textContent).toBe('Write the time as HH:MM, 24 h, e.g. 14:30.'));
      expect(time.getAttribute('aria-invalid')).toBe('true');
      expect(remind).not.toHaveBeenCalled();
      key('Escape');
      await vi.waitFor(() => expect($('form.modal')).toBeNull());
    });

    it('gives focus back to the PICK A DATE button when the form closes, by Esc, CANCEL or the scrim', async () => {
      const { root, $, $$ } = await mount();
      card(root, 'paused', 'Changelog generator').click();
      await vi.waitFor(() => expect($('.page #reminder .fhead')).not.toBeNull());
      $<HTMLButtonElement>('#reminder .fhead')!.click();
      await vi.waitFor(() => expect($$('.page .acts .btn').some((b) => b.textContent === 'PICK A DATE…')).toBe(true));
      const opener = $$('.page .acts .btn').find((b) => b.textContent === 'PICK A DATE…')!;
      for (const close of [() => key('Escape'), () => $$('form.modal .btn').find((b) => b.textContent === 'CANCEL')!.click(), () => ($('form.modal')!.previousElementSibling as HTMLElement).click()]) {
        opener.focus();
        opener.click();
        await vi.waitFor(() => expect($('form.modal .dpgrid')).not.toBeNull());
        close();
        await vi.waitFor(() => expect($('form.modal')).toBeNull());
        expect(document.activeElement).toBe(opener);
      }
    });

    it('switches the desktop notice for every reminder, and hides the switch where there is none', async () => {
      const set = vi.fn(fixtureSource().setRemindSettings);
      const { root, $, $$, store } = await mount({ ...fixtureSource(), setRemindSettings: set });
      const f = await openForm(root, $, $$);
      await vi.waitFor(() => expect(f.querySelector('.notice')).not.toBeNull());
      const on = () => [...f.querySelectorAll<HTMLButtonElement>('.notice button')].find((b) => b.getAttribute('aria-pressed') === 'true')!.textContent;
      expect(on()).toBe('OFF');
      [...f.querySelectorAll<HTMLButtonElement>('.notice button')].find((b) => b.textContent === 'ON')!.click();
      await vi.waitFor(() => expect(on()).toBe('ON'));
      expect(set).toHaveBeenCalledWith({ notify: true });
      expect(store.notice.value).toEqual({ notify: true, available: true });
      expect(f.querySelector('.nhint')!.textContent).toBe('Applies to every reminder on this computer.');

      for (const settings of [async () => ({ notify: false, available: false }), async () => { throw new Error('HTTP 404'); }]) {
        unmount();
        const m = await mount({ ...fixtureSource(), remindSettings: settings });
        const g = await openForm(m.root, m.$, m.$$);
        await new Promise((r) => setTimeout(r, 80));
        expect(g.querySelector('.notice')).toBeNull();
        expect(m.store.toasts.value).toHaveLength(0);
      }
    });

    it('shows the reminder in the panel with a way to change or clear it', async () => {
      const { root, $, $$ } = await mount();
      card(root, 'needs_you', 'Cache the product list').click();
      await vi.waitFor(() => expect($('.page #reminder .fhead')).not.toBeNull());
      // folded with the details, with what is set in its heading
      expect($('#reminder .fsum')!.textContent).toMatch(/^Due .+ · Dana's CDN rule$/);
      $<HTMLButtonElement>('#reminder .fhead')!.click();
      await vi.waitFor(() => expect($('#reminder .notes')).not.toBeNull());
      const sec = $('#reminder')!;
      expect(sec.querySelector('.notes')!.textContent).toMatch(/^Due .+ · Dana's CDN rule$/);
      expect($$('.page .acts .btn').map((b) => b.textContent)).toEqual(expect.arrayContaining(['TOMORROW 9:00', 'PICK A DATE…', 'CLEAR']));
    });

    it('says in plain words that a card has no reminder and what setting one does', async () => {
      const { root, $, $$ } = await mount();
      card(root, 'needs_you', 'Upgrade the date library').click();
      await vi.waitFor(() => expect($('.page #reminder .fhead')).not.toBeNull());
      $<HTMLButtonElement>('#reminder .fhead')!.click();
      await vi.waitFor(() => expect($('#reminder .notes')).not.toBeNull());
      const sec = $('#reminder')!;
      expect([...sec.querySelectorAll(':scope > p')].map((p) => p.textContent)).toEqual(['No reminder.', 'eye moves this card to Needs you at the time you pick.']);
      expect([...sec.querySelectorAll('.btn')].map((b) => b.textContent)).not.toContain('CLEAR');
    });
  });
});
