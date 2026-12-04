// The settings panel.
import { expect, lane, test } from '../support';

test.describe('settings', () => {
  test('the gear changes the theme and the layout, keeps the shortcuts, and closes on Esc', async ({ board, eye, look }) => {
    const panel = board.getByRole('complementary', { name: 'Settings' });
    await board.getByRole('button', { name: 'Settings', exact: true }).click();
    await expect(panel.getByRole('heading', { name: 'LOOK' })).toBeVisible();
    await panel.getByRole('group', { name: 'Theme' }).getByRole('button', { name: 'DARK' }).click();
    await expect(board.locator('html')).toHaveAttribute('data-theme', 'dark');
    await panel.getByRole('group', { name: 'Layout' }).getByRole('button', { name: 'GRID' }).click();
    await expect(board.locator('.board.gridview')).toBeVisible();
    await board.keyboard.press('Escape');
    await expect(panel).toHaveCount(0);
    // the board's keys still work: `,` brings the panel back, Esc closes it, `/` goes to the search
    await board.keyboard.press(',');
    await expect(panel).toBeVisible();
    await board.keyboard.press('Escape');
    await expect(panel).toHaveCount(0);
    await board.keyboard.press('/');
    await expect(board.getByPlaceholder('Search every session')).toBeFocused();
    await board.getByRole('button', { name: 'Settings', exact: true }).click();
    await panel.getByRole('group', { name: 'Layout' }).getByRole('button', { name: 'LANES' }).click();
    await expect(board.locator('.board.lanes')).toBeVisible();
    // the choices are the engine's too, under the look's own keys; the board saves them after it redraws
    await expect.poll(async () => (await eye.api('/api/prefs'))[`eye.${look}.layout`]).toBe('lanes');
    expect((await eye.api('/api/prefs'))['eye.theme']).toBe('dark');
  });

  test('an agent setting is saved into the config at once, and a key left to the file is refused', async ({ board, eye }) => {
    const panel = board.getByRole('complementary', { name: 'Settings' });
    await board.getByRole('button', { name: 'Settings', exact: true }).click();
    await panel.getByRole('button', { name: /^SUMMARIES/ }).click();
    await panel.getByRole('group', { name: 'Summaries' }).getByRole('button', { name: 'ON' }).click();
    await expect(panel.getByRole('status')).toHaveText('Saved');
    expect((await eye.api('/api/settings')).settings['summary.enabled'].value).toBe(true);
    await expect(panel).toContainText('config.toml');
    expect((await eye.api('/api/settings', { 'board.port': 1 })).error).toMatch(/not a setting/);
  });

  test('only LOOK is open, each folded heading says what it holds, and a heading opens its section', async ({ board }) => {
    const panel = board.getByRole('complementary', { name: 'Settings' });
    await board.getByRole('button', { name: 'Settings', exact: true }).click();
    const heads = panel.locator('h4 > button');
    await expect(heads).toHaveCount(7);
    const read = () => heads.evaluateAll((bs) => bs.map((b) => [b.firstChild?.textContent, b.getAttribute('aria-expanded'), b.querySelector('.fsum')?.textContent ?? null]));
    expect(await read()).toEqual([
      ['LOOK', 'true', null],
      ['SUMMARIES', 'false', 'OFF'],
      ['STARTED BY PROGRAMS', 'false', '4 FOUND · OFF'],
      ['NIGHT SHIFT', 'false', 'OFF'],
      ['REMINDERS', 'false', 'OFF'],
      ['HOURS', 'false', 'ON'],
      ['AGENTS', 'false', 'Claude Code, Codex CLI, Antigravity CLI, OpenCode'],
    ]);
    await expect(panel.getByRole('heading', { name: /BOARD/ })).toHaveCount(0);
    // the keyboard reaches a heading, Enter opens it, Esc closes the panel
    await panel.getByRole('button', { name: /^NIGHT SHIFT/ }).focus();
    await board.keyboard.press('Enter');
    await expect(panel.getByRole('button', { name: /^NIGHT SHIFT/ })).toHaveAttribute('aria-expanded', 'true');
    await expect(panel.getByRole('group', { name: 'Night shift' })).toBeVisible();
    await board.keyboard.press('Escape');
    await expect(panel).toHaveCount(0);
  });

  test('the agents and the steering clock are shown with how to change them, and the API still takes both', async ({ board, eye }) => {
    const panel = board.getByRole('complementary', { name: 'Settings' });
    await board.getByRole('button', { name: 'Settings', exact: true }).click();
    await panel.getByRole('button', { name: /^HOURS/ }).click();
    await panel.getByRole('button', { name: /^AGENTS/ }).click();
    await expect(panel.getByRole('group', { name: 'Steering clock' })).toHaveCount(0);
    await expect(panel.getByRole('group', { name: 'Agents' })).toHaveCount(0);
    await expect(panel.locator('.srow', { hasText: 'STEERING CLOCK' }).locator('.sval')).toHaveText('ON');
    await expect(panel).toContainText('To change it, set [clock] enabled in ~/.agent-eye/config.toml, then run eye restart.');
    await expect(panel.locator('.srow', { hasText: 'FOLLOWED' }).locator('.sval')).toHaveText('Claude Code, Codex CLI, Antigravity CLI, OpenCode');
    await expect(panel).toContainText('To change it, set [agents] enabled in ~/.agent-eye/config.toml, then run eye restart.');
    // the rest of HOURS still saves at once
    await panel.getByRole('group', { name: 'Hint' }).getByRole('button', { name: 'ON' }).click();
    await expect(panel.getByRole('status')).toHaveText('Saved');
    // no breaking change: the keys are still the API's
    const s = (await eye.api('/api/settings', { 'clock.enabled': false, 'agents.enabled': ['claude'] })).settings;
    expect([s['clock.enabled'].value, s['agents.enabled'].value, s['clock.hints'].value]).toEqual([false, ['claude'], true]);
  });

  test('the agent and model are one choice of pairs, each saying what it covers, and Other… opens a field for any other model', async ({ board, eye }) => {
    const panel = board.getByRole('complementary', { name: 'Settings' });
    await board.getByRole('button', { name: 'Settings', exact: true }).click();
    await panel.getByRole('button', { name: /^SUMMARIES/ }).click();
    const model = panel.getByRole('combobox', { name: 'AGENT · MODEL' });
    // every followed agent, its default first; what each covers is the engine's own line
    await expect(model.locator('option')).toHaveText([
      'Claude Code · haiku — summaries only: decisions need a stronger model',
      'Claude Code · sonnet — summaries and decisions',
      'Claude Code · opus — summaries only: decisions not checked with this model yet',
      'Codex CLI · gpt-6-luna — summaries only: decisions need a stronger model',
      'Codex CLI · gpt-5.6-terra — summaries and decisions',
      "Antigravity CLI · gemini-3.8-flash-low — summaries only: Antigravity CLI's locked-down run has not been checked for reading sessions",
      'OpenCode · free — summaries only: decisions not checked with this model yet',
      'Other…',
    ]);
    await expect(model).toHaveValue('claude|');
    await expect(panel).toContainText('The agent and model Claude Code uses to write summaries, judge corrections and read sessions for decisions.');
    // summaries are off in this home, so even a pair that passed does not read sessions
    await model.selectOption('claude|sonnet');
    await expect(panel.getByRole('status')).toHaveText('Saved');
    let s = (await eye.api('/api/settings')).settings;
    expect([s['summary.agent'].value, s['summary.model'].value, s['summary.model'].decisions.on]).toEqual(['claude', 'sonnet', false]);
    await expect(panel).toContainText('Off: summaries are off ([summary] enabled), and this pass follows them.');
    // switched on, the pair that passed reads them
    await panel.getByRole('group', { name: 'Summaries' }).getByRole('button', { name: 'ON' }).click();
    await expect(panel).toContainText('On: eye reads whole sessions overnight for the decisions and the questions still open.');
    // folded, the heading says what is inside
    await panel.getByRole('button', { name: /^SUMMARIES/ }).click();
    await expect(panel.getByRole('button', { name: /^SUMMARIES/ })).toContainText('ON · sonnet · DECISIONS');
    await panel.getByRole('button', { name: /^SUMMARIES/ }).click();
    // another agent's pair sets the agent with it
    await model.selectOption('codex|gpt-5.6-terra');
    await expect(model).toHaveValue('codex|gpt-5.6-terra');
    s = (await eye.api('/api/settings')).settings;
    expect([s['summary.agent'].value, s['summary.model'].value, s['summary.model'].decisions.on]).toEqual(['codex', 'gpt-5.6-terra', true]);
    // a pair that has not passed leaves summaries on and the decisions off
    await model.selectOption('codex|');
    await expect(panel).toContainText('Off: Codex CLI · gpt-6-luna is not a pair that reads sessions for decisions');
    await model.selectOption('claude|');
    await expect(panel.getByRole('textbox', { name: 'MODEL NAME' })).toHaveCount(0);
    await model.selectOption({ label: 'Other…' });
    const field = panel.getByRole('textbox', { name: 'MODEL NAME' });
    await expect(field).toBeFocused();
    await field.fill('claude-small-2');
    await panel.getByRole('button', { name: 'SET', exact: true }).click();
    await expect(field).toHaveCount(0);
    await expect(model).toHaveValue('claude|claude-small-2');
    s = (await eye.api('/api/settings')).settings;
    expect([s['summary.agent'].value, s['summary.model'].value]).toEqual(['claude', 'claude-small-2']);
    await model.selectOption('claude|');
    await expect.poll(async () => (await eye.api('/api/settings')).settings['summary.model'].value).toBe('');
  });

  test('quiet App, switched by keyboard, takes the app session out of Needs you at once and keeps it listed', async ({ board, eye }) => {
    const needsYou = lane(board, /^needs you/i);
    const worst = /Rework the customer billing reconciliation/;
    await expect(needsYou.locator('[data-id]')).toHaveCount(5);
    await expect(needsYou.getByRole('button', { name: worst })).toBeVisible();
    const panel = board.getByRole('complementary', { name: 'Settings' });
    await board.keyboard.press(',');
    const head = panel.getByRole('button', { name: /^STARTED BY PROGRAMS/ });
    await head.focus();
    await board.keyboard.press('Enter');
    await expect(head).toHaveAttribute('aria-expanded', 'true');
    await expect(panel).toContainText("2 sessions started by an app through an agent's SDK; quiet would take 1 out of Needs you.");
    await expect(panel).toContainText('2 sessions started by a script or a CI job; quiet would take none out of Needs you.');
    const on = panel.getByRole('group', { name: 'Quiet App' }).getByRole('button', { name: 'ON' });
    await board.keyboard.press('Tab');
    await expect(on).toBeFocused();
    await board.keyboard.press('Enter');
    await expect(panel.getByRole('status')).toHaveText('Saved');
    await expect(on).toHaveAttribute('aria-pressed', 'true');
    await expect(panel).toContainText("2 sessions started by an app through an agent's SDK; 1 kept out of Needs you.");
    expect((await eye.api('/api/settings')).settings['board.quiet'].value).toEqual(['app']);
    await board.keyboard.press('Escape');
    // the board follows without a restart: a program's run is in the archive, out of the lanes, and still found
    await expect(needsYou.locator('[data-id]')).toHaveCount(4);
    await expect(board.locator('main').getByRole('button', { name: worst })).toHaveCount(0);
    await board.getByPlaceholder('Search every session').fill('reconciliation export');
    await expect(board.locator('article[role=button]').first()).toContainText('Rework the customer billing reconciliation');
    // and off again, it is back
    await eye.api('/api/settings', { 'board.quiet': [] });
    await board.reload();
    await expect(needsYou.getByRole('button', { name: worst })).toBeVisible();
  });

  test('on a phone, with every section open and Other… showing its field, nothing scrolls sideways', async ({ board }) => {
    await board.setViewportSize({ width: 360, height: 800 });
    const panel = board.getByRole('complementary', { name: 'Settings' });
    await board.getByRole('button', { name: 'Settings', exact: true }).click();
    for (const t of ['SUMMARIES', 'STARTED BY PROGRAMS', 'NIGHT SHIFT', 'REMINDERS', 'HOURS', 'AGENTS']) await panel.getByRole('button', { name: new RegExp(`^${t}`) }).click();
    await panel.getByRole('combobox', { name: 'AGENT · MODEL' }).selectOption({ label: 'Other…' });
    await expect(panel.getByRole('textbox', { name: 'MODEL NAME' })).toBeVisible();
    const wide = await board.evaluate(() => {
      const over = (el: Element) => el.scrollWidth > el.clientWidth + 1;
      return [document.documentElement, ...document.querySelectorAll('.settings, .settings *')].filter(over).map((el) => `${el.tagName}.${el.className}`);
    });
    expect(wide).toEqual([]);
    for (const b of await panel.locator('h4 > button').all()) {
      const box = (await b.boundingBox())!;
      expect(box.x + box.width).toBeLessThanOrEqual(360);
    }
  });
});
