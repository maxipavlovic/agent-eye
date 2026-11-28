// Shapes of GET /api/usage and a card's own usage (docs/api.md).

/** Tokens and the estimated cost of a group of messages (API-equivalent, not a bill). */
export interface UsageSum {
  input: number;
  output: number;
  cache_write: number;
  cache_read: number;
  total: number;
  /** null: no token of the group has a known price. */
  cost_usd: number | null;
  /** Tokens on a model without a price: counted in the totals, not in the cost. */
  unpriced_tokens: number;
}

export interface UsageRow extends UsageSum {
  name: string;
  /** Session rows only. */
  id?: string;
  agent?: string;
}

export interface UsageWeek extends UsageSum {
  from: string;
  to: string;
}

export interface UsageLimitWindow {
  label: string;
  used_percent: number;
  window_minutes: number | null;
  /** Unix ms. */
  resets_at: number | null;
  /** The window has reset since it was seen. */
  reset: boolean;
}

/** The plan limits one agent reported, as the newest seen. */
export interface UsageLimits {
  agent: string;
  name: string;
  /** Unix ms. */
  seen_at: number;
  plan: string | null;
  windows: UsageLimitWindow[];
  /** One sentence per window, with its age. */
  lines: string[];
}

/** GET /api/usage. */
export interface UsageReport {
  /** "API-equivalent estimate, not your bill". */
  estimate: string;
  days: number;
  from: string;
  to: string;
  by: 'project' | 'agent' | 'model' | 'session';
  rows: UsageRow[];
  totals: UsageSum;
  by_project: UsageRow[];
  by_agent: UsageRow[];
  by_model: UsageRow[];
  top_sessions: UsageRow[];
  /** The last four weeks, oldest first. */
  weeks: UsageWeek[];
  limits: UsageLimits[];
  /** Sessions whose usage is still being counted in the background. */
  backfill_left: number;
  /** Only when asked for with `series=project|model`. */
  series?: UsageSeries;
}

/** The cost of every day of the window, split by project or by model. */
export interface UsageSeries {
  by: 'project' | 'model';
  /** The five groups with the highest cost, biggest first, then "other" when anything folded into it. */
  keys: string[];
  /** Every local day of the window, oldest first; a group with no usage that day is missing from the maps. */
  days: UsageDay[];
}

export interface UsageDay {
  day: string;
  /** USD by key; a key whose tokens have no price is missing here but present in `tokens`. */
  cost: Record<string, number>;
  tokens: Record<string, number>;
}

/** A session's usage over its whole life (detail cards); null while it is not counted. */
export interface CardUsage extends UsageSum {
  estimate: string;
}
