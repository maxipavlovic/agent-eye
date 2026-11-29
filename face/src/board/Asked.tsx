import type { Stream } from '../api/types';
import { Hl } from './highlight';
import { Fold } from './Sections';

const day = (at: number) => new Date(at).toLocaleDateString('en-GB', { day: 'numeric', month: 'short' });

/** The multiple-choice questions the agent asked, newest first, each with what you picked: one line until opened. */
export function Asked({ streams }: { streams: Stream[] }) {
  // the engine sends them oldest first
  const asked = streams.filter((s) => s.kind === 'asked').reverse();
  if (!asked.length) return null;
  const text = asked.map((q) => `${q.title} ${q.pick ?? ''} ${q.note ?? ''}`).join(' ');
  return (
    <Fold name="asked" t="ASKED & ANSWERED" sum={String(asked.length)} text={text}>
      <ul class="dasked">
        {asked.map((q) => (
          <li key={q.key} class={q.status}>
            {q.at != null && <time dateTime={new Date(q.at).toISOString()}>{day(q.at)}</time>}
            <b><Hl s={q.title} /></b>
            <span class="qpick"><Hl s={q.pick ?? ''} /></span>
            {q.note && <small class="qnote"><Hl s={q.note} /></small>}
          </li>
        ))}
      </ul>
    </Fold>
  );
}
