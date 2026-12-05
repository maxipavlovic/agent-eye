// @vitest-environment happy-dom
import { afterEach, beforeAll, describe, expect, it, vi } from 'vitest';
import type { Source, ToolsReport } from '../api/types';
import { demoTools, emptyTools } from '../data/toolsSample';
import { demoUsage } from '../data/usageSample';
import { fixtureSource } from '../data/fixture';
import { keepPrefsLocal } from '../prefs';
import { LOOKS } from '../testing/looks';
import { mountBoard, unmount } from '../testing/mount';
import { usagePanel } from './Usage';

const CLAUDE = { id: 'claude', name: 'Claude Code', short: 'Claude', default: true };
const CODEX = { id: 'codex', name: 'Codex CLI', short: 'Codex', default: false };
const AGENTS = async () => ({ agents: [CLAUDE, CODEX] });

describe.each(LOOKS)('$name', ({ Root }) => {
  beforeAll(() => {
    keepPrefsLocal();
    globalThis.matchMedia ??= ((q: string) => ({ matches: false, media: q, addEventListener() {}, removeEventListener() {}, addListener() {}, removeListener() {}, onchange: null, dispatchEvent: () => false })) as typeof matchMedia;
    Element.prototype.scrollIntoView ??= () => {};
    Element.prototype.scrollTo ??= () => {};
  });

  afterEach(() => {
    usagePanel.value = false;
    unmount();
  });

  const press = (root: HTMLElement, text: string) => ([...root.querySelectorAll('.usage button')].find((b) => b.textContent === text) as HTMLButtonElement).click();

  /** The board with TOOLS open over `report` (or the sample). */
  async function open(report: (days: number) => ToolsReport = demoTools, over: Partial<Source> = {}) {
    const tools = vi.fn(async (d: number) => report(d));
    const { root } = await mountBoard(Root, { ...fixtureSource(), agents: AGENTS, usage: async (d) => demoUsage(d), tools, ...over });
    ([...root.querySelectorAll('header.hd button')].find((b) => b.textContent === 'USAGE') as HTMLButtonElement).click();
    await vi.waitFor(() => expect(root.querySelector('.usage')).not.toBeNull());
    press(root, 'TOOLS');
    await vi.waitFor(() => expect(root.querySelector('.usage .acts button[aria-pressed=true]')!.textContent).toBe('TOOLS'));
    await vi.waitFor(() => expect(root.querySelector('.usage')!.textContent).not.toContain('Loading'));
    return { root, tools };
  }

  const headings = (root: HTMLElement) => [...root.querySelectorAll('.usage .sec h4')].map((e) => e.firstChild!.textContent);
  const rows = (root: HTMLElement) => [...root.querySelectorAll('.usage .tvtab .tvc:not(.head)')].map((r) => [...r.querySelectorAll('[role=cell]')].map((c) => c.textContent));
  const agentBlock = (root: HTMLElement, name: string) => [...root.querySelectorAll('.usage .tvagent')].find((b) => b.querySelector('h5')!.textContent === name)!;

  describe('the TOOLS view', () => {
    it('is a third view of USAGE: CARRIED first, then CALLS and PROGRAMS, in a wider panel', async () => {
      const { root, tools } = await open();
      expect(tools).toHaveBeenCalledWith(7);
      expect(headings(root)).toEqual(['CARRIED', 'CALLS', 'PROGRAMS']);
      expect(root.querySelector('aside.pagewrap')!.classList.contains('wide')).toBe(true);
      // the cost view is not drawn beside it, and its split buttons are gone
      expect(root.querySelector('.usage .ubars')).toBeNull();
      expect(root.querySelector('.usage')!.textContent).not.toContain('BY PROJECT');
      expect(root.querySelector('.usage .umeta')!.textContent).toContain('Names and counts only');
      expect([...root.querySelectorAll('.usage .acts')[0]!.querySelectorAll('button')].map((b) => [b.textContent, b.getAttribute('aria-pressed')])).toEqual([['COST', 'false'], ['TOOLS', 'true']]);
      press(root, 'COST');
      await vi.waitFor(() => expect(root.querySelector('.usage .ubars')).not.toBeNull());
      expect(root.querySelector('aside.pagewrap')!.classList.contains('wide')).toBe(false);
      expect(root.querySelector('.usage .tvtab')).toBeNull();
    });

    it('asks for a month when MONTH is pressed, and closes with Esc', async () => {
      const { root, tools } = await open();
      press(root, 'MONTH');
      await vi.waitFor(() => expect(tools).toHaveBeenLastCalledWith(30));
      window.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape' }));
      await vi.waitFor(() => expect(root.querySelector('.usage')).toBeNull());
    });

    it('says so when nothing is counted, and when the engine cannot report tools', async () => {
      const { root } = await open((d) => ({ ...emptyTools(d), backfill_left: 12 }));
      expect(root.querySelector('.uempty')!.textContent).toContain('12 to go');
      expect(root.querySelector('.usage .tvtab')).toBeNull();
      unmount();
      usagePanel.value = false;
      const failed = await open(demoTools, { tools: async () => { throw new Error('404'); } });
      await vi.waitFor(() => expect(failed.root.querySelector('.usage')!.textContent).toContain('cannot report tools'));
    });
  });

  describe('CARRIED', () => {
    it('is one table of every agent in the server\'s order, with a help line on where to switch things off', async () => {
      const { root } = await open();
      const r = demoTools(7);
      expect(rows(root).slice(0, 4).map((c) => c.slice(0, 3))).toEqual(r.carried.slice(0, 4).map((c) => [expect.any(String), expect.any(String), c.name]));
      // each fact once: the cells say the size and the use, and the note is left out when they say it all
      expect(rows(root)[0]).toEqual(['Claude', 'MCP', 'Claude Data', 'connector', 'about 900 tokens', 'used in 0 of 62']);
      expect(rows(root).find((c) => c[2] === 'docs')).toEqual(['Codex', 'MCP', 'docs', 'config', 'unknown', 'used in 0 of 5', 'Configured.']);
      expect(root.querySelector('.tvhelp')!.textContent).toBe(r.carried_text);
      expect(root.querySelector('.tvhelp')!.textContent).toContain('/doctor');
      expect(root.querySelector('.tvhelp')!.textContent).toContain('Loaded and used are seen for Claude Code');
      expect(root.querySelector<HTMLElement>('.usage .sec h4 b')!.textContent).toBe(String(r.carried.length));
    });

    it('says "not reported" for use eye cannot see and "unknown" for a size it cannot see, never 0', async () => {
      const { root } = await open();
      const all = rows(root);
      const memory = all.find((c) => c[1] === 'memory')!;
      expect(memory.slice(4, 6)).toEqual(['about 4.6k tokens', 'always loaded']);
      const codex = all.find((c) => c[0] === 'Codex' && c[1] === 'MCP')!;
      expect(codex.slice(4, 6)).toEqual(['unknown', 'used in 0 of 5']);
      const skill = all.find((c) => c[0] === 'Codex' && c[1] === 'skill')!;
      expect(skill.slice(4, 6)).toEqual(['about 180 tokens', 'not reported']);
    });

    it('the memory row opens its detail: what eye found in the memory, and TIDY MEMORY TONIGHT; no other row does', async () => {
      const { root } = await open();
      const buttons = [...root.querySelectorAll('.usage .tvtab .tvc:not(.head) button')];
      expect(buttons.map((b) => b.textContent)).toEqual(['memory index']);
      expect(root.querySelector('.usage .tvdetail')).toBeNull();
      const b = buttons[0] as HTMLButtonElement;
      expect(b.getAttribute('aria-expanded')).toBe('false');
      b.click();
      await vi.waitFor(() => expect(root.querySelector('.usage .tvdetail')).not.toBeNull());
      expect(b.getAttribute('aria-expanded')).toBe('true');
      const detail = root.querySelector('.usage .tvdetail')!;
      expect(detail.getAttribute('role')).toBe('row');
      // the engine's findings are shown as written, then the tidy
      expect([...detail.querySelectorAll('.nreport li')].map((l) => l.textContent)[0]).toContain('77% of the limit');
      const tidy = [...detail.querySelectorAll('button')].map((x) => x.textContent);
      expect(tidy).toEqual(['TIDY MEMORY TONIGHT']);
      // the detail does not turn into a row of the table's own cells
      expect(rows(root).every((c) => c.length === 6 || c.length === 7)).toBe(true);
      b.click();
      await vi.waitFor(() => expect(root.querySelector('.usage .tvdetail')).toBeNull());
    });

    it('TIDY MEMORY TONIGHT in the memory row plans the store, and the row then says it is planned', async () => {
      const plans: unknown[] = [];
      const base = fixtureSource();
      const { root } = await open(demoTools, { tidyStores: base.tidyStores, tidyDiff: base.tidyDiff, tidyApply: base.tidyApply, tidyUndo: base.tidyUndo, tidyPlan: (i) => { plans.push(i); return base.tidyPlan(i); } });
      (root.querySelector('.usage .tvtab .tvc:not(.head) button') as HTMLButtonElement).click();
      await vi.waitFor(() => expect(root.querySelector('.usage .tvdetail')).not.toBeNull());
      ([...root.querySelectorAll('.usage .tvdetail button')].find((x) => x.textContent === 'TIDY MEMORY TONIGHT') as HTMLButtonElement).click();
      await vi.waitFor(() => expect(plans).toEqual([{ store: 'claude:memory index' }]));
      await vi.waitFor(() => expect(root.querySelector('.usage .tvdetail')!.textContent).toContain('A tidy is planned for the night of'));
    });

    it('filters by agent, and ALL brings every row back', async () => {
      const { root } = await open();
      const filter = root.querySelector('.tvfilter')!;
      expect([...filter.querySelectorAll('button')].map((b) => b.textContent)).toEqual(['ALL', 'CLAUDE', 'CODEX']);
      ([...filter.querySelectorAll('button')].find((b) => b.textContent === 'CODEX') as HTMLButtonElement).click();
      await vi.waitFor(() => expect(rows(root).every((c) => c[0] === 'Codex')).toBe(true));
      expect(rows(root)).toHaveLength(3);
      expect(filter.querySelector('[aria-pressed=true]')!.textContent).toBe('CODEX');
      ([...filter.querySelectorAll('button')].find((b) => b.textContent === 'ALL') as HTMLButtonElement).click();
      await vi.waitFor(() => expect(rows(root).length).toBeGreaterThan(10));
    });

    it('shows the first rows and opens the rest in place', async () => {
      const many: ToolsReport = { ...demoTools(7), carried: Array.from({ length: 22 }, (_, i) => ({ ...demoTools(7).carried[0]!, name: `server-${i}` })) };
      const { root } = await open(() => many);
      expect(rows(root)).toHaveLength(15);
      const more = root.querySelector<HTMLButtonElement>('.tvmore button')!;
      expect(more.textContent).toBe('+7 MORE');
      more.click();
      await vi.waitFor(() => expect(rows(root)).toHaveLength(22));
      expect(root.querySelector('.tvmore button')!.textContent).toBe('SHOW LESS');
    });
  });

  describe('sorting CARRIED', () => {
    const names = (root: HTMLElement) => rows(root).map((c) => c[2]);
    const heads = (root: HTMLElement) => [...root.querySelectorAll('.usage .tvc.head .tvsortcell')] as HTMLElement[];
    const sortButton = (root: HTMLElement, label: string) => [...root.querySelectorAll('.usage .tvc.head .tvsort')].find((b) => b.firstChild!.textContent === label) as HTMLButtonElement;
    /** Which header says it is sorted, and which way. */
    const sorted = (root: HTMLElement) => heads(root).filter((h) => h.hasAttribute('aria-sort')).map((h) => [h.querySelector('button')!.firstChild!.textContent, h.getAttribute('aria-sort')]);
    const many = (n: number): ToolsReport => {
      const base = demoTools(7);
      // sizes 100..n*100 in the server's order, so a sort by size has to look at every row, not only the first 15
      return { ...base, carried: Array.from({ length: n }, (_, i) => ({ ...base.carried[4]!, name: `row-${i}`, tokens: ((i * 7) % n) * 100 + 100, size_text: `about ${((i * 7) % n) * 100 + 100} tokens`, used: i % 5, sessions: 10 + (i % 4) })) };
    };

    it('puts a button in the header of Size, Used and Sessions, none of them sorted until one is pressed, in the server\'s order', async () => {
      const { root } = await open();
      expect(heads(root).map((h) => h.querySelector('button')!.textContent)).toEqual(['Size', 'Used', 'Sessions']);
      expect(sorted(root)).toEqual([]);
      expect(names(root).slice(0, 3)).toEqual(demoTools(7).carried.slice(0, 3).map((c) => c.name));
    });

    it('sorts by the number on a press, biggest first, and a second press flips it; the picked header says which way', async () => {
      const { root } = await open(() => many(10));
      sortButton(root, 'Size').click();
      await vi.waitFor(() => expect(sorted(root)).toEqual([['Size', 'descending']]));
      const tokens = () => names(root).map((n) => many(10).carried.find((c) => c.name === n)!.tokens!);
      expect(tokens()).toEqual([...tokens()].sort((a, b) => b - a));
      sortButton(root, 'Size').click();
      await vi.waitFor(() => expect(sorted(root)).toEqual([['Size', 'ascending']]));
      expect(tokens()).toEqual([...tokens()].sort((a, b) => a - b));
      // another column takes the mark, biggest first again
      sortButton(root, 'Sessions').click();
      await vi.waitFor(() => expect(sorted(root)).toEqual([['Sessions', 'descending']]));
    });

    it('sorts the whole list before "+N MORE" cuts it, and the cut keeps its number', async () => {
      const { root } = await open(() => many(22));
      expect(rows(root)).toHaveLength(15);
      sortButton(root, 'Size').click();
      await vi.waitFor(() => expect(sorted(root)).toEqual([['Size', 'descending']]));
      // the 15 biggest of all 22 rows (sizes 100..2200), not the first 15 of the server's order sorted
      const want = many(22).carried.map((c) => c.tokens!).sort((a, b) => b - a).slice(0, 15);
      expect(rows(root).map((c) => Number(/about (\d+) tokens/.exec(c[4]!)![1]))).toEqual(want);
      expect(root.querySelector('.tvmore button')!.textContent).toBe('+7 MORE');
    });

    it('puts "unknown" and "not reported" last whichever way the column goes, and never sorts the words', async () => {
      const { root } = await open();
      const all = demoTools(7).carried;
      for (const dir of [1, 2]) {
        sortButton(root, 'Used').click();
        await vi.waitFor(() => expect(sorted(root)).toEqual([['Used', dir === 1 ? 'descending' : 'ascending']]));
        const cells = rows(root).map((c) => c[5]!);
        const unseen = cells.map((c) => /^used in/.test(c));
        // every row with a count comes before every row without one
        expect(unseen.indexOf(false)).toBe(unseen.filter(Boolean).length);
        expect(cells.filter((c) => /^used in/.test(c))).toHaveLength(all.filter((c) => c.used !== null).length);
      }
      sortButton(root, 'Size').click();
      await vi.waitFor(() => expect(sorted(root)).toEqual([['Size', 'descending']]));
      const sizes = rows(root).map((c) => c[4]!);
      expect(sizes.at(-1)).toBe('unknown');
      expect(sizes.indexOf('unknown')).toBe(sizes.length - 1);
      sortButton(root, 'Size').click();
      await vi.waitFor(() => expect(sorted(root)).toEqual([['Size', 'ascending']]));
      expect(rows(root).at(-1)![4]).toBe('unknown');
    });

    it('sorts within the agent that is picked, and keeps the sort when the agent changes', async () => {
      const { root } = await open();
      sortButton(root, 'Size').click();
      ([...root.querySelectorAll('.tvfilter button')].find((b) => b.textContent === 'CODEX') as HTMLButtonElement).click();
      await vi.waitFor(() => expect(rows(root).every((c) => c[0] === 'Codex')).toBe(true));
      expect(sorted(root)).toEqual([['Size', 'descending']]);
      expect(rows(root).map((c) => c[4])).toEqual(['about 620 tokens', 'about 180 tokens', 'unknown']);
    });
  });

  describe('CALLS', () => {
    it('opens each agent with the server\'s own sentence, then a row per tool with calls, failed and blocked', async () => {
      const { root } = await open();
      const claude = agentBlock(root, 'Claude');
      expect(claude.querySelector('.tvline')!.textContent).toBe(demoTools(7).agents[0]!.text);
      expect(agentBlock(root, 'Codex').querySelector('.tvline')!.textContent).toBe('2,267 calls. 4.7% failed. Not reported by the agent: blocked.');
      const bash = [...claude.querySelectorAll('.tvrow')].find((r) => r.querySelector('.tvtext')!.textContent === 'Bash')!;
      expect([...bash.querySelectorAll('.tvnum')].map((n) => n.textContent)).toEqual(['49,152', '1,737', '51']);
      expect([...claude.querySelectorAll('.tvcols .tvnum')].map((n) => n.textContent)).toEqual(['CALLS', 'FAILED', 'BLOCKED']);
    });

    it('folds the tools of an MCP server under it and opens them on a press', async () => {
      const { root } = await open();
      const claude = agentBlock(root, 'Claude');
      const slack = [...claude.querySelectorAll('button.tvfold')].find((b) => b.querySelector('.tvtext')!.textContent === 'Slack') as HTMLButtonElement;
      expect(slack.getAttribute('aria-expanded')).toBe('false');
      expect(slack.querySelector('.tvmark')!.textContent).toBe('MCP, 3 tools');
      expect(claude.textContent).not.toContain('slack_search_public');
      slack.click();
      await vi.waitFor(() => expect(claude.textContent).toContain('slack_search_public'));
      expect(slack.getAttribute('aria-expanded')).toBe('true');
      expect(claude.querySelectorAll('.tvrow.kid')).toHaveLength(3);
      // the server's row is the server's: it shows the counts of that row, not a sum of the tools under it
      const row = slack.closest('.tvrow')!;
      const sent = demoTools(7).servers.find((s) => s.server === 'Slack')!;
      expect(row.querySelector('.tvnum')!.textContent).toBe(sent.calls.toLocaleString('en-GB'));
    });

    it('marks a tool that does not exist as not a real tool', async () => {
      const { root } = await open();
      agentBlock(root, 'Claude').querySelector<HTMLButtonElement>('li.more button')!.click();
      await vi.waitFor(() => expect(agentBlock(root, 'Claude').querySelectorAll('.tvrow')).toHaveLength(14));
      const fake = [...agentBlock(root, 'Claude').querySelectorAll('.tvrow')].find((r) => r.querySelector('.tvtext')!.textContent === 'bash')!;
      expect(fake.querySelector('.tvmark')!.textContent).toBe('not a real tool');
    });

    it('shows a tooltip on every row: by hover, by focus and by the arrow keys, with declined and unknown in it', async () => {
      const { root } = await open();
      const claude = agentBlock(root, 'Claude');
      const group = claude.querySelector<HTMLElement>('[role=group]')!;
      group.dispatchEvent(new FocusEvent('focus'));
      await vi.waitFor(() => expect(claude.querySelector('.ctip')).not.toBeNull());
      expect(claude.querySelector('.ctip b')!.textContent).toBe('Bash');
      const lines = () => [...claude.querySelectorAll('.ctip p')].map((p) => p.textContent);
      expect(lines()).toEqual(['49,152calls', '1,737failed', '51blocked', '18declined', '15stopped by you', '0to a tool that does not exist']);
      group.dispatchEvent(new KeyboardEvent('keydown', { key: 'ArrowDown', bubbles: true }));
      await vi.waitFor(() => expect(claude.querySelector('.ctip b')!.textContent).toBe('WebFetch'));
      claude.querySelector<HTMLButtonElement>('li.more button')!.click();
      await vi.waitFor(() => expect(claude.querySelectorAll('.tvrow')).toHaveLength(14));
      group.dispatchEvent(new KeyboardEvent('keydown', { key: 'End', bubbles: true }));
      await vi.waitFor(() => expect(claude.querySelector('.ctip b')!.textContent).toBe('tradewind (MCP, 1 tool)'));
      claude.querySelectorAll('.tvrow')[12]!.dispatchEvent(new PointerEvent('pointerenter', { pointerType: 'mouse' }));
      await vi.waitFor(() => expect(claude.querySelector('.ctip b')!.textContent).toBe('bash (not a real tool)'));
      expect(lines().at(-1)).toBe('51to a tool that does not exist');
      group.dispatchEvent(new KeyboardEvent('keydown', { key: 'Home', bubbles: true }));
      await vi.waitFor(() => expect(claude.querySelector('.ctip b')!.textContent).toBe('Bash'));
      const rowsOf = [...claude.querySelectorAll('.tvrow')];
      rowsOf[2]!.dispatchEvent(new PointerEvent('pointerenter', { pointerType: 'mouse' }));
      await vi.waitFor(() => expect(claude.querySelector('.ctip b')!.textContent).toBe('WebSearch'));
      group.dispatchEvent(new FocusEvent('blur'));
      await vi.waitFor(() => expect(claude.querySelector('.ctip')).toBeNull());
    });

    it('shows a long list ten rows at a time with +N MORE', async () => {
      const { root } = await open();
      const claude = agentBlock(root, 'Claude');
      expect(claude.querySelectorAll('.tvrow')).toHaveLength(10);
      const more = claude.querySelector<HTMLButtonElement>('li.more button')!;
      expect(more.textContent).toBe('+4 MORE');
      more.click();
      await vi.waitFor(() => expect(claude.querySelectorAll('.tvrow')).toHaveLength(14));
    });

    it('says "not reported" where an agent\'s records cannot show an outcome, never 0', async () => {
      const { root } = await open();
      const command = [...agentBlock(root, 'Codex').querySelectorAll('.tvrow')].find((r) => r.querySelector('.tvtext')!.textContent === 'exec_command')!;
      // calls and failed are counts; blocked is not something Codex reports
      expect([...command.querySelectorAll('.tvnum')].map((n) => n.textContent)).toEqual(['1,820', '96', 'not reported']);
      expect(command.querySelectorAll('.tvnum.nr')).toHaveLength(1);
      // the agent that reports everything shows its zeros
      const bash = [...agentBlock(root, 'Claude').querySelectorAll('.tvrow')].find((r) => r.querySelector('.tvtext')!.textContent === 'WebFetch')!;
      expect([...bash.querySelectorAll('.tvnum')].map((n) => n.textContent)).toEqual(['4,790', '201', '0']);
      // the tooltip says so too
      command.dispatchEvent(new PointerEvent('pointerenter', { pointerType: 'mouse' }));
      await vi.waitFor(() => expect(agentBlock(root, 'Codex').querySelector('.ctip')).not.toBeNull());
      const lines = [...agentBlock(root, 'Codex').querySelectorAll('.ctip p')].map((p) => p.textContent);
      expect(lines).toEqual(['1,820calls', '96failed', 'blocked: not reported', '0declined', '0stopped by you', '0to a tool that does not exist']);
      // and so does the table
      const calls = [...root.querySelectorAll('.usage .sec')].find((s) => s.querySelector('h4')!.textContent!.startsWith('CALLS'))!;
      (calls.querySelector('.ctoggle') as HTMLButtonElement).click();
      await vi.waitFor(() => expect(calls.querySelector('.ctable')).not.toBeNull());
      const row = [...agentBlock(root, 'Codex').querySelectorAll('.ctable tbody tr')].find((r) => r.querySelector('th')!.textContent === 'exec_command')!;
      expect([...row.querySelectorAll('td')].map((d) => d.textContent)).toEqual(['1,820', '96', 'not reported', '0', '0', '0']);
    });

    it('has a table view with declined and unknown in their own columns', async () => {
      const { root } = await open();
      const calls = [...root.querySelectorAll('.usage .sec')].find((s) => s.querySelector('h4')!.textContent!.startsWith('CALLS'))!;
      (calls.querySelector('.ctoggle') as HTMLButtonElement).click();
      await vi.waitFor(() => expect(calls.querySelector('.ctable')).not.toBeNull());
      const claude = agentBlock(root, 'Claude');
      expect([...claude.querySelectorAll('.ctable th')].slice(0, 7).map((t) => t.textContent)).toEqual(['Tool', 'Calls', 'Failed', 'Blocked', 'Declined', 'Stopped', 'Unknown']);
      const bash = [...claude.querySelectorAll('.ctable tbody tr')].find((r) => r.querySelector('th')!.textContent === 'Bash')!;
      expect([...bash.querySelectorAll('td')].map((d) => d.textContent)).toEqual(['49,152', '1,737', '51', '18', '15', '0']);
      const fake = [...claude.querySelectorAll('.ctable tbody tr')].find((r) => r.querySelector('th')!.textContent!.startsWith('bash'))!;
      expect(fake.querySelector('th')!.textContent).toContain('not a real tool');
    });
  });

  describe('PROGRAMS', () => {
    it('ranks the programs as the server did, and says the filters in the server\'s words', async () => {
      const { root } = await open();
      const sec = [...root.querySelectorAll('.usage .sec')].find((s) => s.querySelector('h4')!.textContent!.startsWith('PROGRAMS'))!;
      expect([...sec.querySelectorAll('.tvrow .tvtext')].map((n) => n.textContent)).toEqual(demoTools(7).programs.slice(0, 10).map((p) => p.program));
      expect(sec.querySelector('.tvline')!.textContent).toBe('Used as filters after a pipe: head (20,058), tail (5,940), cut (4,952), sort (1,169).');
      const first = sec.querySelector('.tvrow')!;
      expect([...first.querySelectorAll('.tvnum')].map((n) => n.textContent)).toEqual(['8,100', '13,700']);
    });

    it('says why there is no failure rate per program', async () => {
      const { root } = await open();
      const note = [...root.querySelectorAll('.usage .tvhelp')].map((p) => p.textContent).find((t) => t!.includes('failure rate'))!;
      expect(note).toContain('There is no failure rate per program');
      expect(note).toContain('whole command failed');
    });

    it('has a table view of the programs and of the filters', async () => {
      const { root } = await open();
      const sec = [...root.querySelectorAll('.usage .sec')].find((s) => s.querySelector('h4')!.textContent!.startsWith('PROGRAMS'))!;
      (sec.querySelector('.ctoggle') as HTMLButtonElement).click();
      await vi.waitFor(() => expect(sec.querySelectorAll('.ctable')).toHaveLength(2));
      expect([...sec.querySelectorAll('.ctable')[1]!.querySelectorAll('tbody tr')].map((r) => r.textContent)).toContain('head20,058');
    });
  });

  describe('every number and sentence is the server\'s', () => {
    // a report whose sentences disagree with its numbers: the view shows what was sent and works out nothing
    const odd: ToolsReport = {
      ...emptyTools(7),
      agents: [{ agent: 'claude', outcomes: ['ok', 'error', 'blocked', 'declined', 'interrupted', 'unknown'], calls: 100, errors: 90, blocked: 0, declined: 0, interrupted: 0, unknown: 0, out_bytes: 0, sub_calls: 100, sub_share: 1, text: 'A quiet week.' }],
      tools: [{ agent: 'claude', tool: 'Bash', kind: 'builtin', server: null, calls: 100, errors: 90, blocked: 0, declined: 0, interrupted: 0, unknown: 0, out_bytes: 0, sub_calls: 100 }],
      carried: [{ agent: 'claude', kind: 'mcp', name: 'HiBob', from: 'connector', tokens: 1700, tokens_known: true, size_text: 'a good deal', used: 7, used_text: 'in constant use', sessions: 98, note: 'Nobody uses this.' }],
      filters: { programs: [{ program: 'head', piped: 5 }], text: 'Nothing is piped.' },
    };

    it('shows the sentence of an agent, a carried row and the filters as they were sent', async () => {
      const { root } = await open(() => odd);
      const text = root.querySelector('.usage')!.textContent!;
      expect(text).toContain('A quiet week.');
      expect(text).toContain('Nobody uses this.');
      expect(text).toContain('Nothing is piped.');
      // no rate, share or sentence of the face's own
      expect(text).not.toContain('90%');
      expect(text).not.toContain('inside sub-agents');
      expect(text).not.toContain('Loaded in 98 sessions, used in 7');
      // the numbers beside the sentence are the numbers sent
      // and the cells are the server's words, not ones worked out from the numbers
      expect(rows(root)[0]!.slice(4, 6)).toEqual(['a good deal', 'in constant use']);
      expect(text).not.toContain('about 1.7k tokens');
      expect(text).not.toContain('used in 7 of 98');
    });
  });
});
