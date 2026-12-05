import { demoClock, emptyClock } from './clockSample';
import { sampleLog } from './decisionsSample';
import { demoTools, emptyTools } from './toolsSample';
import { demoUsage, emptyUsage } from './usageSample';
import { tidySource } from './tidySample';
import type {
  Agent, ArchivePage, NightRun, NightState, Board, Card, CardDetail, ColumnId, ConversationPage, FolderCheck, Idea, LooseEnd, Message, SearchHit, SettingsState, Source, StartPlan, Tokens,
} from '../api/types';

// fixtures/sample/ is synthetic: every build, test, screenshot and the site use it. fixtures/real/
// is a private snapshot of a real board (git-ignored), read only when a build asks for it with
// VITE_FIXTURE=real; otherwise it is not even bundled.
const real = import.meta.env.VITE_FIXTURE === 'real' && import.meta.env.MODE !== 'test'
  ? import.meta.glob<{ default: unknown }>('../../fixtures/real/*.json', { eager: true })
  : {};
const sample = import.meta.glob<{ default: unknown }>('../../fixtures/sample/*.json', { eager: true });
const files = Object.keys(real).length > 0 ? real : sample;

function file<T>(name: string, fallback: T): T {
  const key = Object.keys(files).find((p) => p.endsWith('/' + name));
  return key ? (structuredClone(files[key]!.default) as T) : fallback;
}

/** The fixture's one agent; cards and ideas without agent fields (an old snapshot) get it. */
const AGENT: Agent = { id: 'claude', name: 'Claude Code', short: 'Claude', default: true };

/** The sample's second agent, so the board shows which agent a card belongs to. */
const CODEX: Agent = { id: 'codex', name: 'Codex CLI', short: 'Codex', default: false };

const delay = <T>(v: T, ms = 60) => new Promise<T>((r) => setTimeout(() => r(v), ms));

/** Same words in, same "[match]" snippet style out as the server's FTS search. */
function snippetOf(text: string, words: string[]): string | null {
  const lower = text.toLowerCase();
  const at = words.map((w) => lower.indexOf(w)).filter((i) => i >= 0).sort((a, b) => a - b)[0];
  if (at === undefined) return null;
  const start = Math.max(0, at - 40);
  let s = text.slice(start, start + 110);
  for (const w of words) s = s.replace(new RegExp(w.replace(/[.*+?^${}()|[\]\\]/g, '\\$&'), 'gi'), (m) => `[${m}]`);
  return (start > 0 ? '…' : '') + s.replace(/\s+/g, ' ') + (start + 110 < text.length ? '…' : '');
}

function hash(s: string): number {
  let h = 2166136261;
  for (let i = 0; i < s.length; i++) h = Math.imul(h ^ s.charCodeAt(i), 16777619);
  return h >>> 0;
}

/** Plausible, stable token numbers for a session (the snapshot predates the field). */
function tokensFor(c: Card): Tokens | null {
  if (c.kind === 'idea' || c.kind === 'history_only') return null;
  const h = hash(c.id);
  const total = Math.round(2e4 * 1500 ** ((h % 1000) / 1000));
  const sub = c.child_count > 0 ? Math.round(total * (0.1 + ((h >>> 10) % 30) / 100)) : 0;
  const main = total - sub;
  const output = Math.round(main * 0.012);
  const input = Math.round(main * 0.004);
  const cache_write = Math.round(main * 0.06);
  return { input, output, cache_write, cache_read: main - input - output - cache_write, total, subagents_total: sub };
}

const REPLIES = [
  'Done. I made the change and ran the tests; they pass.\n\nNext: look at the diff and tell me if the names read well.',
  'I read the module first. The function already exists; only the caller needs the new argument.',
  'The check failed because one fixture was missing a field. I added it and the type check is green now.',
  'Two options:\n- keep the old name and add an alias\n- rename it everywhere\n\nI would rename it, the old name is used in three places only.',
  'Looks right to me. One thing to decide: should an empty section fold by itself?',
];

/** Moves every time in the sample so the board looks as fresh as when it was written: "now" is the moment it loads. */
function shiftTimes(v: unknown, by: number): void {
  if (Array.isArray(v)) { v.forEach((x) => shiftTimes(x, by)); return; }
  if (!v || typeof v !== 'object') return;
  const o = v as Record<string, unknown>;
  for (const k of Object.keys(o)) {
    const x = o[k];
    if (typeof x === 'number' && /_at$|^ts$|^at$/.test(k)) o[k] = x + by;
    else shiftTimes(x, by);
  }
}

