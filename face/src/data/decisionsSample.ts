import type { Card, DecisionsLog, DecisionsQuery, LogItem, LogStatus, Stream } from '../api/types';
import { projectKey, projectLabel } from '../board/model';

// What the sample board answers GET /api/decisions with. It is the log the engine would make from the sessions' own
// streams (the decisions, questions and asked questions of `fixtures/sample/cards.json`), so the panel of a session and the
// view of every session say the same things. The engine writes every label and day; this writes them the way it does.

const MONTHS = ['Jan', 'Feb', 'Mar', 'Apr', 'May', 'Jun', 'Jul', 'Aug', 'Sep', 'Oct', 'Nov', 'Dec'];

/** `17 Nov`, with the year when it is not this year's: the engine's `fmt_day`. */
function dayText(at: number, now: number): string {
  const d = new Date(at);
  const day = `${d.getDate()} ${MONTHS[d.getMonth()]}`;
  return d.getFullYear() === new Date(now).getFullYear() ? day : `${day} ${d.getFullYear()}`;
}

const DECISIONS: Record<string, LogStatus> = { accepted: 'accepted', rejected: 'rejected', deferred: 'deferred' };

/** A session and what it holds. */
export interface Logged {
  card: Card;
  streams: Stream[];
}

/** The items of one session: its picks, the decisions the pass found and the questions still open (an open question the agent asked is listed once). */
function itemsOf({ card, streams }: Logged, now: number): LogItem[] {
  const session = { id: card.id, short_id: card.id.slice(0, 8), title: card.title, project: projectLabel(projectKey(card)), agent: card.agent };
  const out: LogItem[] = [];
  const add = (status: LogStatus, s: Stream, o: Partial<LogItem>) => {
    const at = s.at ?? 0;
    const date = dayText(at, now);
    const question = s.title;
    const text = o.answer ? `${question} → ${o.answer}${o.note ? ` (note: ${o.note})` : ''}` : question;
    const label = status === 'open' ? `open as of ${date}` : status;
    out.push({ status, at, date, label, text, question, answer: null, note: null, source: 'read', quote: null, session, line: `${date}  ${label}  ${text}`, ...o });
  };
  const askedOpen = new Set(streams.filter((s) => s.kind === 'asked' && s.status === 'open').map((s) => s.title));
  for (const s of streams) {
    if (s.kind === 'asked' && s.status === 'answered') add('picked', s, { source: 'asked', answer: s.pick ?? '', note: s.note ?? null });
    else if (s.kind === 'asked' && s.status === 'open') add('open', s, { source: 'asked' });
    else if (s.kind === 'decision' && DECISIONS[s.status]) add(DECISIONS[s.status]!, s, { quote: s.detail || null });
    else if (s.kind === 'question' && s.status === 'open' && !askedOpen.has(s.title)) add('open', s, { quote: s.detail || null });
  }
  return out;
}

/** The engine's header: the scope, then how many decisions and open questions matched. */
function headerOf(q: DecisionsQuery, decisions: number, open: number): string {
  const words = q.words?.trim() ?? '';
  const scope = q.project ? (words ? `${q.project} matching "${words}"` : q.project) : words ? `matching "${words}"` : 'all projects';
  const n = (k: number, one: string, many: string) => `${k} ${k === 1 ? one : many}`;
  const questions = n(open, 'open question', 'open questions');
  return q.open ? `${scope} · ${questions}` : `${scope} · ${n(decisions, 'decision', 'decisions')}, ${questions}`;
}

/**
 * The log of every session: what `q` asks for, decisions newest first and then the open questions newest first, cut at
 * the limit.
 */
export function sampleLog(sessions: Logged[], q: DecisionsQuery, now = Date.now()): DecisionsLog {
  const typed = (q.words ?? '').trim().split(/\s+/).filter(Boolean);
  const words = typed.map((w) => w.toLowerCase());
  let found = sessions.flatMap((s) => itemsOf(s, now));
  if (q.open) found = found.filter((i) => i.status === 'open');
  if (q.project) found = found.filter((i) => i.session.project.toLowerCase() === q.project!.trim().toLowerCase());
  // as the engine reads words: an item that holds at least half of them
  if (words.length) found = found.filter((i) => words.filter((w) => `${i.text} ${i.quote ?? ''}`.toLowerCase().includes(w)).length >= Math.ceil(words.length / 2));
  found.sort((a, b) => Number(a.status === 'open') - Number(b.status === 'open') || b.at - a.at);
  const open = found.filter((i) => i.status === 'open').length;
  const decisions = found.length - open;
  const limit = q.limit ?? 30;
  return { header: headerOf(q, decisions, open), project: q.project ?? null, words: typed, decisions, open, more: Math.max(0, found.length - limit), items: found.slice(0, limit) };
}
