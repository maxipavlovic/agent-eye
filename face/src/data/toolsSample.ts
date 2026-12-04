import type { ToolOutcomeName, ToolsAgent, ToolsCarried, ToolsReport, ToolsTool } from '../api/types';

// The demo board's TOOLS data, shaped like GET /api/tools. The counts are the order of magnitude of a real month of
// Claude Code use, with a little Codex beside it (the demo board lists these two agents). The face draws every number and sentence as given, so each
// `text` and `note` here is written out, as the server would write it.

const ZERO = { errors: 0, blocked: 0, declined: 0, interrupted: 0, unknown: 0 };

/** A tool with its counts; `out_bytes` is a made-up 2 KB a call, `sub_calls` three quarters of the calls. */
function tool(agent: string, name: string, calls: number, over: Partial<ToolsTool> = {}): ToolsTool {
  const server = /^mcp__(?:claude_ai_)?([^_]+(?:_[^_]+)*?)__/.exec(name)?.[1]?.replace(/_/g, ' ') ?? null;
  return { agent, tool: name, kind: server ? 'mcp' : 'builtin', server, calls, ...ZERO, out_bytes: calls * 2048, sub_calls: Math.round(calls * 0.75), ...over };
}

const CLAUDE: ToolsTool[] = [
  tool('claude', 'Bash', 49_152, { errors: 1_737, blocked: 51, declined: 18, interrupted: 15 }),
  tool('claude', 'WebFetch', 4_790, { errors: 201 }),
  tool('claude', 'WebSearch', 4_650, { errors: 12 }),
  tool('claude', 'Read', 4_230, { errors: 36 }),
  tool('claude', 'Write', 1_690, { errors: 8 }),
  tool('claude', 'Edit', 1_480, { errors: 4, declined: 5 }),
  tool('claude', 'Agent', 780, { errors: 3 }),
  tool('claude', 'mcp__claude_ai_Slack__slack_search_public', 402, { errors: 6 }),
  tool('claude', 'mcp__claude_ai_Slack__slack_read_channel', 180),
  tool('claude', 'mcp__claude_ai_Slack__slack_send_message', 80, { declined: 4 }),
  tool('claude', 'mcp__claude_ai_Gmail__search_threads', 226, { errors: 2 }),
  tool('claude', 'mcp__claude_ai_Claude_Docs__read', 195),
  tool('claude', 'mcp__claude_ai_Google_Drive__search_files', 108, { errors: 1 }),
  tool('claude', 'mcp__claude_ai_HiBob__commons_searchEmployees', 75),
  tool('claude', 'mcp__tradewind__catalog_search', 36, { errors: 2 }),
  tool('claude', 'bash', 51, { kind: 'unknown', errors: 51, unknown: 51, out_bytes: 51 * 90, sub_calls: 0 }),
];

const CODEX: ToolsTool[] = [
  tool('codex', 'shell', 1_820, { errors: 96, sub_calls: 0 }),
  tool('codex', 'apply_patch', 340, { errors: 9, sub_calls: 0 }),
  tool('codex', 'update_plan', 95, { sub_calls: 0 }),
  tool('codex', 'mcp__docs__search', 12, { errors: 1, sub_calls: 0 }),
];

const sum = (tools: ToolsTool[], key: 'calls' | 'errors' | 'blocked' | 'declined' | 'interrupted' | 'unknown' | 'out_bytes' | 'sub_calls') => tools.reduce((n, t) => n + t[key], 0);

/** What each agent's records can show: Codex reads a rule's refusal as a decline, so it never reports "blocked". */
const ALL_OUTCOMES: ToolOutcomeName[] = ['ok', 'error', 'blocked', 'declined', 'interrupted', 'unknown'];
const CODEX_OUTCOMES: ToolOutcomeName[] = ['ok', 'error', 'declined', 'interrupted', 'unknown'];

function agentOf(agent: string, tools: ToolsTool[], outcomes: ToolOutcomeName[], text: string): ToolsAgent {
  const calls = sum(tools, 'calls');
  const sub = sum(tools, 'sub_calls');
  return {
    agent, outcomes, calls, errors: sum(tools, 'errors'), blocked: sum(tools, 'blocked'), declined: sum(tools, 'declined'), interrupted: sum(tools, 'interrupted'),
    unknown: sum(tools, 'unknown'), out_bytes: sum(tools, 'out_bytes'), sub_calls: sub, sub_share: Math.round((sub / Math.max(1, calls)) * 1000) / 1000, text,
  };
}

