// The TOOLS view of USAGE: what each agent carries, the calls and the shell programs. One flow reads the real route on
// the fixture home; the others answer it from the face's synthetic data, which also holds what the fixture home has no
// configs for (the carried list).
import type { Page } from '@playwright/test';
import { demoTools } from '../../face/src/data/toolsSample';
import { answerTools, expect, test } from '../support';

const openTools = async (board: Page) => {
  await board.getByRole('button', { name: 'USAGE' }).click();
  const panel = board.getByRole('complementary', { name: 'Usage' });
  await panel.getByRole('button', { name: 'TOOLS' }).click();
  await expect(panel.getByRole('heading', { name: /^CALLS/ })).toBeVisible();
  return panel;
};

test.describe('tools', () => {
  test('the real route: the server\'s sentence, a row per tool with its counts, and the programs', async ({ board }) => {
    const panel = await openTools(board);
    // 5 days of calls in the fixture home: the sentence is the server's, in the agent's own block
    const claude = panel.locator('.tvagent', { has: board.getByRole('heading', { name: 'Claude' }) });
    await expect(claude.locator('.tvline')).toContainText('300 calls, 57% inside sub-agents. 6.7% failed, 5 blocked, 10 declined, 5 to tools that do not exist.');
    await expect(claude.locator('.tvrow', { hasText: 'Bash' }).first()).toContainText('220');
    await expect(claude.locator('.tvrow', { hasText: 'bash' }).last()).toContainText('not a real tool');
    // an MCP server is the server's own row: its two tools, and the counts of five days of both (30 calls)
    const slack = claude.getByRole('button', { name: /Slack/ });
    await expect(slack).toContainText('MCP, 2 tools');
    await expect(claude.locator('.tvrow', { has: board.getByRole('button', { name: /Slack/ }) }).locator('.tvnum').first()).toHaveText('30');
    await expect(panel.getByRole('heading', { name: /^PROGRAMS/ })).toBeVisible();
    await expect(panel.locator('.tvrow', { hasText: 'git' }).first()).toContainText('50');
    await expect(panel).toContainText('Used as filters after a pipe: head (90), grep (40).');
    await expect(panel.getByRole('heading', { name: /^CARRIED/ })).toBeVisible();
    // the cost view is one press away, and Esc closes the panel
    await panel.getByRole('button', { name: 'COST' }).click();
    await expect(panel.getByRole('heading', { name: /THIS WEEK BY PROJECT/ })).toBeVisible();
    await board.keyboard.press('Escape');
    await expect(panel).toHaveCount(0);
    expect(problemsOf(board)).toEqual([]);
  });

  test('data: CARRIED leads, filters by agent and never shows an unknown size or use as 0', async ({ board }) => {
    await answerTools(board, demoTools(7));
    const panel = await openTools(board);
    const headings = await panel.locator('.sec h4').evaluateAll((hs) => hs.map((h) => h.firstChild!.textContent));
    expect(headings).toEqual(['CARRIED', 'CALLS', 'PROGRAMS']);
    const table = panel.getByRole('table', { name: 'What each agent carries' });
    await expect(table.getByRole('row').nth(1)).toContainText('Claude Data');
    // memory is loaded in every session: nothing counts its use, and the cell says so
    await expect(table.getByRole('row', { name: /memory index/ })).toContainText('always loaded');
    await expect(table.getByRole('row', { name: /docs/ })).toContainText('unknown');
    await panel.getByRole('group', { name: 'Agent' }).getByRole('button', { name: 'CODEX' }).click();
    await expect(table.getByRole('row', { name: /Claude Data/ })).toHaveCount(0);
    await expect(table.getByRole('row', { name: /AGENTS.md/ })).toHaveCount(1);
    await expect(panel.getByText('/doctor')).toBeVisible();
  });

  test('data: a folded MCP server opens, a tooltip says declined and unknown, and a table has the same numbers', async ({ board }) => {
    await answerTools(board, demoTools(7));
    const panel = await openTools(board);
    const claude = panel.locator('.tvagent').first();
    const slack = claude.getByRole('button', { name: /Slack/ });
    await expect(slack).toHaveAttribute('aria-expanded', 'false');
    await slack.click();
    await expect(claude.getByText('slack_search_public')).toBeVisible();
    await claude.locator('.tvrow').first().hover();
    await expect(claude.locator('.ctip')).toContainText('18declined');
    await expect(claude.locator('.ctip')).toContainText('0to a tool that does not exist');
    await panel.getByRole('button', { name: 'TABLE' }).first().click();
    const row = panel.locator('.ctable tbody tr', { hasText: /^Bash/ }).first();
    await expect(row.locator('td')).toHaveText(['49,152', '1,737', '51', '18', '15', '0']);
  });

  test('data: an outcome an agent cannot report reads "not reported", not 0', async ({ board }) => {
    await answerTools(board, demoTools(7));
    const panel = await openTools(board);
    const codex = panel.locator('.tvagent').nth(1);
    await expect(codex.locator('.tvline')).toContainText('Not reported by the agent: blocked.');
    const command = codex.locator('.tvrow').first();
    await expect(command.locator('.tvnum')).toHaveText(['1,820', '96', 'not reported']);
    await command.hover();
    await expect(codex.locator('.ctip')).toContainText('blocked: not reported');
    // the agent that reports every outcome keeps its zeros
    await expect(panel.locator('.tvagent').first().locator('.tvrow', { hasText: 'WebFetch' }).locator('.tvnum')).toHaveText(['4,790', '201', '0']);
  });

  test('keyboard: the list is one stop and the arrow keys read each row', async ({ board }) => {
    await answerTools(board, demoTools(7));
    const panel = await openTools(board);
    const claude = panel.locator('.tvagent').first();
    await claude.getByRole('group').focus();
    await expect(claude.locator('.ctip b')).toHaveText('Bash');
    await board.keyboard.press('ArrowDown');
    await expect(claude.locator('.ctip b')).toHaveText('WebFetch');
    await board.keyboard.press('Home');
    await expect(claude.locator('.ctip b')).toHaveText('Bash');
  });

  test('data: the sentences are the server\'s, whatever the numbers say', async ({ board }) => {
    const r = demoTools(7);
    await answerTools(board, { ...r, agents: [{ ...r.agents[0], text: 'A quiet week.' }], carried: [{ ...r.carried[0], note: 'Nobody uses this.', used: 61, used_text: 'in constant use' }] });
    const panel = await openTools(board);
    await expect(panel).toContainText('A quiet week.');
    await expect(panel).toContainText('Nobody uses this.');
    await expect(panel).toContainText('in constant use');
    await expect(panel).not.toContainText('used in 61 of 62');
    await expect(panel).not.toContainText('inside sub-agents');
  });

  test('empty: says nothing is counted; a missing route says the engine cannot report tools', async ({ board }) => {
    await answerTools(board, { ...demoTools(7), agents: [], tools: [], programs: [], carried: [], filters: { programs: [], text: '' } });
    await board.getByRole('button', { name: 'USAGE' }).click();
    const panel = board.getByRole('complementary', { name: 'Usage' });
    await panel.getByRole('button', { name: 'TOOLS' }).click();
    await expect(panel).toContainText('Nothing has been counted for this window.');
    await board.unroute('**/api/tools*');
    await answerTools(board, { error: 'no' }, 404);
    await panel.getByRole('button', { name: 'MONTH' }).click();
    await expect(panel).toContainText('This engine cannot report tools.');
  });
});

