import type { Card, CardDetail, MemoryStore, NightRun, NightState, Tidy, TidyCounts, TidySource, TidyState } from '../api/types';

// The demo's memory tidy: made-up numbers and made-up memory text, in the shapes the engine sends.

const TITLE = 'Claude · memory index (global)';
const BEFORE: TidyCounts = { lines: 139, bytes: 19_343, line_limit: 200, byte_limit: 25_000, percent: 77, entries: 131, files: 132, oversized: 2, long_lines: 12 };
const AFTER: TidyCounts = { lines: 96, bytes: 13_410, line_limit: 200, byte_limit: 25_000, percent: 54, entries: 100, files: 134, oversized: 1, long_lines: 0 };

/** The store as `GET /api/memory` says it, for the memory row of CARRIED: the numbers and sentences are made up. */
const MEMORY: MemoryStore = {
  agent: 'claude', store: 'memory index', from: 'global', title: TITLE, note: '77% of its limit · about 5 weeks left · 28 never opened',
  index: {
    file: 'MEMORY.md', lines: 139, bytes: 19_343, line_limit: 200, byte_limit: 25_000, percent: 77, tokens: 4_600, tokens_known: true, entries: 131, read_lines: 139, read_bytes: 19_343,
    cut: { count: 0, entries: [] }, tail: { entries: 10, kinds: [{ kind: 'reference', entries: 6 }, { kind: 'project', entries: 4 }] },
  },
  files: 132, bytes: 92_000, use: { reported: false, state: 'not_read' }, recorded: null, stale: null, oversized: [{ file: 'project-billing-notes.md', bytes: 12_700 }],
  similar: [['project-billing-notes.md', 'project-billing-reconciliation.md']], links: { missing: [], unlisted: [] }, trend: { state: 'growing', days: 10, bytes_per_day: 160, weeks_left: 5 },
  text: [
    'Claude loads 139 of 200 lines and 18.9 KB of 24.4 KB of the index (77% of the limit): nothing is cut yet.',
    'At about 160 bytes a day it fills in about 5 weeks.',
    '1 file is over 10 KB: project-billing-notes.md.',
    '1 pair of files says nearly the same: project-billing-notes.md and project-billing-reconciliation.md.',
  ],
  tidy: null,
};

const PAIRS: [string, string][] = [['project-billing-notes.md', 'project-billing-reconciliation.md']];
const CONTRA: [string, string][] = [['feedback-commit-format.md', 'feedback-branch-names.md']];

/** The engine's sentences for a result, as the server writes them. */
function sentences(state: TidyState, id: number, appliedAt?: string): string[] {
  const facts = [
    'Index: 139 → 96 lines, 18.9 KB → 13.1 KB (77% → 54% of the limit).',
    'Index changes: 31 entries moved to archive-2026-11-20.md, 4 reordered, 12 lines shortened.',
    'Files: 1 split (project-billing-history-notes.md).',
    'Checked against your folder: every line of every memory is still there, and nothing was deleted that is not a duplicate.',
    'Near-duplicates for you to look at, left as they are: project-billing-notes.md and project-billing-reconciliation.md.',
    'Contradictions for you to look at, left as they are: feedback-branch-names.md and feedback-commit-format.md.',
  ];
  const next: Partial<Record<TidyState, string>> = {
    proposed: `Nothing is changed in your memory until you apply it: eye memory tidy apply ${id}. It is backed up first, and eye memory tidy undo ${id} puts it back.`,
    applied: `Applied ${appliedAt ?? '2026-11-20 12:00'}. Your memory was backed up first as 20261120-120000Z-run${id}-claude-memory-index. Undo: eye memory tidy undo ${id}.`,
    undone: `Applied ${appliedAt ?? '2026-11-20 12:00'} and undone 2026-11-20 12:05. It can be applied again: eye memory tidy apply ${id}.`,
  };
  return [...facts, ...(next[state] ? [next[state]!] : [])];
}

export function demoTidy(id: number, state: TidyState): Tidy {
  const applied = state === 'applied' || state === 'undone';
  return {
    store: TITLE, agent: 'claude', state, can_apply: state === 'proposed' || state === 'undone', can_undo: state === 'applied', why_not: state === 'applied' ? 'it is applied already' : null,
    before: BEFORE, after: AFTER, moved: 31, reordered: 4, shortened: 12, archive: 'archive-2026-11-20.md', split: ['project-billing-history-notes.md'], merged: [],
    near_duplicates: PAIRS, contradictions: CONTRA, problems: [],
    applied: applied ? { at: Date.now(), backup: `20261120-120000Z-run${id}-claude-memory-index`, undone_at: state === 'undone' ? Date.now() : null } : null,
    text: sentences(state, id),
  };
}

