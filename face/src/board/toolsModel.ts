import type { ToolOutcomeName, ToolsCarried, ToolsProgram, ToolsTool } from '../api/types';
import { tok } from '../format';
import type { TipState } from './chartParts';

// What the TOOLS view shows and how it groups it. Every number is a count the server sent and every sentence is the
// server's own (`text`, `note`, `filters.text`): nothing here works out a rate, a share or a sentence. The only sums are
// a folded MCP server's header, which adds up the counts of the tools under it.

/** The counts of a tool, or of an MCP server's tools added up. */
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

function add(a: Counts, b: Counts): Counts {
  return { calls: a.calls + b.calls, errors: a.errors + b.errors, blocked: a.blocked + b.blocked, declined: a.declined + b.declined, interrupted: a.interrupted + b.interrupted, unknown: a.unknown + b.unknown };
}

const NONE: Counts = { calls: 0, errors: 0, blocked: 0, declined: 0, interrupted: 0, unknown: 0 };

/** The three columns after the bar: calls, failed, blocked. */
const callCells = (c: Counts, outcomes: ToolOutcomeName[]): Array<string | null> => {
  const n = (key: 'errors' | 'blocked') => countOf(c, key, outcomes);
  return [count(c.calls), ...[n('errors'), n('blocked')].map((v) => (v === null ? null : count(v)))];
};

/**
 * One agent's tools as rows, most calls first: a built-in tool is a row, and the tools of one MCP server are one row
 * (its counts added up) with the tools under it. A name that never ran is marked as not a real tool.
 */
export function callItems(tools: ToolsTool[], agent: string, outcomes: ToolOutcomeName[]): BarItem[] {
  const mine = tools.filter((t) => t.agent === agent);
  const servers = new Map<string, ToolsTool[]>();
  const items: BarItem[] = [];
  for (const t of mine) {
    if (t.kind === 'mcp' && t.server) {
      servers.set(t.server, [...(servers.get(t.server) ?? []), t]);
      continue;
    }
    const c = countsOf(t);
    items.push({ key: t.tool, name: t.tool, full: t.tool, mark: t.kind === 'unknown' ? 'not a real tool' : undefined, value: t.calls, cells: callCells(c, outcomes), tip: tipOfCalls(t.kind === 'unknown' ? `${t.tool} (not a real tool)` : t.tool, c, outcomes) });
  }
  for (const [server, list] of servers) {
    const c = list.reduce((n, t) => add(n, countsOf(t)), NONE);
    const kids = list.map((t): BarItem => {
      const own = countsOf(t);
      return { key: t.tool, name: mcpToolName(t.tool), full: t.tool, value: t.calls, cells: callCells(own, outcomes), tip: tipOfCalls(t.tool, own, outcomes) };
    });
    const title = `${server} (MCP, ${list.length} tool${list.length === 1 ? '' : 's'})`;
    items.push({ key: `mcp:${server}`, name: server, full: server, mark: `MCP, ${list.length} tool${list.length === 1 ? '' : 's'}`, value: c.calls, cells: callCells(c, outcomes), tip: tipOfCalls(title, c, outcomes), kids });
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

/** "about 1.7k tokens", or "unknown": a size eye cannot see is never shown as a number. */
export function sizeText(c: ToolsCarried): string {
  return c.tokens === null || !c.tokens_known ? 'unknown' : `about ${tok(c.tokens)} tokens`;
}

/** "used in 4 of 98", or "not reported": use eye cannot see is never shown as 0. */
export function usedText(c: ToolsCarried): string {
  return c.used === null ? 'not reported' : `used in ${count(c.used)} of ${count(c.sessions)}`;
}

const KINDS: Record<string, string> = { instructions: 'instructions', memory: 'memory', mcp: 'MCP', skill: 'skill' };

export const kindText = (kind: string) => KINDS[kind] ?? kind;

/** The agents that carry something, in the order the server listed them first. */
export function carriedAgents(rows: ToolsCarried[]): string[] {
  return [...new Set(rows.map((r) => r.agent))];
}