/** After `shiftTimes`: moves the days of each `worked` by whole days so its last day is the local day of its last message again. */
function shiftWorked(details: Record<string, CardDetail>): void {
  const day = (s: string) => Date.parse(`${s}T00:00:00Z`);
  for (const d of Object.values(details)) {
    const w = d.worked;
    if (!w) continue;
    const at = new Date(w.last_at);
    const by = Date.UTC(at.getFullYear(), at.getMonth(), at.getDate()) - day(w.last_day);
    const move = (s: string) => new Date(day(s) + by).toISOString().slice(0, 10);
    w.first_day = move(w.first_day);
    w.last_day = move(w.last_day);
    w.days.forEach((x) => { x.day = move(x.day); });
  }
}

/** The few time words the board sends, read like `eye remind` reads them (the real reading is the engine's). */
function whenOf(text: string, now = Date.now()): number {
  const t = text.trim().toLowerCase();
  const day = (n: number, h = 9, m = 0) => { const d = new Date(now); d.setDate(d.getDate() + n); d.setHours(h, m, 0, 0); return d.getTime(); };
  const names = ['sunday', 'monday', 'tuesday', 'wednesday', 'thursday', 'friday', 'saturday'];
  const weekday = t.length >= 3 ? names.findIndex((n) => n.startsWith(t)) : -1;
  const rel = /^([1-9]\d*)([mhdw])$/.exec(t);
  const abs = /^(\d{4})-(\d\d)-(\d\d)(?:[ t](\d\d):(\d\d))?$/.exec(t);
  let at = Number.NaN;
  if (t === 'tomorrow') at = day(1);
  else if (weekday >= 0) at = day(((weekday - new Date(now).getDay() + 6) % 7) + 1);
  else if (rel) at = rel[2] === 'm' ? now + +rel[1]! * 60000 : rel[2] === 'h' ? now + +rel[1]! * 3600000 : day(+rel[1]! * (rel[2] === 'w' ? 7 : 1), new Date(now).getHours(), new Date(now).getMinutes());
  else if (abs) at = new Date(+abs[1]!, +abs[2]! - 1, +abs[3]!, +(abs[4] ?? 9), +(abs[5] ?? 0)).getTime();
  if (Number.isNaN(at)) throw new Error(`cannot read '${text.trim()}': say when as tomorrow, mon..sun, 30m, 4h, 3d, 1w, 2026-11-20 or 2026-11-20 14:00`);
  if (at <= now) throw new Error(`${text.trim()} has already passed`);
  return at;
}

/** Local time `days` from now at `h:mm`. */
function local(days: number, h: number, m = 0, now = Date.now()): number {
  const d = new Date(now);
  d.setDate(d.getDate() + days);
  d.setHours(h, m, 0, 0);
  return d.getTime();
}

/** The sample's demo states, set after its times move: reminders for tomorrow in every lane and on an idea,
 *  and two sessions run by the second agent. A session's remote link and the one stopped on a prompt are in the JSON. */
function demoStates(board: Board, details: Record<string, CardDetail>, ideas: Idea[]): void {
  const remind: Array<[string, number, string | null]> = [
    ['089be68b', local(1, 9), 'the contrast review'],
    ['073b2574', local(1, 9, 30), null],
    ['21743447', local(1, 9), "Sam's approval"],
    ['7f270753', local(3, 14), 'after the rota change'],
    ['a73427ab', local(1, 9), null],
    ['idea:4', local(1, 9), 'before the docs freeze'],
  ];
  const codex = ['f3a379f4', '7f270753'];
  const cards = [...board.columns.flatMap((c) => c.cards), ...Object.values(details)];
  for (const c of cards) {
    const r = remind.find(([id]) => c.id.startsWith(id));
    if (r) Object.assign(c, { remind_at: r[1], remind_note: r[2], remind_due: false });
    if (codex.some((id) => c.id.startsWith(id))) Object.assign(c, { agent: CODEX.id, agent_name: CODEX.short, next: c.next?.replace(/^Claude:/, 'Codex:') ?? c.next });
  }
  // long project names (two projects renamed) and a Remote chip on a few cards, so the meta row is seen under pressure
  const rename: Array<[string, string]> = [['~/code/tasker', '~/code/agentic-layer-stack'], ['~/code/docs-site', '~/code/adobe-insights-multi-account']];
  const remote = ['b38e7d98', '7f270753', '21743447'];
  for (const c of cards) {
    const r = rename.find(([from]) => c.folder === from || c.repo === from);
    if (r) Object.assign(c, { folder: c.folder === r[0] ? r[1] : c.folder, repo: c.repo === r[0] ? r[1] : c.repo });
    if (remote.some((id) => c.id.startsWith(id))) c.remote_url ??= 'https://claude.ai/code/session_01SampleSampleSample';
    // what a session cost, in the panel's COST row
    if (!('usage' in c) && c.kind !== 'idea') {
      const total = 20_000_000 + (hash(c.id) % 160_000_000);
      Object.assign(c, { usage: { input: 4_000, output: 300_000, cache_write: Math.round(total * 0.05), cache_read: Math.round(total * 0.95), total, cost_usd: Math.round(total / 2_500_000 * 100) / 100, unpriced_tokens: 0, estimate: 'API-equivalent estimate, not your bill' } });
    }
  }
  // where a few sessions were started; the others are terminal sessions and show nothing
  const sessionIds = board.columns.flatMap((c) => c.cards).filter((c) => !c.id.startsWith('idea:')).map((c) => c.id);
  const origins: Array<[string | undefined, Card['origin'], string]> = [
    [sessionIds[1], 'app', 'sdk-ts'],
    [sessionIds[4], 'ide', 'claude-vscode'],
    [sessionIds[6], 'night', 'sdk-cli'],
  ];
  for (const c of cards) {
    const o = origins.find(([id]) => id === c.id);
    if (o) Object.assign(c, { origin: o[1], origin_raw: o[2] });
  }
  for (const i of ideas) {
    const r = remind.find(([id]) => id === `idea:${i.id}`);
    if (r) Object.assign(i, { remind_at: r[1], remind_note: r[2] });
  }
}

