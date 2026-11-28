import type { NightPlanInput, NightState, Source } from '../api/types';
import { failure, type Notify, type State } from './state';

/** The night shift: the Tonight list's switch, window and runs. */
export function nightActions(src: Source, state: State, toast: Notify) {
  const { night, refresh } = state;
  const fail = failure(toast);

  function loadNight() {
    src.night().then((s) => { night.value = s; }, () => { night.value = null; });
  }

  /** Runs a night call; on success the state it answers with replaces `night`. */
  async function nightCall<T>(call: () => Promise<T>, said: string, answer?: (r: T) => NightState | undefined) {
    try {
      const r = await call();
      const s = answer?.(r);
      if (s) night.value = s; else loadNight();
      toast(said);
      await refresh();
      return true;
    } catch (e) {
      fail(e);
      return false;
    }
  }
  const nightSettings = (input: { enabled?: boolean; window?: string; parallel?: number }) =>
    nightCall(() => src.nightSettings(input), input.enabled === undefined ? 'Night settings saved' : input.enabled ? 'Night shift on' : 'Night shift off', (s) => s);
  const nightPlan = (input: NightPlanInput) =>
    nightCall(() => src.nightPlan(input), night.value?.enabled === false ? 'Planned for tonight. The night shift is off: switch it on in the Tonight list' : 'Planned for tonight');
  const nightCancel = (id: number) => nightCall(() => src.nightCancel(id), 'Cancelled', (s) => s);
  const nightLimit = (id: number, limit: string) => nightCall(() => src.nightLimit(id, limit), limit.trim() ? 'Limit changed' : 'Limit removed', (s) => s);
  const nightDiscard = (id: number, lose: boolean) => nightCall(() => src.nightDiscard(id, lose), 'Discarded');
  const nightBring = (id: number) => nightCall(() => src.nightBring(id), 'Branch brought into your repo');
  const nightOpen = (id: number) => nightCall(() => src.nightOpen(id), 'Opening the folder');

  return { loadNight, nightSettings, nightPlan, nightCancel, nightLimit, nightDiscard, nightBring, nightOpen };
}
