// Shapes of GET /api/memory (docs/api.md): how full each agent's memory is and what in it is unused, stale, oversized or
// repeated. Names and numbers only: no memory text is in any field. The sentences (`title`, `note`, `text`) are the
// server's, and a client shows them as they are.

import type { TidyRef } from './tidy';

/** The index file an agent loads, against its limit. */
export interface MemoryIndex {
  file: string;
  /** What counts toward the limit (front matter and block comments are left out). */
  lines: number;
  bytes: number;
  /** Null where the agent names no limit. */
  line_limit: number | null;
  byte_limit: number | null;
  /** The nearer limit, in percent; null without one. */
  percent: number | null;
  /** A quarter of the bytes the agent reads. */
  tokens: number;
  tokens_known: boolean;
  entries: number;
  /** What is left after the limit. */
  read_lines: number;
  read_bytes: number;
  /** The entries past the limit, by file name and the kind their front matter says. */
  cut: { count: number; entries: Array<{ file: string; kind: string | null }> };
  /** The kinds of the last ten entries, which a cut drops first. */
  tail: { entries: number; kinds: Array<{ kind: string; entries: number }> };
}

/** How much of the memory the sessions opened: `not_reported` when the agent's transcripts do not show it, `not_read` before it was read. */
export type MemoryUse =
  | { reported: false; state: 'not_reported' | 'not_read' }
  | {
    reported: true;
    state: 'read';
    /** How far back the transcripts reach (at most 30). */
    days: number;
    opened: number;
    never_opened: string[];
    never_count: number;
    /** Unix ms. */
    last_opened: number | null;
    files: Array<{ file: string; sessions: number; last: number }>;
  };

/** How the memory grows: `short` is fewer than 7 daily readings since the last trim. */
export type MemoryTrend =
  | { state: 'short' | 'flat'; days: number }
  | { state: 'growing'; days: number; bytes_per_day: number; weeks_left: number | null };

/** One memory store of one agent: `memory index`, `memory of <project>`. Never a path. */
export interface MemoryStore {
  agent: string;
  store: string;
  /** `global` (a folder every project shares) or `project`. */
  from: string;
  title: string;
  /** The line the CARRIED table shows. */
  note: string;
  /** Null when the agent loads no file or it is not there. */
  index: MemoryIndex | null;
  files: number;
  bytes: number;
  use: MemoryUse;
  /** For an agent that counts use itself (Codex). */
  recorded: { memories: number; never_used: number; last_used: number | null } | null;
  /** Files not changed and not opened for 30 days; null when that cannot be told. */
  stale: string[] | null;
  /** Topic files over 10 KB, largest first. */
  oversized: Array<{ file: string; bytes: number }>;
  /** Files that share at least 80% of their distinct words; null when there were too many to compare. */
  similar: Array<[string, string]> | null;
  /** Index entries without a file, and files the index does not list. */
  links: { missing: string[]; unlisted: string[] };
  trend: MemoryTrend;
  /** The findings, one sentence each. */
  text: string[];
  /** Where the store's latest tidy stands (a night run that proposes a tidier copy, `tidy.ts`); null when there is none. */
  tidy: TidyRef | null;
}

/** GET /api/memory. */
export interface MemoryReport {
  window_days: number;
  stores: MemoryStore[];
  /** The short names of the agents that keep no memory. */
  none: string[];
  /** A sentence for them; null when every agent keeps some. */
  text: string | null;
}