/** What two demo sessions left behind: two servers and a commit on no remote, and a scratch worktree. */
function demoLoose(board: Board): Record<string, LooseEnd[]> {
  const cards = board.columns.flatMap((c) => c.cards).filter((c) => c.kind !== 'idea');
  const [a, b] = [cards.find((c) => c.column === 'waiting') ?? cards[0], cards.find((c) => c.column === 'running') ?? cards[1]];
  const hour = 3_600_000;
  const item = (c: Card, o: Partial<LooseEnd> & Pick<LooseEnd, 'key' | 'kind' | 'line' | 'what' | 'action'>): LooseEnd => ({
    session_id: c.id, detail: o.what, since_ms: Date.now() - 20 * hour, confirm: null, command: null, ...o,
  });
  const out: Record<string, LooseEnd[]> = {};
  if (a) {
    out[a.id] = [
      item(a, { key: 'proc:38090:1', kind: 'process', action: 'stop', what: 'node vite (pid 38090, port 4321)', line: 'node vite (pid 38090) is still serving port 4321, started 6d ago', confirm: 'Stop node vite (pid 38090, port 4321)?' }),
      item(a, { key: 'proc:38112:1', kind: 'process', action: 'stop', what: 'node api (pid 38112, port 4350)', line: 'node api (pid 38112) is still serving port 4350, started 6d ago', confirm: 'Stop node api (pid 38112, port 4350)?' }),
      item(a, { key: 'unpushed:/Users/you/code/web:abc1234', kind: 'unpushed', action: 'push', what: '3 commits in web', line: '3 commits in web are on no remote', command: "cd '/Users/you/code/web' && git push --all" }),
    ];
  }
  if (b) {
    out[b.id] = [
      item(b, { key: 'worktree:/Users/you/code/web-retry', kind: 'worktree', action: 'remove', what: '/Users/you/code/web-retry', line: 'worktree /Users/you/code/web-retry of web: its folder is gone', confirm: 'Remove worktree /Users/you/code/web-retry?' }),
    ];
  }
  return out;
}

/** A believable conversation from the stored prompts, long enough to page through. */
function conversationOf(d: CardDetail): Message[] {
  const base = d.last_assistant_text ? 1 : 0;
  const prompts = d.prompts.length ? d.prompts : [d.first_prompt ?? d.title];
  const out: Message[] = [];
  const h = hash(d.id);
  const n = Math.max(prompts.length, 8 + (h % 9));
  const t0 = (d.last_activity_at ?? Date.now()) - n * 7 * 60000;
  for (let i = 0; i < n; i++) {
    const ts = t0 + i * 7 * 60000;
    const text = prompts[i % prompts.length]!;
    out.push({ role: 'user', text: i < prompts.length ? text : `${text} (again, shorter)`, ts, tools: 0, truncated: false });
    const last = i === n - 1 && base;
    out.push({
      role: 'assistant',
      text: last ? d.last_assistant_text! : REPLIES[(h + i) % REPLIES.length]!,
      ts: ts + 90000,
      tools: (h + i) % 3 === 0 ? 0 : 2 + ((h + i) % 9),
      truncated: i === 2 && h % 4 === 0,
    });
  }
  return out;
}

/**
 * The settings the sample shows: the engine's defaults, with the two agents of the demo and what a machine with a program
 * on the Agent SDK and a few `claude -p` runs finds.
 */
