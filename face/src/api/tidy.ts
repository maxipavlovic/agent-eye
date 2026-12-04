// Shapes of tidying memory (`POST /api/memory/tidy`, a night run's `tidy`, docs/api.md). A tidy is a night run of
// kind `memory`: a night run proposes a tidier copy of one memory store, and eye applies it only when you say, after a
// backup. Every sentence is written by the engine; no field holds memory text or the memory folder's path.

import type { NightRun } from './night';

/** Where a tidy stands: `waiting` (the run has not ended), `proposed` (it can be applied), `not_safe` (it broke a rule), `live_changed` (the memory changed after the run started), `discarded`, `failed`, `applied` or `undone`. */
export type TidyState = 'waiting' | 'proposed' | 'not_safe' | 'live_changed' | 'discarded' | 'failed' | 'applied' | 'undone';

/** How big a store is, measured the same way before and after. */
export interface TidyCounts {
  lines: number;
  bytes: number;
  line_limit: number | null;
  byte_limit: number | null;
  /** The nearer limit, in percent; null where the agent names none. */
  percent: number | null;
  entries: number;
  files: number;
  oversized: number;
  long_lines: number;
}

/** A night run's `tidy` (kind `memory`). `after` and what follows it are null until the run has ended. */
export interface Tidy {
  store: string;
  agent: string;
  state: TidyState;
  can_apply: boolean;
  can_undo: boolean;
  /** Why APPLY is not offered, in words. */
  why_not: string | null;
  before: TidyCounts;
  after: TidyCounts | null;
  moved: number | null;
  reordered: number | null;
  shortened: number | null;
  archive: string | null;
  split: string[] | null;
  merged: string[] | null;
  /** Pairs of file names for you to look at; the run never resolves them. */
  near_duplicates: [string, string][] | null;
  contradictions: [string, string][] | null;
  /** The files that broke a rule of the tidy, with a sentence each. */
  problems: { file: string; what: string }[] | null;
  applied: { at: number; backup: string; undone_at: number | null } | null;
  /** The findings, one sentence each: print them as they are. */
  text: string[];
}

/** Where a store's latest tidy stands (a store row of `GET /api/memory`). */
export interface TidyRef {
  run: number;
  status: string;
  /** Null until the run has started. */
  state: TidyState | null;
  night: string;
  /** The session the run made, when there is one. */
  session: string | null;
}

/** One store of `GET /api/memory`, as far as a tidy needs it. */
export interface TidyStore {
  agent: string;
  /** A name, never a path. */
  store: string;
  /** `Claude · memory index (global)`. */
  title: string;
  tidy: TidyRef | null;
}

export interface TidyPlanInput {
  /** The store's name, or `agent:name`; left out when only one store is found. */
  store?: string;
  agent?: string;
  /** `30%`, `2M`, `500k`, `90m`, `2h`; empty: none. */
  limit?: string;
}

/** What the engine does for a tidy. `Source` has them. */
export interface TidySource {
  /** The stores that can be tidied and where their latest tidy stands (GET /api/memory); an older engine answers 404. */
  tidyStores(): Promise<{ stores: TidyStore[] }>;
  /** Plans a tidy of one store for tonight (POST /api/memory/tidy); the engine says why when it refuses. `note` is a sentence when the store needs little. */
  tidyPlan(input: TidyPlanInput): Promise<{ run: NightRun; note: string | null }>;
  /** What a tidy changed, as text (GET /api/night/:id/diff). It holds the text of memories: ask only when the person does. */
  tidyDiff(id: number): Promise<{ text: string }>;
  /** Backs the memory up and replaces it with the result (POST /api/night/:id/apply); the page asked first. */
  tidyApply(id: number): Promise<{ ok: boolean; run: NightRun }>;
  /** Puts back the backup APPLY made (POST /api/night/:id/undo); the page asked first. `kept` names the backup of the memory as it was, when it had changed since. */
  tidyUndo(id: number, evenIfChanged: boolean): Promise<{ ok: boolean; run: NightRun; kept: string | null }>;
}
