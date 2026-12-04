// Shapes of GET /api/tools (docs/api.md): the tool calls of the last days and what each agent carries.

/** How a call ended, as the server words it. */
export type ToolOutcomeName = 'ok' | 'error' | 'blocked' | 'declined' | 'interrupted' | 'unknown';

/** The calls of one agent. Every number is a count; `text` is the server's own sentence about them. */
export interface ToolsAgent {
  agent: string;
  /** The ways a call can end that the agent's records show. A count of any other is "not reported", never 0. */
  outcomes: ToolOutcomeName[];
  calls: number;
  /** Calls that ran and went wrong. */
  errors: number;
  /** Refused before they ran: the permission checker, a rule or a hook. */
  blocked: number;
  /** You said no and the agent went on. */
  declined: number;
  /** You stopped it at the prompt. */
  interrupted: number;
  /** Calls to a tool that does not exist. */
  unknown: number;
  /** The size of what the calls put back into the conversation. */
  out_bytes: number;
  /** How many of the calls ran inside sub-agents. */
  sub_calls: number;
  /** The part of the calls that ran inside sub-agents, 0 to 1. */
  sub_share: number;
  /** "70,456 calls, 74% inside sub-agents. 2.9% failed, 51 blocked." */
  text: string;
}

export type ToolKind = 'builtin' | 'mcp' | 'unknown';

/** One tool of one agent. */
export interface ToolsTool {
  agent: string;
  /** The name as the agent writes it (`Bash`, `mcp__<server>__<tool>`). */
  tool: string;
  /** `unknown` is a name that was only ever called and never ran. */
  kind: ToolKind;
  /** The MCP server's display name, for an MCP tool. */
  server: string | null;
  calls: number;
  errors: number;
  blocked: number;
  declined: number;
  interrupted: number;
  unknown: number;
  out_bytes: number;
  sub_calls: number;
}

/** A shell program: the lines where it started a command, and every line that used it. */
export interface ToolsProgram {
  program: string;
  starts: number;
  lines: number;
}

/** Programs used mostly after a pipe, with the lines that used each only there. */
export interface ToolsFilters {
  programs: Array<{ program: string; piped: number }>;
  /** "Used as filters after a pipe: head, grep, tail, cut." Empty when there are none. */
  text: string;
}

export type CarriedKind = 'instructions' | 'memory' | 'mcp' | 'skill';

/** One thing an agent loads into every session. */
export interface ToolsCarried {
  agent: string;
  kind: CarriedKind;
  name: string;
  /** `global`, `project`, `plugin`, `connector`, `built-in`, `config` or `other`. */
  from: string;
  /** About how many tokens it takes in a session; null when eye cannot see its size. */
  tokens: number | null;
  tokens_known: boolean;
  /** In how many of its `sessions` it was used; null when eye cannot see use ("not reported", never 0). */
  used: number | null;
  /** The sessions of the window that carried it. */
  sessions: number;
  /** The server's sentence about the row. */
  note: string;
}

/** GET /api/tools. */
export interface ToolsReport {
  days: number;
  from: string;
  to: string;
  agents: ToolsAgent[];
  /** Most calls first. */
  tools: ToolsTool[];
  /** The programs that start commands, the ones that start most first. */
  programs: ToolsProgram[];
  filters: ToolsFilters;
  /** All agents in one list, carried but unused first. */
  carried: ToolsCarried[];
  /** Sessions whose tool calls are not counted yet. */
  backfill_left: number;
}
