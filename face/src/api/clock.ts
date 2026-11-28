// Shapes of GET /api/clock (docs/api.md): whether a bad stretch was you or the model.

/** One local hour of the steering clock. */
export interface ClockHour {
  /** The local hour, 0 to 23. */
  h: number;
  prompts: number;
  corrections: number;
  interrupts: number;
  tool_calls: number;
  tool_errors: number;
  /** The median thinking measure of the main agent in this hour, in its own unit; null when it did not think. */
  think: number | null;
  think_n: number;
}

/** Prompts and corrections by time since the last break: `<1h`, `1-2h`, `2-4h`, `4h+`. */
export interface ClockBand {
  band: string;
  prompts: number;
  corrections: number;
}

/** A run of local hours from `from_h` up to but not including `to_h`, which may be the next day (18 to 6). */
export interface ClockRange {
  from_h: number;
  to_h: number;
}

/** A bad stretch with its part of the day, named by the server (morning 05-11, afternoon 12-16, evening 17-21, night 22-04, by its first hour). */
export interface ClockBad extends ClockRange {
  label: 'morning' | 'afternoon' | 'evening' | 'night';
}

/** `unmeasured`: your side is clear but nothing on the model's side was measured, so it cannot be said whose it was. */
export type ClockVerdictKind = 'you' | 'model' | 'both' | 'unmeasured' | 'none' | 'too_few';

/** The turn events an agent can report at all; one it lacks is no signal, not zero. */
export type ClockSignal = 'prompt' | 'end' | 'interrupt' | 'tool' | 'tool_error' | 'refusal' | 'think' | 'compact';

/** One agent's part of the clock: its own model side in the bad hours against its own other hours. */
export interface ClockAgent {
  agent: string;
  prompts: number;
  corrections: number;
  /** The unit of the agent's thinking measure, null when no thinking of it is in the window. */
  think: string | null;
  /** The unit of the agent's thinking measure, null when it reports none at all. */
  think_unit: string | null;
  /** Its thinking in the bad hours over its own elsewhere; null without that signal, enough data or bad hours. */
  think_ratio: number | null;
  tool_error_ratio: number | null;
  /** Why `think_ratio` is null although the agent reports thinking: "no worse hours to compare". Null otherwise. */
  think_note: string | null;
  tool_error_note: string | null;
  signals: ClockSignal[];
}

/** Why corrections are not judged, when they are not: switched off, or on with no enabled agent that can judge. */
export type ClockJudging = 'on' | 'off' | 'unavailable';

/** The quiet line for this moment; `offer` is true when the night shift is on, for a surface that can hand the work to it. */
export interface ClockHint {
  text: string;
  offer: boolean;
}

/** GET /api/clock?weeks=N: whether a bad stretch was you or the model. */
export interface ClockReport {
  enabled: boolean;
  /** Corrections are judged by a model. */
  llm: boolean;
  judging: ClockJudging;
  /** One short sentence when `judging` is not `on`, else null. */
  judging_reason: string | null;
  hints: boolean;
  /** Breaks come from real idle time. */
  idle: boolean;
  from: string;
  to: string;
  prompts: number;
  corrections: number;
  /** Prompts in the window a model has not been asked about yet. */
  pending: number;
  /** Always 24 rows, in local time. */
  hours: ClockHour[];
  since_break: ClockBand[];
  /** The hours the verdict names (the sentence and the chart agree); empty for `none` and `too_few`. */
  bad: ClockBad[];
  /** The agent the hours' `think` values belong to; null when none thought. */
  think_agent: string | null;
  /** The agent the hours' `tool_calls` and `tool_errors` belong to (the one with the most tool calls); null when none called a tool. The verdict compares each agent with itself, so the strip shows one agent's. */
  tool_agent: string | null;
  verdict: {
    kind: ClockVerdictKind;
    /** How much more the bad hours are corrected. */
    you_ratio: number | null;
    you_n: number | null;
    /** The model's thinking in those hours over the rest. */
    think_ratio: number | null;
    tool_error_ratio: number | null;
    text: string;
  };
  /** Plain sentences that hold whatever the verdict says (your average, the trend, breaks, stops), each only when it rests on enough. */
  facts: string[];
  now: { in_bad: boolean; since_break_min: number | null; hint: ClockHint | null };
  agents: ClockAgent[];
}
