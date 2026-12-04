// @vitest-environment happy-dom
import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from 'vitest';
import type { Source, TidyPlanInput } from '../api/types';
import { fixtureSource } from '../data/fixture';
import { keepPrefsLocal } from '../prefs';
import { LOOKS } from '../testing/looks';
import { mountBoard, unmount } from '../testing/mount';
import { nightPanel } from './Night';
import { resetFolds } from './Sections';
import { APPLY_TEXT, tidyState, UNDO_TEXT } from './Tidy';

describe('tidyState', () => {
  it('says where a tidy stands in a few words, and nothing for a run that has no result yet', () => {
    expect(tidyState(undefined)).toBeNull();
    const t = { state: 'proposed' } as never;
    expect(tidyState(t)).toBe('result ready');
    expect(tidyState({ state: 'waiting' } as never)).toBeNull();
    expect(tidyState({ state: 'live_changed' } as never)).toBe('memory changed since');
  });
});

describe.each(LOOKS)('$name', ({ Root }) => {
  beforeAll(() => {
    keepPrefsLocal();
    Element.prototype.scrollIntoView ??= () => {};
    Element.prototype.scrollTo ??= () => {};
  });
  beforeEach(() => { localStorage.clear(); resetFolds(); nightPanel.value = false; });
  afterEach(() => {
    unmount();
    document.body.innerHTML = '';
  });

  /** The demo board, with the tidy calls recorded. */
  async function mount() {
    const base = fixtureSource(true);
    const calls: string[] = [];
    const plans: TidyPlanInput[] = [];
    const src: Source = {
      ...base,
      tidyPlan: (i) => { plans.push(i); calls.push('plan'); return base.tidyPlan(i); },
      tidyDiff: (id) => { calls.push(`diff ${id}`); return base.tidyDiff(id); },
      tidyApply: (id) => { calls.push(`apply ${id}`); return base.tidyApply(id); },
      tidyUndo: (id, even) => { calls.push(`undo ${id} ${even}`); return base.tidyUndo(id, even); },
    };
    const m = await mountBoard(Root, src);
    return { ...m, calls, plans };
  }

  const button = (el: Element, label: string | RegExp) =>
    [...el.querySelectorAll('button')].find((b) => (typeof label === 'string' ? b.textContent === label : label.test(b.textContent ?? '')));
  const text = (el: Element | null) => el?.textContent ?? '';

  /** Opens the card of the demo's finished tidy and its folded NIGHT RUN section. */
  async function review(m: Awaited<ReturnType<typeof mount>>) {
    const card = m.$$('.card').filter((c) => c.querySelector('.tab.night'))[1]!;
    card.click();
    await vi.waitFor(() => expect(m.$('.page .nline')).not.toBeNull());
    button(m.$('.nline')!, 'REVIEW')!.click();
    await vi.waitFor(() => expect(m.$('.nrun')).not.toBeNull());
  }

  describe('the NIGHT RUN section of a tidy', () => {
    it('says the state in one line, and shows the engine\'s sentences, not numbers of its own', async () => {
      const m = await mount();
      const card = m.$$('.card').filter((c) => c.querySelector('.tab.night'))[1]!;
      card.click();
      await vi.waitFor(() => expect(m.$('.page .nline')).not.toBeNull());
      expect(text(m.$('.nline'))).toBe('NIGHT RUNDone · result ready · 12 minREVIEW');
      button(m.$('.nline')!, 'REVIEW')!.click();
      await vi.waitFor(() => expect(m.$('.nrun')).not.toBeNull());
      const lines = [...m.$$('.nreport.tidy li')].map((l) => l.textContent);
      expect(lines[0]).toBe('Index: 139 → 96 lines, 18.9 KB → 13.1 KB (77% → 54% of the limit).');
      expect(lines.some((l) => l?.includes('project-billing-notes.md and project-billing-reconciliation.md'))).toBe(true);
      // a worktree run's buttons are not here, and nothing holds memory text until SHOW DIFF
      const sec = m.$('.nrun')!.parentElement!;
      for (const b of ['RESUME', 'OPEN FOLDER', 'BRING INTO MY REPO']) expect(button(sec, b)).toBeUndefined();
      expect(m.$('pre[aria-label="Diff"]')).toBeNull();
      expect(text(sec)).toContain('A copy of your memory (the real folder was fully locked)');
      expect(text(sec)).not.toContain('Branch');
    });

    it('SHOW DIFF asks for the diff only when pressed, and HIDE DIFF puts it away', async () => {
      const m = await mount();
      await review(m);
      expect(m.calls).not.toContain('diff 2');
      button(m.$('.page')!, 'SHOW DIFF')!.click();
      await vi.waitFor(() => expect(m.$('pre[aria-label="Diff"]')).not.toBeNull());
      expect(m.calls).toContain('diff 2');
      expect(text(m.$('pre[aria-label="Diff"]'))).toContain('--- MEMORY.md (changed)');
      button(m.$('.page')!, 'HIDE DIFF')!.click();
      await vi.waitFor(() => expect(m.$('pre[aria-label="Diff"]')).toBeNull());
    });

    it('APPLY asks first, and only YES applies; the section then offers UNDO instead', async () => {
      const m = await mount();
      await review(m);
      const page = m.$('.page')!;
      button(page, 'APPLY')!.click();
      await vi.waitFor(() => expect(m.$('[role=alertdialog]')).not.toBeNull());
      expect(text(m.$('[role=alertdialog]'))).toContain(APPLY_TEXT);
      button(m.$('[role=alertdialog]')!, 'CANCEL')!.click();
      await vi.waitFor(() => expect(m.$('[role=alertdialog]')).toBeNull());
      expect(m.calls).not.toContain('apply 2');
      button(m.$('.page')!, 'APPLY')!.click();
      await vi.waitFor(() => expect(m.$('[role=alertdialog]')).not.toBeNull());
      button(m.$('[role=alertdialog]')!, 'YES')!.click();
      await vi.waitFor(() => expect(button(m.$('.page')!, 'UNDO')).toBeDefined());
      expect(m.calls).toContain('apply 2');
      expect(button(m.$('.page')!, 'APPLY')).toBeUndefined();
      expect(text(m.$('.nreport.tidy'))).toContain('Applied ');
    });

    it('UNDO asks, and offers to go on when the memory changed since', async () => {
      const m = await mount();
      await review(m);
      button(m.$('.page')!, 'APPLY')!.click();
      await vi.waitFor(() => expect(m.$('[role=alertdialog]')).not.toBeNull());
      button(m.$('[role=alertdialog]')!, 'YES')!.click();
      await vi.waitFor(() => expect(button(m.$('.page')!, 'UNDO')).toBeDefined());
      button(m.$('.page')!, 'UNDO')!.click();
      await vi.waitFor(() => expect(m.$('[role=alertdialog]')).not.toBeNull());
      expect(text(m.$('[role=alertdialog]'))).toContain(UNDO_TEXT);
      button(m.$('[role=alertdialog]')!, 'EVEN IF IT CHANGED')!.click();
      await vi.waitFor(() => expect(text(m.$('[role=alertdialog]'))).toContain('kept in a backup of its own'));
      button(m.$('[role=alertdialog]')!, 'YES')!.click();
      await vi.waitFor(() => expect(m.calls).toContain('undo 2 true'));
    });

    it('DISCARD asks about the copy of the memory, not about a branch', async () => {
      const m = await mount();
      await review(m);
      button(m.$('.page')!, 'DISCARD')!.click();
      await vi.waitFor(() => expect(m.$('[role=alertdialog]')).not.toBeNull());
      const q = text(m.$('[role=alertdialog]'));
      expect(q).toContain('Your memory itself is not touched');
      expect(q).not.toContain('branch');
    });
  });

  describe('TIDY MEMORY TONIGHT', () => {
    async function tonight(m: Awaited<ReturnType<typeof mount>>) {
      nightPanel.value = true;
      await vi.waitFor(() => expect(m.$('aside[aria-label=Tonight]')).not.toBeNull());
      await vi.waitFor(() => expect(m.$$('.tidymem').length).toBe(1));
    }

    it('the Tonight list names the store and the result waiting, with REVIEW and no new plan', async () => {
      const m = await mount();
      await tonight(m);
      const row = m.$('.tidymem')!;
      expect(text(row)).toContain('Claude · memory index (global)');
      expect(text(row)).toContain('A tidy has a result to review.');
      expect(button(row, 'REVIEW')).toBeDefined();
      expect(button(row, 'TIDY MEMORY TONIGHT')).toBeUndefined();
    });

    it('a store with no tidy under way can be planned, and then shows it as planned with CANCEL RUN', async () => {
      const m = await mount();
      await tonight(m);
      // the demo's finished tidy is applied, so the store is ready for another
      const row0 = m.$('.tidymem')!;
      button(row0, 'REVIEW')!.click();
      await vi.waitFor(() => expect(m.$('.page .nline')).not.toBeNull());
      button(m.$('.nline')!, 'REVIEW')!.click();
      await vi.waitFor(() => expect(m.$('.nrun')).not.toBeNull());
      button(m.$('.page')!, 'APPLY')!.click();
      await vi.waitFor(() => expect(m.$('[role=alertdialog]')).not.toBeNull());
      button(m.$('[role=alertdialog]')!, 'YES')!.click();
      await vi.waitFor(() => expect(m.calls).toContain('apply 2'));
      nightPanel.value = true;
      await vi.waitFor(() => expect(button(m.$('.tidymem')!, 'TIDY MEMORY TONIGHT')).toBeDefined());
      button(m.$('.tidymem')!, 'TIDY MEMORY TONIGHT')!.click();
      await vi.waitFor(() => expect(m.plans).toEqual([{ store: 'claude:memory index' }]));
      await vi.waitFor(() => expect(text(m.$('.tidymem'))).toContain('A tidy is planned for the night of'));
      expect(button(m.$('.tidymem')!, 'CANCEL RUN')).toBeDefined();
      expect(button(m.$('.tidymem')!, 'TIDY MEMORY TONIGHT')).toBeUndefined();
    });
  });
});