/** The console problems the board recorded. */
function problemsOf(p: Page): string[] {
  return (p as Page & { problems: string[] }).problems;
}

test.describe('on a touch screen', () => {
  test.use({ hasTouch: true });

  test('tapping a row of the calls shows its tooltip', async ({ board }) => {
    await answerTools(board, demoTools(7));
    const panel = await openTools(board);
    const claude = panel.locator('.tvagent').first();
    await claude.locator('.tvrow').nth(1).tap();
    await expect(claude.locator('.ctip b')).toHaveText('WebFetch');
  });
});

// The words of the view's own text (the table, the bars, the sentences and the tables behind them) are at least 14 px at
// any width, where the chart rule is 12 px on screen. The look's labels (buttons, headings, the +N MORE link) set their
// own size, so they are left out. Nothing pushes the panel sideways, and the controls of the panel stay in view.
for (const width of [360, 1000, 1440]) {
  test.describe(`the TOOLS view at ${width}`, () => {
    test.use({ viewport: { width, height: 900 } });

    test('its text is at least 14 px and it never scrolls sideways', async ({ board }) => {
      await answerTools(board, demoTools(7));
      const panel = await openTools(board);
      await panel.locator('.tvagent').first().getByRole('button', { name: /Slack/ }).click();
      const small = await panel.locator('.tvtab *, .tvbars *, .tvcols *, .tvhelp, .tvline').evaluateAll((els) => els.flatMap((el) => {
        if (el.closest('.lnk')) return [];
        const own = [...el.childNodes].some((n) => n.nodeType === 3 && n.textContent!.trim() !== '');
        const size = Number.parseFloat(getComputedStyle(el).fontSize);
        return own && size < 14 && getComputedStyle(el).visibility !== 'hidden' && el.getBoundingClientRect().width > 1 ? [`${el.textContent!.trim().slice(0, 30)} ${size}px`] : [];
      }));
      expect(small).toEqual([]);
      const wide = await panel.locator('.page').evaluate((el) => el.scrollWidth - el.clientWidth);
      expect(wide).toBeLessThanOrEqual(0);
      const out = await panel.locator('.acts button').evaluateAll((els) => els.flatMap((el) => {
        const r = el.getBoundingClientRect();
        return r.left < 0 || r.right > window.innerWidth ? [`${el.textContent} ${Math.round(r.left)}-${Math.round(r.right)}`] : [];
      }));
      expect(out).toEqual([]);
    });
  });
}
