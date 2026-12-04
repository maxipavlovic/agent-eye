import { signal, type ReadonlySignal } from '@preact/signals';
import type { MemoryStore, Source, TidyPlanInput } from '../api/types';
import { failure, type Notify, type State } from './state';

/** Tidying memory: the stores and where their latest tidy stands, planning one for tonight, its diff, APPLY and UNDO. */
export function tidyActions(src: Source, state: State, toast: Notify) {
  const stores = signal<MemoryStore[] | null>(null);
  const fail = failure(toast);

  /** Reads the stores; an engine without them leaves `stores` null, quietly. */
  function loadTidyStores() {
    src.tidyStores().then((r) => { stores.value = r.stores; }, () => { stores.value = null; });
  }

  async function call<T>(run: () => Promise<T>, said: (r: T) => string): Promise<boolean> {
    try {
      const r = await run();
      toast(said(r));
      loadTidyStores();
      await state.refresh();
      return true;
    } catch (e) {
      fail(e);
      return false;
    }
  }

  /** Plans a tidy of one store for tonight; true when planned, else a toast says why. */
  const tidyPlan = (input: TidyPlanInput) =>
    call(() => src.tidyPlan(input), (r) => (r.note ? `Planned for tonight. ${r.note}` : state.night.value?.enabled === false ? 'Planned for tonight. The night shift is off: switch it on in the Tonight list' : 'Planned for tonight'));

  /** The diff, or null after a toast says why. It holds the text of memories. */
  async function tidyDiff(id: number): Promise<string | null> {
    try {
      return (await src.tidyDiff(id)).text;
    } catch (e) {
      return fail(e);
    }
  }

  const tidyApply = (id: number) => call(() => src.tidyApply(id), () => 'Applied. Your memory was backed up first; UNDO puts it back');
  const tidyUndo = (id: number, evenIfChanged: boolean) =>
    call(() => src.tidyUndo(id, evenIfChanged), (r) => (r.kept ? `Undone. Your memory as it was just before is kept as ${r.kept}` : 'Undone: your memory is as it was before APPLY'));

  return { tidyStores: stores as ReadonlySignal<MemoryStore[] | null>, loadTidyStores, tidyPlan, tidyDiff, tidyApply, tidyUndo };
}
