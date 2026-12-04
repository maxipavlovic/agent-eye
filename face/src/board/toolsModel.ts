import type { ToolsCarried, ToolsProgram, ToolsTool } from '../api/types';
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

/** How calls end, in the order the tooltip and the table list them. */
export const OUTCOMES: Array<[keyof Omit<Counts, 'calls'>, string]> = [
  ['errors', 'failed'],
  ['blocked', 'blocked'],
  ['declined', 'declined'],
  ['interrupted', 'stopped by you'],
  ['unknown', 'to a tool that does not exist'],
];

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
  /** The columns after the bar, as text. */
  cells: string[];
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

function tipOfCalls(title: string, c: Counts): Pick<TipState, 'title' | 'lines'> {
  return { title, lines: [{ strong: count(c.calls), text: 'calls' }, ...OUTCOMES.map(([k, label]) => ({ strong: count(c[k]), text: label }))] };
}

const countsOf = (t: Counts): Counts => ({ calls: t.calls, errors: t.errors, blocked: t.blocked, declined: t.declined, interrupted: t.interrupted, unknown: t.unknown });

function add(a: Counts, b: Counts): Counts {
  return { calls: a.calls + b.calls, errors: a.errors + b.errors, blocked: a.blocked + b.blocked, declined: a.declined + b.declined, interrupted: a.interrupted + b.interrupted, unknown: a.unknown + b.unknown };
}

const NONE: Counts = { calls: 0, errors: 0, blocked: 0, declined: 0, interrupted: 0, unknown: 0 };

/** The three columns after the bar: calls, failed, blocked. */
const callCells = (c: Counts) => [count(c.calls), count(c.errors), count(c.blocked)];

/**
 * One agent's tools as rows, most calls first: a built-in tool is a row, and the tools of one MCP server are one row
 * (its counts added up) with the tools under it. A name that never ran is marked as not a real tool.
 */
export function callItems(tools: ToolsTool[], agent: string): BarItem[] {
  const mine = tools.filter((t) => t.agent === agent);
  const servers = new Map<string, ToolsTool[]>();
  const items: BarItem[] = [];
  for (const t of mine) {
    if (t.kind === 'mcp' && t.server) {
      servers.set(t.server, [...(servers.get(t.server) ?? []), t]);
      continue;
    }
    const c = countsOf(t);
    items.push({ key: t.tool, name: t.tool, full: t.tool, mark: t.kind === 'unknown' ? 'not a real tool' : undefined, value: t.calls, cells: callCells(c), tip: tipOfCalls(t.kind === 'unknown' ? `${t.tool} (not a real tool)` : t.tool, c) });
  }
  for (const [server, list] of servers) {
    const c = list.reduce((n, t) => add(n, countsOf(t)), NONE);
    const kids = list.map((t): BarItem => {
      const own = countsOf(t);
      return { key: t.tool, name: mcpToolName(t.tool), full: t.tool, value: t.calls, cells: callCells(own), tip: tipOfCalls(t.tool, own) };
    });
    const title = `${server} (MCP, ${list.length} tool${list.length === 1 ? '' : 's'})`;
    items.push({ key: `mcp:${server}`, name: server, full: server, mark: `MCP, ${list.length} tool${list.length === 1 ? '' : 's'}`, value: c.calls, cells: callCells(c), tip: tipOfCalls(title, c), kids });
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