const SETTINGS: SettingsState = {
  settings: {
    'summary.enabled': { type: 'bool', value: true, restart: true },
    'summary.model': {
      type: 'text', max: 64, value: '', restart: true, agent: AGENT.name, default: 'haiku', choices: ['haiku', 'sonnet', 'opus'],
      options: [
        { agent: AGENT.id, agent_name: AGENT.name, model: 'haiku', value: '', label: `${AGENT.name} · haiku`, default: true, selected: true, usable: true, decisions: false, covers: 'summaries only: decisions need a stronger model' },
        { agent: AGENT.id, agent_name: AGENT.name, model: 'sonnet', value: 'sonnet', label: `${AGENT.name} · sonnet`, default: false, selected: false, usable: true, decisions: true, covers: 'summaries and decisions' },
        { agent: AGENT.id, agent_name: AGENT.name, model: 'opus', value: 'opus', label: `${AGENT.name} · opus`, default: false, selected: false, usable: true, decisions: false, covers: 'summaries only: decisions not checked with this model yet' },
      ],
      decisions: { on: false, text: `Off: ${AGENT.name} · haiku is not a pair that reads sessions for decisions (summaries only: decisions need a stronger model).` },
    },
    'summary.agent': { type: 'text', max: 64, value: '', restart: true },
    'board.quiet': {
      type: 'origins',
      choices: [
        { id: 'app', name: 'App', about: "started by an app through an agent's SDK", sessions: 5, needs_you: 2 },
        { id: 'headless', name: 'Headless', about: 'started by a script or a CI job', sessions: 3, needs_you: 0 },
      ],
      value: [],
    },
    'night.enabled': { type: 'bool', value: false },
    'night.window': { type: 'window', value: '01:00-07:00' },
    'night.parallel': { type: 'int', min: 1, max: 8, value: 2 },
    'night.isolation': { type: 'choice', choices: ['worktree', 'copy'], value: 'worktree' },
    'remind.notify': { type: 'bool', value: false },
    'clock.enabled': { type: 'bool', value: true, restart: true },
    'clock.llm': { type: 'bool', value: true },
    'clock.hints': { type: 'bool', value: false },
    'clock.break_minutes': { type: 'int', min: 10, max: 240, value: 45 },
    'clock.idle': { type: 'bool', value: false },
    'agents.enabled': { type: 'agents', choices: [{ id: AGENT.id, name: AGENT.name }, { id: CODEX.id, name: CODEX.name }], value: [AGENT.id], restart: true },
  },
};

