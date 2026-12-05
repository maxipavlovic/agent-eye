import type { ToolOutcomeName, ToolsCarried, ToolsProgram, ToolsServer, ToolsTool } from '../api/types';
import type { TipState } from './chartParts';

// What the TOOLS view shows and how it groups it. Every number is a count the server sent and every sentence is the
// server's own (`text`, `note`, `size_text`, `used_text`, `mark`, `filters.text`): nothing here works out a rate, a
// share, a sum or a sentence. An MCP server's row is the server's row, and the tools under it are the tools.

/** The counts of a tool, or of an MCP server's row. */
export interface Counts {
  calls: number;
  errors: number;
  blocked: number;
  declined: number;
  interrupted: number;
  unknown: number;
}

/** How calls end, in the order the tooltip and the table list them: the count, how the server names the outcome, and the words. */
export const OUTCOMES: Array<[keyof Omit<Counts, 'calls'>, ToolOutcomeName, string]> = [
  ['errors', 'error', 'failed'],
  ['blocked', 'blocked', 'blocked'],
  ['declined', 'declined', 'declined'],
  ['interrupted', 'interrupted', 'stopped by you'],
  ['unknown', 'unknown', 'to a tool that does not exist'],
];

/** What shows where an agent's records cannot show how a call ended: never a 0. */
export const NOT_REPORTED = 'not reported';

/** The count of one outcome, or null where the agent does not report it (`agents[].outcomes`). */
export function countOf(c: Counts, key: keyof Omit<Counts, 'calls'>, outcomes: ToolOutcomeName[]): number | null {
  const outcome = OUTCOMES.find(([k]) => k === key)![1];
  return outcomes.includes(outcome) ? c[key] : null;
}

/** One row of a bar list: a tool, an MCP server with the tools under it, or a program. */
export interface BarItem {
  key: string;
  /** The name as shown (a tool under its server loses the `mcp__server__` front). */
  name: string;
  /** The whole name, for the tooltip and the `title`. */
  full: string;
  /** A small label after the name: "MCP, 3 tools", "not a real tool". */
  mark?: string;
  /** The number the bar is drawn from. */
  value: number;
  /** The columns after the bar, as text; null where the agent does not report it. */
  cells: Array<string | null>;
  tip: Pick<TipState, 'title' | 'lines'>;
  /** The tools under an MCP server, folded until opened. */
  kids?: BarItem[];
}

export const count = (n: number) => n.toLocaleString('en-GB');

/** The tool part of an MCP tool's name: `mcp__claude_ai_Slack__slack_search_public` is `slack_search_public`. Any other name stays. */
export function mcpToolName(tool: string): string {
  if (!tool.startsWith('mcp__')) return tool;
  const at = tool.lastIndexOf('__');
  return at > 4 ? tool.slice(at + 2) : tool;
}

/** A bar's width in percent of the largest row: a row that is not zero never shrinks below a sliver. */
export function barPercent(value: number, max: number): number {
  return max <= 0 || value <= 0 ? 0 : Math.max(2, Math.round((value / max) * 100));
}

function tipOfCalls(title: string, c: Counts, outcomes: ToolOutcomeName[]): Pick<TipState, 'title' | 'lines'> {
  return {
    title,
    lines: [
      { strong: count(c.calls), text: 'calls' },
      ...OUTCOMES.map(([k, , label]) => {
        const n = countOf(c, k, outcomes);
        return n === null ? { text: `${label}: ${NOT_REPORTED}` } : { strong: count(n), text: label };
      }),
    ],
  };
}

const countsOf = (t: Counts): Counts => ({ calls: t.calls, errors: t.errors, blocked: t.blocked, declined: t.declined, interrupted: t.interrupted, unknown: t.unknown });

/** The three columns after the bar: calls, failed, blocked. */
const callCells = (c: Counts, outcomes: ToolOutcomeName[]): Array<string | null> => {
  const n = (key: 'errors' | 'blocked') => countOf(c, key, outcomes);
  return [count(c.calls), ...[n('errors'), n('blocked')].map((v) => (v === null ? null : count(v)))];
};