const row = (agent: string, kind: ToolsCarried['kind'], name: string, from: string, tokens: number | null, used: number | null, sessions: number, note: string): ToolsCarried =>
  ({ agent, kind, name, from, tokens, tokens_known: tokens !== null, used, sessions, note });

/** The server lists what is carried but unused first, then the rest by what it takes. */
const CARRIED: ToolsCarried[] = [
  row('claude', 'mcp', 'Claude Data', 'connector', 900, 0, 62, 'Loaded in 62 sessions, never used.'),
  row('claude', 'mcp', 'connect', 'config', 2_400, 0, 19, 'Loaded in 19 sessions, never used.'),
  row('claude', 'skill', 'artifact-emulator', 'plugin', 130, 0, 98, 'Loaded in 98 sessions, never used.'),
  row('codex', 'mcp', 'docs', 'config', null, 0, 5, 'Configured, never used in 30 days.'),
  row('claude', 'mcp', 'G2', 'connector', 1_800, 2, 98, 'Loaded in 98 sessions, used in 2.'),
  row('claude', 'mcp', 'HiBob', 'connector', 1_700, 4, 98, 'Loaded in 98 sessions, used in 4.'),
  row('claude', 'memory', 'memory index', 'global', 4_600, null, 122, '77% of its limit · about 5 weeks left · 28 never opened'),
  row('claude', 'instructions', 'CLAUDE.md', 'global', 1_900, null, 122, 'Loaded in 122 sessions.'),
  row('claude', 'mcp', 'Slack', 'connector', 1_100, 38, 98, 'Loaded in 98 sessions, used in 38.'),
  row('claude', 'skill', 'frontend-design', 'plugin', 210, 6, 98, 'Loaded in 98 sessions, used in 6.'),
  row('claude', 'instructions', 'AGENTS.md', 'project', 800, null, 41, 'Loaded in 41 sessions.'),
  row('codex', 'instructions', 'AGENTS.md', 'global', 620, null, 5, 'Loaded at the start of every session.'),
  row('codex', 'skill', 'review', 'global', 180, null, 5, 'Configured. Use is not reported for Codex.'),
];

/** No tool calls yet: a new install, or the plain sample. */
export function emptyTools(days: number): ToolsReport {
  return { days, from: '2026-11-15', to: '2026-11-21', agents: [], tools: [], programs: [], filters: { programs: [], text: '' }, carried: [], backfill_left: 0 };
}

/** The demo board's TOOLS: Claude with sub-agents and MCP servers, a little Codex, and what each agent carries. */
export function demoTools(days: number): ToolsReport {
  const claude = agentOf('claude', CLAUDE, ALL_OUTCOMES, '68,125 calls, 75% inside sub-agents. 3.0% failed, 51 blocked, 27 declined, 15 stopped by you, 51 to tools that do not exist.');
  const codex = agentOf('codex', CODEX, CODEX_OUTCOMES, '2,267 calls. 4.7% failed. Not reported by the agent: blocked.');
  return {
    days, from: days === 7 ? '2026-11-23' : '2026-10-31', to: '2026-11-29',
    agents: [claude, codex],
    tools: [...CLAUDE, ...CODEX].sort((a, b) => b.calls - a.calls),
    programs: [
      { program: 'python3', starts: 8_100, lines: 13_700 },
      { program: 'git', starts: 4_770, lines: 4_770 },
      { program: 'grep', starts: 3_900, lines: 11_300 },
      { program: 'sed', starts: 3_100, lines: 7_000 },
      { program: 'cat', starts: 2_800, lines: 6_300 },
      { program: 'npm', starts: 1_900, lines: 2_050 },
      { program: 'cargo', starts: 1_240, lines: 1_300 },
      { program: 'curl', starts: 880, lines: 960 },
      { program: 'ls', starts: 760, lines: 1_850 },
      { program: 'docker', starts: 410, lines: 420 },
      { program: 'jq', starts: 150, lines: 410 },
      { program: '(script)', starts: 96, lines: 99 },
    ],
    filters: { programs: [{ program: 'head', piped: 20_058 }, { program: 'tail', piped: 5_940 }, { program: 'cut', piped: 4_952 }, { program: 'sort', piped: 1_169 }], text: 'Used as filters after a pipe: head (20,058), tail (5,940), cut (4,952), sort (1,169).' },
    carried: CARRIED,
    backfill_left: 0,
  };
}