const DIFF = [
  '--- MEMORY.md (changed)',
  '- 118: - [Billing recon notes](project-billing-notes.md) — what the export must show so the ledger balances before month end, and who checks it before the report goes out',
  '+  96: - [Billing recon notes](project-billing-notes.md) — what the export must show so the ledger balances before month end',
  '--- archive-2026-11-20.md (new)',
  '+   1: - [Old rollout checklist](project-rollout-checklist.md) — the checklist for the March rollout',
].join('\n');

/** What the demo needs of the night shift to put a tidy in it. */
export interface Night {
  state: NightState;
  run: (o: Partial<NightRun>) => NightRun;
  count: () => void;
  details: Record<string, CardDetail>;
}

/** The demo's tidy of memory: one finished run on a card (a result to review), one store to tidy, and the calls. */
export function tidySource(n: Night, card: Card | undefined): TidySource {
  const finish = (r: NightRun, state: TidyState) => {
    r.tidy = demoTidy(r.id, state);
    const d = n.details[r.run_session_id ?? ''];
    if (d?.night_run?.id === r.id) d.night_run = structuredClone(r);
  };
  const t = Date.now() - 5 * 3600_000;
  const done = n.run({
    kind: 'memory', agent: 'claude', folder: `Tidy memory: ${TITLE}`, prompt: `Tidy memory: ${TITLE}`, status: 'done', run_session_id: card?.id ?? null, started_at: t, ended_at: t + 12 * 60_000,
    duration_ms: 12 * 60_000, tokens: 96_000, uncommitted: false, isolation: 'copy', worktree: '~/.agent-eye/night/2/work', base_ref: 'f00dfeed',
    report: sentences('waiting', 0).slice(0, 4).join('\n'), diff_stat: 'changed  MEMORY.md  +12 -12 lines\nnew      archive-2026-11-20.md  +31 -0 lines',
  });
  finish(done, 'proposed');
  if (card) {
    card.night = { id: done.id, status: done.status };
    const detail = (n.details[card.id] ??= { ...card, prompts: [], first_prompt: null, last_assistant_text: null, resume_mode: 'iterm' });
    detail.night_run = structuredClone(done);
    n.state.recent.push(done);
  }
  const stores = (): MemoryStore[] => {
    const latest = [...n.state.open, ...n.state.recent].filter((r) => r.kind === 'memory').sort((a, b) => b.id - a.id)[0];
    return [{ ...MEMORY, tidy: latest ? { run: latest.id, status: latest.status, state: latest.tidy?.state ?? null, night: latest.night, session: latest.run_session_id } : null }];
  };
  const find = (id: number) => [...n.state.open, ...n.state.recent].find((r) => r.id === id);
  const sync = (r: NightRun) => structuredClone(r);
  return {
    tidyStores: () => Promise.resolve({ stores: stores() }),
    tidyPlan: (input) => {
      if (input.limit?.trim().endsWith('%')) return Promise.reject(new Error('eye has no weekly plan data for Claude Code, so a weekly limit cannot be checked.'));
      if (n.state.open.some((r) => r.kind === 'memory')) return Promise.reject(new Error(`a tidy of ${TITLE} is already planned`));
      const run = n.run({ kind: 'memory', folder: `Tidy memory: ${TITLE}`, prompt: `Tidy memory: ${TITLE}`, isolation: 'copy' });
      n.state.open.push(run);
      n.count();
      return Promise.resolve({ run: sync(run), note: null });
    },
    tidyDiff: (id) => (find(id) ? Promise.resolve({ text: DIFF }) : Promise.reject(new Error('no such run'))),
    tidyApply: (id) => {
      const r = find(id);
      if (!r?.tidy?.can_apply) return Promise.reject(new Error('this result cannot be applied'));
      finish(r, 'applied');
      return Promise.resolve({ ok: true, run: sync(r) });
    },
    tidyUndo: (id) => {
      const r = find(id);
      if (!r?.tidy?.can_undo) return Promise.reject(new Error(`run ${id} is not applied, so there is nothing to undo`));
      finish(r, 'undone');
      return Promise.resolve({ ok: true, run: sync(r), kept: null });
    },
  };
}
