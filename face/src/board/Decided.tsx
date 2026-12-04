import type { Stream } from '../api/types';
import { Hl } from './highlight';
import { Fold } from './Sections';

const day = (at: number) => new Date(at).toLocaleDateString('en-GB', { day: 'numeric', month: 'short' });

/** One decision or question the nightly pass found: when, the words the engine wrote, then yours they rest on. */
function Found({ s }: { s: Stream }) {
  return (
    <li class={s.status}>
      {s.at != null && <time dateTime={new Date(s.at).toISOString()}>{day(s.at)}</time>}
      <b><Hl s={s.title} />{s.kind === 'decision' && s.status !== 'accepted' && <span class="dstat">{s.status}</span>}</b>
      {s.detail && <q class="dquote"><Hl s={s.detail} /></q>}
    </li>
  );
}

/**
 * What the nightly pass found when it read the whole conversation: DECIDED (accepted, rejected and deferred, newest
 * first) and STILL OPEN (the questions open at the end of what it read). Each folds to one line with its number, and
 * has your words under every item. A session the pass has not read has neither.
 */
export function Decided({ streams }: { streams: Stream[] }) {
  const newest = (a: Stream, b: Stream) => (b.at ?? 0) - (a.at ?? 0);
  const decided = streams.filter((s) => s.kind === 'decision').sort(newest);
  const open = streams.filter((s) => s.kind === 'question' && s.status === 'open').sort(newest);
  const text = (list: Stream[]) => list.map((s) => `${s.title} ${s.detail}`).join(' ');
  return (
    <>
      {decided.length > 0 && (
        <Fold name="decided" t="DECIDED" sum={String(decided.length)} text={text(decided)}>
          <ul class="dfound">{decided.map((s) => <Found key={s.key} s={s} />)}</ul>
        </Fold>
      )}
      {open.length > 0 && (
        <Fold name="stillopen" t="STILL OPEN" sum={String(open.length)} text={text(open)}>
          <p class="dnote">Open as of the date shown: a later session may have settled them.</p>
          <ul class="dfound">{open.map((s) => <Found key={s.key} s={s} />)}</ul>
        </Fold>
      )}
    </>
  );
}
