import type { LooseAct, Source } from '../api/types';
import { planNote } from './plan';
import { failure, type Notify, type State } from './state';

/** What a session left behind: stop, remove or ignore it, or send the session the list. */
export function looseActions(src: Source, state: State, toast: Notify) {
  const { refresh } = state;
  const fail = failure(toast);

  async function looseAct(action: LooseAct, key: string) {
    try {
      const r = await src.looseAct(action, key);
      toast(r.note || (action === 'ignore' ? 'Ignored' : 'Done'));
      await refresh();
      return true;
    } catch (e) {
      fail(e);
      await refresh();
      return false;
    }
  }

  async function looseActAll(acts: { action: LooseAct; key: string }[]) {
    let done = 0;
    const failed: string[] = [];
    for (const a of acts) {
      try { await src.looseAct(a.action, a.key); done++; } catch (e) { failed.push(e instanceof Error ? e.message : String(e)); }
    }
    if (failed.length) toast(`${done} done, ${failed.length} not: ${failed[0]}`, 'error');
    else toast(acts.every((a) => a.action === 'ignore') ? `Ignored ${done}` : `Done: ${done}`);
    await refresh();
    return failed.length === 0;
  }

  async function looseSend(id: string) {
    try {
      const plan = await src.looseSend(id, false);
      toast(await planNote(plan, 'Opening'));
      return true;
    } catch (e) {
      fail(e);
      return false;
    }
  }

  return { looseAct, looseActAll, looseSend };
}
