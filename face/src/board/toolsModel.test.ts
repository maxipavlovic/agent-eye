import { describe, expect, it } from 'vitest';
import type { ToolsCarried, ToolsServer, ToolsTool } from '../api/types';
import { barPercent, callItems, carriedAgents, countOf, kindText, mcpToolName, nextSort, NOT_REPORTED, OUTCOMES, programItems, sortCarried } from './toolsModel';

const ALL = ['ok', 'error', 'blocked', 'declined', 'interrupted', 'unknown'] as const;

const tool = (over: Partial<ToolsTool>): ToolsTool => ({ agent: 'claude', tool: 'Bash', kind: 'builtin', server: null, calls: 0, errors: 0, blocked: 0, declined: 0, interrupted: 0, unknown: 0, out_bytes: 0, sub_calls: 0, ...over });
const row = (over: Partial<ToolsCarried>): ToolsCarried => ({ agent: 'claude', kind: 'mcp', name: 'HiBob', from: 'connector', tokens: 1700, tokens_known: true, size_text: 'about 1.7k tokens', used: 4, used_text: 'used in 4 of 98', sessions: 98, note: '', ...over });
const server = (over: Partial<ToolsServer>): ToolsServer => ({ agent: 'claude', server: 'Slack', tools: 2, mark: 'MCP, 2 tools', calls: 0, errors: 0, blocked: 0, declined: 0, interrupted: 0, unknown: 0, out_bytes: 0, sub_calls: 0, ...over });

// the server's rows, as the server sends them: the counts are NOT the sum of the tools below (a made-up 999 shows it)
const servers = [server({ calls: 999, errors: 4, blocked: 1, tools: 2, mark: 'MCP, 2 tools' })];

describe('the names of tools', () => {
  it('lose the server front of an MCP tool and leave every other name alone', () => {
    expect(mcpToolName('mcp__claude_ai_Slack__slack_search_public')).toBe('slack_search_public');
    expect(mcpToolName('mcp__docs__search')).toBe('search');
    expect(mcpToolName('Bash')).toBe('Bash');
    expect(mcpToolName('mcp__alone')).toBe('mcp__alone');
  });

  it('give a bar the share of the largest row, never less than a sliver unless it is nothing', () => {
    expect(barPercent(50, 100)).toBe(50);
    expect(barPercent(1, 10_000)).toBe(2);
    expect(barPercent(0, 100)).toBe(0);
    expect(barPercent(5, 0)).toBe(0);
  });
});

describe('the rows of the calls', () => {
  const tools = [
    tool({ tool: 'Bash', calls: 100, errors: 7, blocked: 2, declined: 1 }),
    tool({ tool: 'mcp__claude_ai_Slack__slack_search_public', kind: 'mcp', server: 'Slack', calls: 60, errors: 3, declined: 2 }),
    tool({ tool: 'mcp__claude_ai_Slack__slack_send_message', kind: 'mcp', server: 'Slack', calls: 50, errors: 1, blocked: 1 }),
    tool({ tool: 'bash', kind: 'unknown', calls: 3, errors: 3, unknown: 3 }),
    tool({ agent: 'codex', tool: 'exec_command', calls: 9 }),
  ];


  it('put the tools of one MCP server under the server\'s own row, most calls first', () => {
    const items = callItems(tools, servers, 'claude', [...ALL]);
    expect(items.map((i) => [i.name, i.cells])).toEqual([
      ['Slack', ['999', '4', '1']],
      ['Bash', ['100', '7', '2']],
      ['bash', ['3', '3', '0']],
    ]);
    expect(items[0]!.mark).toBe('MCP, 2 tools');
    expect(items[0]!.kids!.map((k) => k.name)).toEqual(['slack_search_public', 'slack_send_message']);
    expect(items[0]!.kids![0]!.full).toBe('mcp__claude_ai_Slack__slack_search_public');
  });

  it('keep the agents apart, and mark a name that never ran as not a real tool', () => {
    expect(callItems(tools, servers, 'codex', ['ok', 'error', 'declined']).map((i) => i.name)).toEqual(['exec_command']);
    const fake = callItems(tools, servers, 'claude', [...ALL]).find((i) => i.name === 'bash')!;
    expect(fake.mark).toBe('not a real tool');
    expect(fake.tip.title).toContain('not a real tool');
  });

  it('say declined and unknown in the tooltip, with every other way a call ends', () => {
    const bash = callItems(tools, servers, 'claude', [...ALL]).find((i) => i.name === 'Bash')!;
    expect(bash.tip.lines.map((l) => `${l.strong} ${l.text}`)).toEqual([
      '100 calls', '7 failed', '2 blocked', '1 declined', '0 stopped by you', '0 to a tool that does not exist',
    ]);
    expect(OUTCOMES.map(([, , label]) => label)).toContain('declined');
  });
});

