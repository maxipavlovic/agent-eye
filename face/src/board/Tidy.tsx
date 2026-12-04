import { useSignal } from '@preact/signals';
import type { MemoryStore, NightRun, Tidy, TidyState } from '../api/types';
import type { Store } from '../store';
import { Sec } from './Sections';

/** Where a tidy stands, in a few words, for the panel's one-liner. The engine's own sentences are in `tidy.text`. */
export function tidyState(t: Tidy | undefined): string | null {
  const words: Partial<Record<TidyState, string>> = {
    proposed: 'result ready', not_safe: 'not safe to apply', live_changed: 'memory changed since', applied: 'applied', undone: 'undone', discarded: 'copy discarded',
  };
  return t ? words[t.state] ?? null : null;
}

/** The question before APPLY: what happens, and that a backup comes first. */
export const APPLY_TEXT = 'Back up your memory and replace it with this result? The backup is made first, and UNDO puts it back.';
/** The question before UNDO. */
export const UNDO_TEXT = 'Put back the backup that APPLY made?';
/** What going on with UNDO after the memory changed does. */
export const UNDO_ANYWAY_TEXT = 'Your memory changed after APPLY. Putting the backup back loses those changes, so the memory as it is now is kept in a backup of its own first. Go on?';

/** The tidy of a memory run in the panel: what it found in the engine's sentences, and SHOW DIFF, APPLY and UNDO. Nothing here holds memory text until SHOW DIFF is pressed. */
export function TidyReport({ r, store }: { r: NightRun; store: Store }) {
  const t = r.tidy;
  const asking = useSignal<'apply' | 'undo' | 'anyway' | null>(null);
  const diff = useSignal<string | null>(null);
  const busy = useSignal(false);
  if (!t) return <p class="dim">This tidy has no result yet.</p>;
  const act = async (run: () => Promise<boolean>) => {
    busy.value = true;
    await run();
    busy.value = false;
    asking.value = null;
  };
  const showDiff = async () => {
    if (diff.value !== null) { diff.value = null; return; }
    busy.value = true;
    diff.value = await store.tidyDiff(r.id);
    busy.value = false;
  };
  const hasCopy = !!r.worktree && t.state !== 'discarded';
  const question = asking.value === 'apply' ? APPLY_TEXT : asking.value === 'undo' ? UNDO_TEXT : UNDO_ANYWAY_TEXT;
  return (
    <>
      <h4 class="nhead">WHAT IT DID</h4>
      <ul class="nreport tidy">{t.text.map((l, i) => <li key={i}>{l}</li>)}</ul>
      {hasCopy && diff.value !== null && <><h4 class="nhead">DIFF</h4><pre class="nreport" aria-label="Diff">{diff.value}</pre></>}
      {asking.value ? (
        <div class="lask" role="alertdialog" aria-label={question}>
          <p>{question}</p>
          <button class="btn sm" disabled={busy.value} onClick={() => void act(() => (asking.value === 'apply' ? store.tidyApply(r.id) : store.tidyUndo(r.id, asking.value === 'anyway')))}>YES</button>
          {asking.value === 'undo' && <button class="btn sm ghost" disabled={busy.value} title="Also when your memory changed since APPLY: it is backed up first" onClick={() => { asking.value = 'anyway'; }}>EVEN IF IT CHANGED</button>}
          <button class="btn sm ghost" disabled={busy.value} onClick={() => { asking.value = null; }}>CANCEL</button>
        </div>
      ) : (
        <div class="acts">
          {t.can_apply && <button class="btn" title="Back up your memory, then replace it with this result" onClick={() => { asking.value = 'apply'; }}>APPLY</button>}
          {t.can_undo && <button class="btn" title="Put back the backup APPLY made" onClick={() => { asking.value = 'undo'; }}>UNDO</button>}
          {hasCopy && <button class="btn ghost" disabled={busy.value} aria-pressed={diff.value !== null} title="This shows the text of your memories" onClick={() => void showDiff()}>{diff.value !== null ? 'HIDE DIFF' : 'SHOW DIFF'}</button>}
        </div>
      )}
      {!t.can_apply && t.why_not && t.state !== 'applied' && <p class="dim">{t.why_not}</p>}
    </>
  );
}

/** TIDY MEMORY TONIGHT for one store, or where its latest tidy stands: planned, running, ready to review, applied. */
export function TidyMemory({ store, row, title = true }: { store: Store; row: MemoryStore; title?: boolean }) {
  const busy = useSignal(false);
  const t = row.tidy;
  const open = !!t && ['planned', 'starting', 'running'].includes(t.status);
  const ready = !!t && !open && (t.state === 'proposed');
  const plan = async () => {
    busy.value = true;
    await store.tidyPlan({ store: `${row.agent}:${row.store}` });
    busy.value = false;
  };
  const state: Record<string, string> = {
    proposed: 'A tidy has a result to review.', not_safe: 'The last tidy broke a rule, so it cannot be applied.', live_changed: 'Your memory changed after the last tidy started.',
    applied: 'The last tidy is applied.', undone: 'The last tidy was applied and undone.', discarded: 'The last tidy was discarded.', failed: 'The last tidy did not finish.',
  };
  return (
    <div class="tidymem">
      {title && <b>{row.title}</b>}
      <p class="dim">
        {open ? (t!.status === 'planned' ? `A tidy is planned for the night of ${t!.night}.` : 'A tidy is running.') : t?.state ? state[t.state] ?? '' : 'Nothing is changed in your memory until you apply a result.'}
      </p>
      <div class="acts">
        {open && t!.status === 'planned' && <button class="btn sm ghost" onClick={() => void store.nightCancel(t!.run)}>CANCEL RUN</button>}
        {t?.session && !open && <button class="btn sm" onClick={() => store.open(t.session!)}>{ready ? 'REVIEW' : 'OPEN'}</button>}
        {!open && !ready && <button class="btn sm" disabled={busy.value} title="A night run proposes a tidier copy; nothing changes until you apply it, after a backup" onClick={() => void plan()}>TIDY MEMORY TONIGHT</button>}
      </div>
    </div>
  );
}

/** The detail of the memory row of CARRIED: the engine's findings about the store, then TIDY MEMORY TONIGHT or where its latest tidy stands. */
export function MemoryDetail({ store, agent, name }: { store: Store; agent: string; name: string }) {
  const row = store.tidyStores.value?.find((s) => s.agent === agent && s.store === name);
  if (!row) return <p class="dim">This engine does not report the memory in detail.</p>;
  return (
    <div class="memdetail">
      <ul class="nreport tidy" aria-label="What eye found in this memory">{row.text.map((l, i) => <li key={i}>{l}</li>)}</ul>
      <TidyMemory store={store} row={row} title={false} />
    </div>
  );
}

/** The memory stores that can be tidied, each with its button: a section of the Tonight list. Nothing shows when the engine finds no store. */
export function TidyMemoryList({ store }: { store: Store }) {
  const rows = store.tidyStores.value;
  if (!rows || rows.length === 0) return null;
  return (
    <Sec t="MEMORY" n={rows.length}>
      {rows.map((row) => <TidyMemory key={`${row.agent}:${row.store}`} store={store} row={row} />)}
    </Sec>
  );
}