/** A Source over the bundled snapshot. Writes change only the in-memory copy. */
/** `demo`: the site's and the look's board, with the states that need showing (a second agent, reminders for tomorrow); the tests use the plain sample. */
export function fixtureSource(demo = false): Source {
  const board = file<Board>('board.json', { columns: [], archive_count: 0, generated_at: Date.now() });
  const details = file<Record<string, CardDetail>>('cards.json', {});
  const archive = file<ArchivePage>('archive.json', { cards: [], total: 0, offset: 0 });
  const complete = (c: Card) => {
    if (c.tokens === undefined) c.tokens = tokensFor(c);
    c.agent ??= AGENT.id;
    c.agent_name ??= AGENT.short;
  };
  board.columns.forEach((col) => col.cards.forEach(complete));
  archive.cards.forEach(complete);
  Object.values(details).forEach(complete);
  const ideas = file<{ ideas: Idea[] }>('ideas.json', { ideas: [] });
  ideas.ideas.forEach((i) => { i.agent ??= null; });
  // Written conversations; sessions without one get a made-up one from their prompts.
  const written = file<Record<string, Message[]>>('conversations.json', {});
  if (files === sample) {
    const by = Date.now() - board.generated_at;
    for (const part of [board, details, archive, ideas, written]) shiftTimes(part, by);
    shiftWorked(details);
    if (demo) demoStates(board, details, ideas.ideas);
  }
  const left = demo && files === sample ? demoLoose(board) : {};
  for (const c of [...board.columns.flatMap((x) => x.cards), ...Object.values(details)]) if (left[c.id]) c.loose = left[c.id]!.length;
  /** What the real engine would say about a folder: the ones on the board exist, a new one under `~` can be made. */
  const exists = (p: string) => p === '~' || allCards().some((c) => c.folder === p && c.folder_state !== 'missing');
  const folderCheck = (path: string): FolderCheck => {
    let p = path.trim();
    while (p.endsWith('/')) p = p.slice(0, -1);
    if (!p) return { state: 'unusable', creatable: false, note: 'No folder given' };
    if (exists(p)) return { state: 'ok', creatable: false, note: null };
    if (p.startsWith('~/')) return { state: 'missing', creatable: true, note: 'Folder does not exist yet; Start will create it' };
    if (!p.startsWith('/')) return { state: 'unusable', creatable: false, note: 'Give the full path, or start with ~' };
    return { state: 'missing', creatable: false, note: 'Folder does not exist, and eye only creates folders inside your home folder' };
  };
  /** The folder fields of an idea card. */
  const folderFields = (path: string | null): Pick<Card, 'folder_state' | 'folder_creatable' | 'folder_note'> => {
    if (!path) return {};
    const f = folderCheck(path);
    return { folder_state: f.state, folder_creatable: f.creatable, folder_note: f.note };
  };
  const agents: Agent[] = demo && files === sample ? [AGENT, CODEX] : [AGENT];
  /** The desktop notice setting, off by default as in a new config. */
  const notice = { notify: false, available: true };
  const nameOf = (id: string | null | undefined) => (agents.find((a) => a.id === id) ?? agents.find((a) => a.default)!).short;
  let listeners: Array<() => void> = [];
  const changed = () => listeners.forEach((f) => f());

  /** Hidden sessions, with the column to put them back in. */
  const hidden = new Map<string, { card: Card; column: ColumnId }>();

  const allCards = (): Card[] => [...board.columns.flatMap((c) => c.cards), ...archive.cards];
  const find = (id: string) => allCards().find((c) => c.id === id || c.id.startsWith(id));
  const ideaOf = (c: Card) => (c.idea_id == null ? undefined : ideas.ideas.find((i) => i.id === c.idea_id));
  const detailOf = (c: Card): CardDetail => {
    const d: CardDetail = details[c.id] ? { ...details[c.id]!, column: c.column, manual: c.manual } : { ...c, prompts: [], first_prompt: null, last_assistant_text: null, resume_mode: 'iterm' };
    const i = ideaOf(c);
    const withLoose = left[c.id] ? { ...d, loose: left[c.id]!.length, loose_ends: left[c.id] } : d;
    return i ? { ...withLoose, notes: i.notes || null, prompt: i.prompt ?? null } : withLoose;
  };

  /** The night shift: off, nothing planned; the demo has one finished run on a card. */
  const nightState: NightState = { enabled: false, window: '01:00-07:00', parallel: 2, isolation: 'worktree', quiet_minutes: 20, in_window: false, planned: 0, open: [], recent: [] };
  let nightSeq = 0;
  const nightRun = (o: Partial<NightRun>): NightRun => ({
    id: ++nightSeq, kind: 'idea', idea_id: null, session_id: null, agent: 'claude', switch: false, folder: '~/code/demo', prompt: 'Add a README line saying hello',
    night: new Date().toISOString().slice(0, 10), status: 'planned', why: null, limit: null, run_session_id: null, worktree: null, branch: null, base_ref: null,
    started_at: null, ended_at: null, duration_ms: null, report: null, diff_stat: null, created_at: Date.now(), isolation: 'worktree', ...o,
  });
  const nightLimit = (text: string): NightRun['limit'] => {
    const t = text.trim();
    if (!t) return null;
    return { kind: t.endsWith('%') ? 'weekly' : /[mh]$/.test(t) ? 'minutes' : 'tokens', value: Number.parseFloat(t), text: t };
  };
  if (demo && files === sample) {
    const c = board.columns.find((x) => x.id === 'needs_you')?.cards.find((x) => x.kind !== 'idea');
    if (c) {
      const t = Date.now() - 6 * 3600_000;
      const run = nightRun({
        status: 'done', run_session_id: c.id, started_at: t, ended_at: t + 41 * 60_000, duration_ms: 41 * 60_000, tokens: 182_000, uncommitted: false,
        worktree: '~/.agent-eye/night/1/wt', branch: 'night/20261121-add-a-readme-line', base_ref: 'abc1234', limit: { kind: 'minutes', value: 90, text: '90 minutes' },
        report: 'Added the README line and a test for it. Tests pass. Nothing is pushed.',
        diff_stat: ' README.md      | 2 ++\n tests/readme.rs | 9 +++++++++\n 2 files changed, 11 insertions(+)',
      });
      c.night = { id: run.id, status: run.status };
      const d = details[c.id];
      if (d) d.night_run = run;
      nightState.recent.push(run);
    }
  }
  // a finished tidy of memory on a second card, and the calls that plan, show, apply and undo one
  const tidy = tidySource(
    { state: nightState, run: nightRun, count: () => { nightState.planned = nightState.open.filter((r) => r.status === 'planned').length; }, details },
    demo && files === sample ? board.columns.find((x) => x.id === 'needs_you')?.cards.filter((x) => x.kind !== 'idea')[1] : undefined,
  );
  const nightClone = () => structuredClone(nightState);
  const nightCount = () => { nightState.planned = nightState.open.filter((r) => r.status === 'planned').length; };

  return {
    name: 'fixture',
    board: () => delay(structuredClone(board)),
    card: (id) => {
      const c = find(id);
      return c ? delay(structuredClone(detailOf(c))) : Promise.reject(new Error(`No card ${id}`));
    },
    archive: (offset, limit) => delay({ cards: archive.cards.slice(offset, offset + limit), total: archive.total, offset }),
    search: (q) => {
      const words = q.toLowerCase().split(/\s+/).filter(Boolean);
      const hits: SearchHit[] = [];
      for (const c of allCards()) {
        const d = detailOf(c);
        const fields = [c.title, c.state ?? '', c.next ?? '', c.folder ?? '', c.recap ?? '', ...c.topics.map((t) => t.title), ...d.prompts, d.last_assistant_text ?? ''];
        const hay = fields.join('\n').toLowerCase();
        if (!words.every((w) => hay.includes(w))) continue;
        const snippet = fields.map((f) => snippetOf(f, words)).find(Boolean) ?? c.title;
        const relevance = words.length + (c.title.toLowerCase().includes(words[0]!) ? 5 : 0);
        hits.push({ card: c, snippet, score: -relevance, relevance });
      }
      hits.sort((a, b) => b.relevance - a.relevance);
      return delay({ results: hits.slice(0, 30) }, 120);
    },
    ideas: () => delay(structuredClone(ideas)),
    agents: () => delay({ agents: structuredClone(agents) }),
    usage: (days, series) => delay(demo ? demoUsage(days, series) : emptyUsage(days, series)),
    tools: (days) => delay(demo ? demoTools(days) : emptyTools(days)),
    clock: (weeks) => delay(demo ? demoClock(weeks) : emptyClock(weeks)),
    decisions: (q) => delay(sampleLog(allCards().filter((c) => c.kind !== 'idea').map((c) => ({ card: c, streams: detailOf(c).streams ?? [] })), q)),
    move: (id, to) => {
      const c = find(id);
      if (!c) return Promise.reject(new Error(`No card ${id}`));
      for (const col of board.columns) col.cards = col.cards.filter((x) => x.id !== c.id);
      const target = to === 'auto' ? (c.auto_column === 'archive' ? null : c.auto_column) : to === 'archive' ? null : to;
      const moved: Card = { ...c, column: target ?? 'archive', manual: to !== 'auto' };
      if (target) board.columns.find((x) => x.id === target)?.cards.unshift(moved);
      else { archive.cards.unshift(moved); board.archive_count++; }
      changed();
      return delay(moved);
    },
    forget: (id) => {
      const col = board.columns.find((x) => x.cards.some((c) => c.id === id || c.id.startsWith(id)));
      if (!col) return Promise.reject(new Error(`No card ${id}`));
      col.cards = col.cards.filter((c) => !(c.id === id || c.id.startsWith(id)));
      changed();
      return delay(undefined);
    },
    setHidden: (id, hide) => {
      const stashed = [...hidden.values()].find((h) => h.card.id === id || h.card.id.startsWith(id));
      if (hide) {
        const col = board.columns.find((x) => x.cards.some((c) => c.id === id || c.id.startsWith(id)));
        const c = col?.cards.find((x) => x.id === id || x.id.startsWith(id));
        if (!col || !c) return stashed ? delay(stashed.card) : Promise.reject(new Error(`No card ${id}`));
        col.cards = col.cards.filter((x) => x.id !== c.id);
        hidden.set(c.id, { card: c, column: col.id });
        changed();
        return delay(c);
      }
      if (!stashed) return Promise.reject(new Error(`No card ${id}`));
      hidden.delete(stashed.card.id);
      board.columns.find((x) => x.id === stashed.column)?.cards.unshift(stashed.card);
      changed();
      return delay(stashed.card);
    },
    conversation: (id, limit, before) => {
      const c = find(id);
      if (!c) return Promise.reject(new Error(`No card ${id}`));
      const all = written[c.id] ?? conversationOf(detailOf(c));
      const end = before ?? all.length;
      const start = Math.max(0, end - limit);
      const page: ConversationPage = { messages: all.slice(start, end), more: start > 0, next_before: start > 0 ? start : null };
      return delay(page, 150);
    },
    resume: (id, _dry, fork) => {
      const c = find(id);
      const cmd = c?.resume_cmd ?? `claude --resume ${id}`;
      return delay({
        dry_run: true,
        mode: 'iterm',
        command: fork ? `${cmd} --fork-session` : cmd,
        note: `Fixture: would ${fork ? 'fork' : 'run'} ${c?.resume_cmd ?? id}`,
      });
    },
    addIdea: (input) => {
      const n = Math.max(0, ...ideas.ideas.map((i) => i.id)) + 1;
      const card: Card = {
        id: `idea:${n}`, idea_id: n, agent: input.agent ?? AGENT.id, agent_name: nameOf(input.agent), title: input.title, folder: input.folder ?? null, repo: null, branch: null,
        column: 'ideas', auto_column: 'ideas', manual: false, last_activity_at: Date.now(), started_at: null,
        state: input.notes ?? null, state_source: 'idea', next: null, ai_status: null, recap: null, live_status: null, has_prompt: !!input.prompt,
        kind: 'idea', streams: [], outputs: [], output_counts: {}, topics: [], topics_more: 0, resume_cmd: null,
        resumable: false, parent_id: null, child_count: 0, child_done: 0, prompt_count: 0, tokens: null,
        ...folderFields(input.folder ?? null),
      };
      ideas.ideas.push({ id: n, title: input.title, notes: input.notes ?? '', prompt: input.prompt ?? null, folder: input.folder ?? null, agent: input.agent ?? null, created_at: Date.now(), from_session_id: null, session_id: null, sort: n, archived: false });
      board.columns.find((c) => c.id === 'ideas')?.cards.push(card);
      changed();
      return delay(card);
    },
    editIdea: (ideaId, input) => {
      const i = ideas.ideas.find((x) => x.id === ideaId);
      const c = allCards().find((x) => x.id === `idea:${ideaId}`);
      if (!i || !c) return Promise.reject(new Error('no such idea'));
      if (input.title !== undefined && !input.title.trim()) return Promise.reject(new Error('an idea needs a title'));
      const v = (s: string) => s.trim() || null;
      if (input.title !== undefined) i.title = c.title = input.title.trim();
      if (input.notes !== undefined) { i.notes = input.notes.trim(); c.state = v(input.notes); }
      if (input.prompt !== undefined) { i.prompt = v(input.prompt); c.has_prompt = !!i.prompt; }
      if (input.folder !== undefined) {
        const fields = folderFields(v(input.folder)); // asked before the card holds the new folder
        i.folder = c.folder = v(input.folder);
        delete c.folder_state; delete c.folder_creatable; delete c.folder_note;
        Object.assign(c, fields);
      }
      if (input.agent !== undefined) { i.agent = input.agent; c.agent = input.agent; c.agent_name = nameOf(input.agent); }
      changed();
      return delay(structuredClone(c));
    },
    startIdea: (ideaId, background, _dry, createFolder = false) => {
      const c = allCards().find((x) => x.id === `idea:${ideaId}`);
      const missing = c?.folder_state === 'missing';
      if (missing && !createFolder) return Promise.reject(new Error(`the folder ${c?.folder} does not exist yet`));
      if (c && c.folder_state && c.folder_state !== 'ok' && !(missing && c.folder_creatable)) return Promise.reject(new Error(c.folder_note ?? 'the folder cannot be used'));
      if (missing && c) Object.assign(c, { folder_state: 'ok', folder_creatable: false, folder_note: null });
      const plan: StartPlan = {
        dry_run: true, mode: background ? 'bg' : 'iterm', command: `claude  # idea ${ideaId}`,
        note: `Fixture: would start idea ${ideaId}${background ? ' in the background' : ''}`, session_id: null, job: null, creates_folder: missing,
      };
      return delay(plan);
    },
    folderCheck: (path) => delay(folderCheck(path)),
    remind: (id, input) => {
      const c = find(id);
      if (!c) return Promise.reject(new Error(`No card ${id}`));
      try {
        const at = input.clear ? null : whenOf(input.when ?? '');
        const note = input.clear ? null : input.note?.trim() || null;
        const detail = details[c.id];
        const wasDue = c.remind_due && c.column === 'needs_you';
        for (const x of detail ? [c, detail] : [c]) Object.assign(x, { remind_at: at, remind_note: note, remind_due: false });
        // a card that was in Needs you for its reminder goes back to where the rules put it
        if (wasDue && c.auto_column !== 'needs_you' && c.auto_column !== 'archive') {
          for (const col of board.columns) col.cards = col.cards.filter((x) => x.id !== c.id);
          Object.assign(c, { column: c.auto_column });
          board.columns.find((x) => x.id === c.auto_column)?.cards.unshift(c);
        }
        if (c.id.startsWith('idea:')) {
          const i = ideaOf(c);
          if (i) Object.assign(i, { remind_at: at, remind_note: note });
        }
        changed();
        return delay(structuredClone(c));
      } catch (e) {
        return Promise.reject(e);
      }
    },
    looseAct: (action, key) => {
      const sid = Object.keys(left).find((id) => left[id]!.some((x) => x.key === key));
      if (!sid) return Promise.reject(new Error(`no such loose end: ${key}`));
      left[sid] = left[sid]!.filter((x) => x.key !== key);
      for (const x of allCards().filter((c) => c.id === sid)) x.loose = left[sid]!.length;
      changed();
      return delay({ ok: true, note: action === 'ignore' ? 'ignored' : action === 'stop' ? 'sent SIGTERM (fixture)' : 'removed (fixture)' });
    },
    looseSend: (session, _dry) => delay({
      dry_run: true, mode: 'iterm', command: `claude --resume ${session} 'Before you call this finished, please deal with what this session left behind'`,
      note: 'Fixture: would open the session with the list',
    }),
    night: () => delay(nightClone()),
    nightSettings: (input) => {
      if (input.window !== undefined) {
        if (!/^([01]\d|2[0-3]):[0-5]\d-([01]\d|2[0-3]):[0-5]\d$/.test(input.window) || input.window.slice(0, 5) === input.window.slice(6)) return Promise.reject(new Error(`'${input.window}' is not a window: write it as 01:00-07:00`));
        nightState.window = input.window;
      }
      if (input.parallel !== undefined) nightState.parallel = input.parallel;
      if (input.enabled !== undefined) nightState.enabled = input.enabled;
      return delay(nightClone());
    },
    nightPlan: (input) => {
      if (input.session_id && !input.prompt?.trim()) return Promise.reject(new Error('continue tonight needs a prompt: say what the session should do tonight'));
      const idea = input.idea_id == null ? undefined : ideas.ideas.find((i) => i.id === input.idea_id);
      if (input.idea_id != null && !idea?.prompt) return Promise.reject(new Error('this idea has no prompt: write what the agent should do (the idea\'s prompt), then plan it'));
      if (input.idea_id != null && !idea?.folder) return Promise.reject(new Error('this idea has no folder: add the folder the run should work on, then plan it'));
      if (input.limit?.trim().endsWith('%')) return Promise.reject(new Error('eye has no weekly plan data for Claude Code, so a weekly limit cannot be checked. Run `eye install` so Claude Code reports its limits, then plan again.'));
      const run = nightRun({
        kind: input.session_id ? 'session' : 'idea', idea_id: input.idea_id ?? null, session_id: input.session_id ?? null, agent: input.agent ?? 'claude',
        switch: !!input.switch, prompt: (input.prompt ?? idea?.prompt ?? '').trim(), folder: idea?.folder ?? '~/code/demo', limit: nightLimit(input.limit ?? ''), isolation: input.isolation ?? nightState.isolation,
      });
      nightState.open.push(run);
      nightCount();
      return delay(structuredClone(run));
    },
    nightCancel: (id) => {
      nightState.open = nightState.open.filter((r) => r.id !== id);
      nightCount();
      return delay(nightClone());
    },
    nightLimit: (id, limit) => {
      const r = nightState.open.find((x) => x.id === id);
      if (!r) return Promise.reject(new Error('no such run'));
      r.limit = nightLimit(limit);
      return delay(nightClone());
    },
    nightDiscard: (id, _lose) => {
      for (const r of nightState.recent.filter((x) => x.id === id)) { r.worktree = null; r.branch = null; }
      for (const d of Object.values(details)) if (d.night_run?.id === id) { d.night_run.worktree = null; d.night_run.branch = null; }
      changed();
      return delay({ ok: true, note: 'removed (fixture)' });
    },
    nightBring: (id) => {
      const r = [...nightState.open, ...nightState.recent].find((x) => x.id === id);
      if (!r || r.isolation !== 'copy' || !r.branch) return Promise.reject(new Error('only the copy of a git repo has a branch to bring into your repo'));
      return delay({ ok: true, note: `branch ${r.branch} is now in ${r.folder} (fixture)` });
    },
    nightOpen: () => delay({ ok: true }),
    tidyStores: () => tidy.tidyStores(),
    tidyPlan: (input) => tidy.tidyPlan(input),
    tidyDiff: (id) => tidy.tidyDiff(id),
    tidyApply: (id) => tidy.tidyApply(id),
    tidyUndo: (id, evenIfChanged) => tidy.tidyUndo(id, evenIfChanged),
    settings: () => delay(structuredClone(SETTINGS)),
    saveSettings: () => Promise.reject(new Error('The sample board cannot save settings')),
    exportSession: () => Promise.reject(new Error('The sample board has nothing to export')),
    remindSettings: () => delay({ ...notice }),
    setRemindSettings: (input) => {
      notice.notify = input.notify;
      return delay({ ...notice });
    },
    subscribe: (onChange, onState) => {
      listeners.push(onChange);
      onState('fixture');
      return () => { listeners = listeners.filter((f) => f !== onChange); };
    },
  };
}