describe('an outcome the agent cannot report', () => {
  const t = tool({ agent: 'codex', tool: 'exec_command', calls: 20, errors: 3, blocked: 0, declined: 2 });
  const outcomes = ['ok', 'error', 'declined'] as const;

  it('is not reported in a cell, a tooltip line and a group row, and is never 0', () => {
    const [command] = callItems([t], [], 'codex', [...outcomes]);
    expect(command!.cells).toEqual(['20', '3', null]);
    expect(command!.tip.lines.map((l) => (l.strong ? `${l.strong} ${l.text}` : l.text))).toEqual([
      '20 calls', '3 failed', `blocked: ${NOT_REPORTED}`, '2 declined', `stopped by you: ${NOT_REPORTED}`, `to a tool that does not exist: ${NOT_REPORTED}`,
    ]);
    const mcp = tool({ agent: 'codex', tool: 'mcp__docs__search', kind: 'mcp', server: 'docs', calls: 5, errors: 1 });
    const docs = server({ agent: 'codex', server: 'docs', tools: 1, mark: 'MCP, 1 tool', calls: 5, errors: 1 });
    expect(callItems([mcp], [docs], 'codex', [...outcomes])[0]!.cells).toEqual(['5', '1', null]);
  });

  it('is a count where the agent does report it, even when the count is 0', () => {
    expect(countOf(t, 'blocked', [...ALL])).toBe(0);
    expect(countOf(t, 'blocked', [...outcomes])).toBeNull();
    expect(countOf(t, 'errors', [...outcomes])).toBe(3);
  });
});

describe('the rows of the programs', () => {
  it('draw the lines that started a command, then every line that used it', () => {
    const [git] = programItems([{ program: 'git', starts: 4_770, lines: 5_000 }]);
    expect(git).toMatchObject({ name: 'git', value: 4_770, cells: ['4,770', '5,000'] });
    expect(git!.tip.lines.map((l) => `${l.strong} ${l.text}`)).toEqual(['4,770 lines began a command with it', '5,000 lines used it']);
  });
});

describe('what is carried', () => {
  it('names the kinds, and lists the agents in the order the server gave them', () => {
    expect(['instructions', 'memory', 'mcp', 'skill', 'other'].map(kindText)).toEqual(['instructions', 'memory', 'MCP', 'skill', 'other']);
    expect(carriedAgents([row({ agent: 'codex' }), row({ agent: 'claude' }), row({ agent: 'codex' })])).toEqual(['codex', 'claude']);
  });
});

describe('sorting CARRIED', () => {
  // the server's order is carried-but-unused first; the sizes, uses and sessions are numbers and never read from the text
  const rows = [
    row({ name: 'a', tokens: 900, used: 0, sessions: 62, size_text: 'about 900 tokens' }),
    row({ name: 'b', tokens: 12_000, used: 4, sessions: 98, size_text: 'about 12k tokens' }),
    row({ name: 'c', tokens: null, tokens_known: false, size_text: 'unknown', used: null, used_text: 'not reported', sessions: 40 }),
    row({ name: 'd', tokens: 1700, used: 30, sessions: 98 }),
    row({ name: 'e', tokens: 300, used: 9, sessions: 5 }),
    row({ name: 'f', tokens: null, tokens_known: false, size_text: 'unknown', used: null, used_text: 'always loaded', sessions: 98 }),
  ];
  const names = (r: ToolsCarried[]) => r.map((x) => x.name).join('');

  it('leaves the server\'s order with no column picked', () => {
    expect(sortCarried(rows, null)).toBe(rows);
    expect(names(rows)).toBe('abcdef');
  });

  it('sorts by the number, not the text: 12k is bigger than 900 although "about 900" comes later as text', () => {
    expect(names(sortCarried(rows, { key: 'size', dir: 'desc' }))).toBe('bdaecf');
    expect(names(sortCarried(rows, { key: 'size', dir: 'asc' }))).toBe('eadbcf');
  });

  it('puts "unknown" and "not reported" last whichever way it goes, in the server\'s order among themselves', () => {
    for (const dir of ['asc', 'desc'] as const) {
      expect(names(sortCarried(rows, { key: 'size', dir })).slice(-2)).toBe('cf');
      expect(names(sortCarried(rows, { key: 'used', dir })).slice(-2)).toBe('cf');
    }
    expect(names(sortCarried(rows, { key: 'used', dir: 'desc' }))).toBe('debacf');
    expect(names(sortCarried(rows, { key: 'used', dir: 'asc' }))).toBe('abedcf');
  });

  it('sorts by sessions, a number every row has, and keeps the server\'s order among rows with the same number in both directions', () => {
    expect(names(sortCarried(rows, { key: 'sessions', dir: 'desc' }))).toBe('bdface');
    expect(names(sortCarried(rows, { key: 'sessions', dir: 'asc' }))).toBe('ecabdf');
  });

  it('does not change the rows it was given', () => {
    const before = names(rows);
    sortCarried(rows, { key: 'size', dir: 'asc' });
    expect(names(rows)).toBe(before);
  });

  it('picks a column biggest first, and a press on the picked column flips the direction', () => {
    const one = nextSort(null, 'size');
    expect(one).toEqual({ key: 'size', dir: 'desc' });
    const two = nextSort(one, 'size');
    expect(two).toEqual({ key: 'size', dir: 'asc' });
    expect(nextSort(two, 'size')).toEqual({ key: 'size', dir: 'desc' });
    expect(nextSort(two, 'used')).toEqual({ key: 'used', dir: 'desc' });
  });
});
