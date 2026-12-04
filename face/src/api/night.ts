// Shapes of the night shift (GET /api/night and the calls that change it, docs/api.md).

import type { Tidy } from './tidy';

export type NightIsolation = 'worktree' | 'copy';

/** One night-shift run (GET /api/night, a card's `night`). The report is untrusted output: render it as text. */
export interface NightRun {
  id: number;
  /** `memory`: a tidy of a memory store (see `tidy`). Its `folder` and `prompt` hold a label, never the memory folder's path. */
  kind: 'idea' | 'session' | 'memory';
  idea_id: number | null;
  session_id: string | null;
  agent: string;
  switch: boolean;
  folder: string;
  prompt: string;
  /** The local date (YYYY-MM-DD) of the night it is planned for. */
  night: string;
  status: 'planned' | 'running' | 'done' | 'failed' | 'stopped' | 'skipped';
  why: string | null;
  limit: { kind: 'weekly' | 'tokens' | 'minutes'; value: number; text: string } | null;
  run_session_id: string | null;
  worktree: string | null;
  branch: string | null;
  base_ref: string | null;
  started_at: number | null;
  ended_at: number | null;
  duration_ms: number | null;
  report: string | null;
  diff_stat: string | null;
  created_at: number;
  /** How the run keeps the folder safe: a git worktree of the repo, or a separate copy (the original fully locked). */
  isolation: NightIsolation;
  /** A tidy of memory (kind `memory`): its state, counts, names and sentences. */
  tidy?: Tidy;
  /** Detail cards only: tokens the run's session used, and whether its worktree has uncommitted changes. */
  tokens?: number;
  uncommitted?: boolean;
}

/** GET /api/night: the switch, the window, and the runs. */
export interface NightState {
  enabled: boolean;
  window: string;
  parallel: number;
  /** `[night] isolation`: what a new plan starts with. */
  isolation: NightIsolation;
  quiet_minutes: number;
  in_window: boolean;
  planned: number;
  open: NightRun[];
  recent: NightRun[];
}

/** POST /api/night/plan: an idea (`idea_id`) or a session to continue (`session_id`, with `prompt`). */
export interface NightPlanInput {
  idea_id?: number;
  session_id?: string;
  prompt?: string;
  /** `30%`, `2M`, `500k`, `90m`, `2h`; empty: none. */
  limit?: string;
  agent?: string;
  switch?: boolean;
  isolation?: NightIsolation;
}
