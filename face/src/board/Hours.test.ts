// @vitest-environment happy-dom
import { afterEach, beforeAll, describe, expect, it, vi } from 'vitest';
import { h } from 'preact';
import type { Source } from '../api/types';
import { demoClock, emptyClock } from '../data/clockSample';
import { hintClock, tooFewClock } from '../data/clockStates';
import { fixtureSource } from '../data/fixture';
import { keepPrefsLocal } from '../prefs';
import { LOOKS } from '../testing/looks';
import { mountBoard, unmount } from '../testing/mount';
import { hoursPanel } from './Hours';
import { ApiError } from '../data/live';

describe.each(LOOKS)('$name', ({ Root }) => {
  beforeAll(() => {
    keepPrefsLocal();
    globalThis.matchMedia ??= ((q: string) => ({ matches: false, media: q, addEventListener() {}, removeEventListener() {}, addListener() {}, removeListener() {}, onchange: null, dispatchEvent: () => false })) as typeof matchMedia;
    Element.prototype.scrollIntoView ??= () => {};
    Element.prototype.scrollTo ??= () => {};
  });

  afterEach(() => {
    hoursPanel.value = false;
    unmount();
  });

  async function mount(over: Partial<Source>) {
    const { store, root } = await mountBoard(Root, { ...fixtureSource(), ...over });
    const header = (name: string) => [...root.querySelectorAll('header.hd button')].find((b) => b.textContent === name) as HTMLButtonElement;
    return { root, header, store };
  }

  const hoursText = (root: HTMLElement) => root.querySelector('.hours')!.textContent!;

  describe('the HOURS panel', () => {
    it('opens from the button, says the verdict and draws the three strips and the break chart', async () => {
      const clock = vi.fn(async () => demoClock(4));
      const { root, header } = await mount({ clock });
      expect(root.querySelector('.hours')).toBeNull();
      header('HOURS').click();
      await vi.waitFor(() => expect(root.querySelector('.hours .cdiagram')).not.toBeNull());
      expect(clock).toHaveBeenLastCalledWith(4);
      expect(root.querySelector('.hours .verdict')!.textContent).toContain('Mostly you.');
      // the engine's facts, word for word, right under the verdict
      expect([...root.querySelectorAll('.hours .verdict + .cfacts li')].map((li) => li.textContent)).toEqual(demoClock(4).facts);
      expect(hoursText(root)).toContain('12 prompts not judged yet');
      const svg = root.querySelector('.cdiagram')!;
      for (const t of ['YOU', 'THE MODEL', 'TOOL ERRORS', 'your evening']) expect(svg.textContent).toContain(t);
      // a bad band from 18 to midnight is one piece behind each of the three strips
      expect(svg.querySelectorAll('.cband')).toHaveLength(3);
      // 24 hours, three bars each at most; the hours with under 20 prompts are faint and carry a dotted cap
      expect(svg.querySelectorAll('.cbar').length).toBeGreaterThan(40);
      expect(svg.querySelectorAll('.cbar.faint').length).toBeGreaterThan(0);
      expect(svg.querySelectorAll('.ccap')).toHaveLength(svg.querySelectorAll('.cbar.faint').length);
      expect(root.querySelectorAll('.cbreak .chit')).toHaveLength(4);
      // only the by-agent table: the hour and break tables are the table view
      expect(root.querySelectorAll('.hours .ctable')).toHaveLength(1);
    });

    it('asks for another number of weeks', async () => {
      const clock = vi.fn(async () => demoClock(4));
      const { root, header } = await mount({ clock });
      header('HOURS').click();
      await vi.waitFor(() => expect(root.querySelector('.hours .cdiagram')).not.toBeNull());
      ([...root.querySelectorAll('.hours .acts button')].find((b) => b.textContent === '8 WEEKS') as HTMLButtonElement).click();
      await vi.waitFor(() => expect(clock).toHaveBeenLastCalledWith(8));
    });

    it('shows an hour in a tooltip on a key press, with the numbers in words, and lets the arrow keys move', async () => {
      const { root, header } = await mount({ clock: async () => demoClock(4) });
      header('HOURS').click();
      await vi.waitFor(() => expect(root.querySelector('.hours .cdiagram')).not.toBeNull());
      const svg = root.querySelector<HTMLElement>('.cfocus')!;
      expect(root.querySelector('.ctip')).toBeNull();
      svg.dispatchEvent(new FocusEvent('focus'));
      await vi.waitFor(() => expect(root.querySelector('.ctip b')!.textContent).toBe('00:00–01:00'));
      for (let i = 0; i < 21; i++) svg.dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowRight', bubbles: true }));
      await vi.waitFor(() => expect(root.querySelector('.ctip b')!.textContent).toBe('21:00–22:00'));
      const tip = root.querySelector('.ctip')!.textContent!;
      expect(tip).toContain('9 corrections in 66 prompts (13.6 per 100)');
      expect(tip).toContain('thinking 93% of usual (thinking signature length, median of 462)');
      expect(tip).toContain('failed in 726 calls (2.5 per 100)');
      svg.dispatchEvent(new KeyboardEvent('keydown', { key: 'Home', bubbles: true }));
      await vi.waitFor(() => expect(root.querySelector('.ctip b')!.textContent).toBe('00:00–01:00'));
      expect(root.querySelector('.ctip')!.textContent).toContain('10 prompts');
      expect(root.querySelector('.ctip')!.textContent).toContain('too few prompts to read much into');
      svg.dispatchEvent(new FocusEvent('blur'));
      await vi.waitFor(() => expect(root.querySelector('.ctip')).toBeNull());
    });

    it('has a table twin with a row for every hour and every break band', async () => {
      const { root, header } = await mount({ clock: async () => demoClock(4) });
      header('HOURS').click();
      await vi.waitFor(() => expect(root.querySelector('.hours .cdiagram')).not.toBeNull());
      (root.querySelector('.hours .ctoggle') as HTMLButtonElement).click();
      await vi.waitFor(() => expect(root.querySelector('.hours .ctable')).not.toBeNull());
      expect(root.querySelector('.cdiagram')).toBeNull();
      const tables = root.querySelectorAll('.hours .ctable');
      expect(tables).toHaveLength(3);
      expect(tables[0]!.querySelectorAll('tbody tr')).toHaveLength(24);
      expect(tables[1]!.querySelectorAll('tbody tr')).toHaveLength(4);
      expect(tables[0]!.querySelectorAll('tr.faint').length).toBeGreaterThan(0);
    });

    it('draws the usual line as a tick on every hour with thinking, and cuts a long swing at the edge with a mark', async () => {
      const c = demoClock(4);
      const hours = c.hours.map((x) => (x.h === 3 ? { ...x, think: 5_000, think_n: 100 } : x.h === 4 ? { ...x, think: 10, think_n: 100 } : x));
      const { root, header } = await mount({ clock: async () => ({ ...c, hours }) });
      header('HOURS').click();
      await vi.waitFor(() => expect(root.querySelector('.hours .cdiagram')).not.toBeNull());
      const svg = root.querySelector('.cdiagram')!;
      expect(svg.querySelectorAll('.ctick').length).toBe(hours.filter((x) => x.think !== null).length);
      expect(svg.querySelectorAll('.ccut')).toHaveLength(2);
      expect(svg.textContent).toContain('≥150%');
      expect(svg.textContent).toContain('≤50%');
    });

    it('names the bad stretch with the engine\'s part of the day, wherever it falls', async () => {
      const c = { ...demoClock(4), bad: [{ from_h: 22, to_h: 4, label: 'night' as const }] };
      const { root, header } = await mount({ clock: async () => c });
      header('HOURS').click();
      await vi.waitFor(() => expect(root.querySelector('.hours .cdiagram')).not.toBeNull());
      const labels = [...root.querySelectorAll('.cband-label')];
      expect(labels.map((l) => l.textContent)).toEqual(['your night']);
      // a band that starts near midnight keeps its label inside the picture, ending where the first piece ends
      expect(labels[0]!.getAttribute('text-anchor')).toBe('end');
    });

    it('places the names of the bad stretches by the width the browser measures on the drawn words', async () => {
      const c = { ...demoClock(4), bad: [{ from_h: 6, to_h: 8, label: 'morning' as const }, { from_h: 11, to_h: 13, label: 'afternoon' as const }] };
      const rows = (root: HTMLElement) => [...root.querySelectorAll('.cband-label')].map((l) => l.getAttribute('y'));
      const own = Object.getOwnPropertyDescriptor(SVGTextElement.prototype, 'getComputedTextLength');
      const measure = (width: number) => Object.defineProperty(SVGTextElement.prototype, 'getComputedTextLength', { configurable: true, value: () => width });
      try {
        // narrow words (ink's lower case): both names fit on the first row
        measure(85);
        const ink = await mount({ clock: async () => c });
        ink.header('HOURS').click();
        await vi.waitFor(() => expect(ink.root.querySelectorAll('.cband-label')).toHaveLength(2));
        await vi.waitFor(() => expect(rows(ink.root)).toEqual(['14', '14']));
        unmount();
        hoursPanel.value = false;
        // wide words (iris's capitals): the second name goes down a row
        measure(140);
        const iris = await mount({ clock: async () => c });
        iris.header('HOURS').click();
        await vi.waitFor(() => expect(rows(iris.root)).toEqual(['14', '36']));
      } finally {
        if (own) Object.defineProperty(SVGTextElement.prototype, 'getComputedTextLength', own);
        else Reflect.deleteProperty(SVGTextElement.prototype, 'getComputedTextLength');
      }
    });

    it('lists each agent, with a dash where it has no such signal', async () => {
      const { root, header } = await mount({ clock: async () => demoClock(4) });
      header('HOURS').click();
      await vi.waitFor(() => expect(root.querySelector('.hours .cdiagram')).not.toBeNull());
      const rows = [...root.querySelectorAll('.hours .ctable tbody tr')].map((r) => [...r.children].map((c) => c.textContent));
      expect(rows).toHaveLength(2);
      expect(rows[0]![3]).toBe('−7%');
      expect(rows[1]![0]).not.toBe('');
      expect(rows[1]!.slice(3)).toEqual(['—', '—']);
    });

    it('keeps the chart on screen while another number of weeks loads', async () => {
      let release: (c: ReturnType<typeof demoClock>) => void = () => {};
      const clock = vi.fn((w: number) => (w === 8 ? new Promise<ReturnType<typeof demoClock>>((r) => { release = r; }) : Promise.resolve(demoClock(w))));
      const { root, header } = await mount({ clock });
      header('HOURS').click();
      await vi.waitFor(() => expect(root.querySelector('.hours .cdiagram')).not.toBeNull());
      ([...root.querySelectorAll('.hours .acts button')].find((b) => b.textContent === '8 WEEKS') as HTMLButtonElement).click();
      await vi.waitFor(() => expect(clock).toHaveBeenLastCalledWith(8));
      expect(root.querySelector('.hours .cdiagram')).not.toBeNull();
      expect(hoursText(root)).not.toContain('Loading');
      release(demoClock(8));
    });

    it('says why corrections are zero when they are not judged', async () => {
      const off = { ...tooFewClock(), judging: 'off' as const, judging_reason: '[clock] llm is off' };
      const { root, header } = await mount({ clock: async () => off });
      header('HOURS').click();
      await vi.waitFor(() => expect(hoursText(root)).toContain('Corrections are not being judged: [clock] llm is off.'));
    });

    it('says it above the chart, and no longer counts prompts as waiting for the nightly pass, when old corrections remain', async () => {
      const { root, header } = await mount({ clock: async () => ({ ...demoClock(4), judging: 'off' as const, judging_reason: '[clock] llm is off' }) });
      header('HOURS').click();
      await vi.waitFor(() => expect(root.querySelector('.hours .cdiagram')).not.toBeNull());
      expect(hoursText(root)).toContain('Corrections are not being judged: [clock] llm is off.');
      expect(hoursText(root)).not.toContain('not judged yet');
    });

    it('says plainly that there is not enough data, with the counts, and draws no chart', async () => {
      const { root, header } = await mount({ clock: async () => tooFewClock() });
      header('HOURS').click();
      await vi.waitFor(() => expect(root.querySelector('.hours .state')).not.toBeNull());
      expect(hoursText(root)).toContain('Not enough data yet: 120 prompts, 6 corrections.');
      // too few for a verdict can still be enough for the average
      expect(root.querySelector('.hours .state + .cfacts li')!.textContent).toBe('You correct about 1 in 20 prompts: 5 per 100 (6 of 120).');
      expect(root.querySelector('.cdiagram')).toBeNull();
    });

    it('says plainly that nothing is recorded yet', async () => {
      const { root, header } = await mount({ clock: async () => emptyClock(4) });
      header('HOURS').click();
      await vi.waitFor(() => expect(root.querySelector('.hours .state')).not.toBeNull());
      expect(hoursText(root)).toContain('Nothing recorded yet');
      expect(root.querySelector('.cdiagram')).toBeNull();
    });

    it('says it is off when the clock is switched off', async () => {
      const { root, header } = await mount({ clock: async () => ({ ...demoClock(4), enabled: false, facts: [] }) });
      header('HOURS').click();
      await vi.waitFor(() => expect(hoursText(root)).toContain('The steering clock is off'));
      // the panel says how to switch it on, since the switch is not in Settings
      expect(hoursText(root)).toContain('then run eye restart');
      expect(root.querySelector('.hours .cfacts')).toBeNull();
    });

    it('is calm when the engine has no clock: not available in this version', async () => {
      const { root, header } = await mount({ clock: async () => { throw new ApiError('not found', 404); } });
      header('HOURS').click();
      await vi.waitFor(() => expect(hoursText(root)).toContain('Not available in this version'));
      expect(root.querySelector('.cdiagram')).toBeNull();
    });

    it('names the agent whose calls the tool strip shows', async () => {
      const { root, header } = await mount({ clock: async () => demoClock(4) });
      header('HOURS').click();
      await vi.waitFor(() => expect(root.querySelector('.hours .cdiagram')).not.toBeNull());
      expect(root.querySelector('.hours .cdiagram')!.textContent).toMatch(/TOOL ERRORS · \S+'s failed calls per 100/);
    });

    it('says what went wrong when the clock fails for any other reason', async () => {
      const { root, header } = await mount({ clock: async () => { throw new ApiError('database is locked', 500); } });
      header('HOURS').click();
      await vi.waitFor(() => expect(hoursText(root)).toContain('Could not load the hours: database is locked'));
      expect(hoursText(root)).not.toContain('Not available in this version');
    });

    it('closes on Esc without closing what is under it', async () => {
      const { root, header } = await mount({ clock: async () => demoClock(4) });
      header('HOURS').click();
      await vi.waitFor(() => expect(root.querySelector('.hours')).not.toBeNull());
      document.body.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }));
      await vi.waitFor(() => expect(root.querySelector('.hours')).toBeNull());
    });
  });

  describe('the hint on HOURS', () => {
    // the longest hint the engine words (a break's, at the biggest ratio)
    const LONG = 'An hour or more since a break: your corrections usually run 9.9x now.';
    const hinted = (text: string) => async () => {
      const c = hintClock();
      return { ...c, now: { ...c.now, hint: { text, offer: true } } };
    };
    const hoursButton = (root: HTMLElement) => [...root.querySelectorAll<HTMLButtonElement>('header.hd button')].find((b) => b.textContent === 'HOURS')!;
    const waitForMark = (root: HTMLElement) => vi.waitFor(() => expect(root.querySelector('header.hd .btn.hinted .hmark')).not.toBeNull());
    const describedBy = 'When you steer well or badly, and whether it is you or the model';

    it('is a small mark on HOURS while the clock has a hint: no box and no text in the header', async () => {
      const plain = await mount({ clock: async () => demoClock(4) });
      await new Promise((r) => setTimeout(r, 20));
      const before = plain.root.querySelectorAll('header.hd > *').length;
      const { root } = await mount({ clock: hinted(LONG) });
      await waitForMark(root);
      expect(root.querySelector('.hourhint')).toBeNull();
      expect(hoursButton(root).textContent).toBe('HOURS');
      expect(root.querySelector('header.hd')!.textContent).not.toContain('An hour or more');
      // nothing was added to the row, so nothing can change its width
      expect(root.querySelectorAll('header.hd > *')).toHaveLength(before);
    });

    it('puts its words in the tooltip and the accessible name of HOURS', async () => {
      const { root } = await mount({ clock: hinted(LONG) });
      await waitForMark(root);
      const b = hoursButton(root);
      expect(b.title).toBe(`HOURS: ${LONG}`);
      expect(b.getAttribute('aria-label')).toBe(`HOURS: ${LONG}`);
      expect(b.getAttribute('aria-haspopup')).toBe('dialog');
    });

    it('opens HOURS with the whole hint as its first line, above the title', async () => {
      const { root } = await mount({ clock: hinted(LONG) });
      await waitForMark(root);
      hoursButton(root).click();
      await vi.waitFor(() => expect(root.querySelector('.hours .hhint')).not.toBeNull());
      const line = root.querySelector('.hours .hhint')!;
      expect(line.textContent).toBe(LONG);
      expect(root.querySelector('.hours header.dh')!.firstElementChild!.firstElementChild).toBe(line);
      expect(root.querySelector('.hours h2')!.textContent).toBe('Hours');
    });

    it('shows the hint over a clock with too little data too', async () => {
      const c = tooFewClock();
      const { root } = await mount({ clock: async () => ({ ...c, hints: true, now: { ...c.now, hint: { text: LONG, offer: false } } }) });
      await waitForMark(root);
      hoursButton(root).click();
      await vi.waitFor(() => expect(root.querySelector('.hours .hhint')!.textContent).toBe(LONG));
      expect(hoursText(root)).toContain('Not enough data yet');
    });

    it('is not there when hints are off or the clock has none: no mark, the plain tooltip, no line in the panel', async () => {
      for (const clock of [async () => demoClock(4), async () => ({ ...hintClock(), hints: false })]) {
        const { root } = await mount({ clock });
        await new Promise((r) => setTimeout(r, 20));
        const b = hoursButton(root);
        expect(root.querySelector('.hmark')).toBeNull();
        expect(root.querySelector('.hourhint')).toBeNull();
        expect(b.classList.contains('hinted')).toBe(false);
        expect(b.title).toBe(describedBy);
        expect(b.hasAttribute('aria-label')).toBe(false);
        b.click();
        await vi.waitFor(() => expect(root.querySelector('.hours')).not.toBeNull());
        expect(root.querySelector('.hours .hhint')).toBeNull();
        b.click();
        await vi.waitFor(() => expect(root.querySelector('.hours')).toBeNull());
      }
    });
  });
});