/**
 * One agent's tools as rows, most calls first: a built-in tool is a row, and an MCP server is one row (the server's own
 * row, with its counts) with its tools under it. A name that never ran is marked as not a real tool.
 */
export function callItems(tools: ToolsTool[], servers: ToolsServer[], agent: string, outcomes: ToolOutcomeName[]): BarItem[] {
  const items: BarItem[] = [];
  for (const t of tools.filter((x) => x.agent === agent && x.kind !== 'mcp')) {
    const c = countsOf(t);
    items.push({ key: t.tool, name: t.tool, full: t.tool, mark: t.kind === 'unknown' ? 'not a real tool' : undefined, value: t.calls, cells: callCells(c, outcomes), tip: tipOfCalls(t.kind === 'unknown' ? `${t.tool} (not a real tool)` : t.tool, c, outcomes) });
  }
  for (const s of servers.filter((x) => x.agent === agent)) {
    const c = countsOf(s);
    const kids = tools.filter((t) => t.agent === agent && t.kind === 'mcp' && t.server === s.server).map((t): BarItem => {
      const own = countsOf(t);
      return { key: t.tool, name: mcpToolName(t.tool), full: t.tool, value: t.calls, cells: callCells(own, outcomes), tip: tipOfCalls(t.tool, own, outcomes) };
    });
    items.push({ key: `mcp:${s.server}`, name: s.server, full: s.server, mark: s.mark, value: s.calls, cells: callCells(c, outcomes), tip: tipOfCalls(`${s.server} (${s.mark})`, c, outcomes), kids });
  }
  return items.sort((a, b) => b.value - a.value || a.name.localeCompare(b.name));
}

/** The programs that start commands, as rows: the lines that started a command with each, then the lines that used it. */
export function programItems(programs: ToolsProgram[]): BarItem[] {
  return programs.map((p) => ({
    key: p.program, name: p.program, full: p.program, value: p.starts, cells: [count(p.starts), count(p.lines)],
    tip: { title: p.program, lines: [{ strong: count(p.starts), text: 'lines began a command with it' }, { strong: count(p.lines), text: 'lines used it' }] },
  }));
}

const KINDS: Record<string, string> = { instructions: 'instructions', memory: 'memory', mcp: 'MCP', skill: 'skill' };

export const kindText = (kind: string) => KINDS[kind] ?? kind;

/** The columns of CARRIED that sort: the size, how many sessions used it, and how many sessions carried it. */
export type CarriedSortKey = 'size' | 'used' | 'sessions';

export interface CarriedSort {
  key: CarriedSortKey;
  dir: 'asc' | 'desc';
}

/** The number a column sorts by, never its text; null where eye cannot see it ("unknown" size, "not reported" use). */
export function carriedValue(r: ToolsCarried, key: CarriedSortKey): number | null {
  if (key === 'size') return r.tokens_known ? r.tokens : null;
  return key === 'used' ? r.used : r.sessions;
}

/**
 * The rows by one column, or as they are with none picked (the server's order: carried but unused first). A row whose
 * number is unknown is last whichever way the column goes, and rows with the same number keep the server's order.
 */
export function sortCarried(rows: ToolsCarried[], sort: CarriedSort | null): ToolsCarried[] {
  if (!sort) return rows;
  const sign = sort.dir === 'asc' ? 1 : -1;
  return rows
    .map((row, at) => ({ row, at, n: carriedValue(row, sort.key) }))
    .sort((a, b) => (a.n === null || b.n === null ? Number(a.n === null) - Number(b.n === null) : (a.n - b.n) * sign) || a.at - b.at)
    .map((x) => x.row);
}

/** What a press on a column does: it picks the column, biggest first; a press on the picked column flips the direction. */
export function nextSort(now: CarriedSort | null, key: CarriedSortKey): CarriedSort {
  return now?.key === key ? { key, dir: now.dir === 'desc' ? 'asc' : 'desc' } : { key, dir: 'desc' };
}

/** The agents that carry something, in the order the server listed them first. */
export function carriedAgents(rows: ToolsCarried[]): string[] {
  return [...new Set(rows.map((r) => r.agent))];
}
