import { describe, expect, it } from 'vitest';
import type { DecisionsLog, LogItem, LogStatus } from '../api/types';
import { emptyText, firstTab, inTab, SHOWN, tabCount, tabView } from './decisionsModel';

const DAY = 86_400_000;

/** A line of the log as the server sends it, copied from the shape `eye decisions --json` prints. */
function item(project: string, status: LogStatus, text: string, days: number, over: Partial<LogItem> = {}): LogItem {
  const at = 1_795_176_000_000 - days * DAY;
  return {
    status, at, date: `${days} days ago`, label: status === 'open' ? `open as of ${days} days ago` : status, text, question: text, answer: null, note: null,
    source: 'read', quote: null, session: { id: `${project}-${text}`, short_id: 'abcdefgh', title: `${project} session`, project, agent: 'claude' }, line: text, ...over,
  };
}

const log = (items: LogItem[], over: Partial<DecisionsLog> = {}): DecisionsLog => ({
  header: 'all projects', project: null, words: [], decisions: items.filter((i) => i.status !== 'open').length, open: items.filter((i) => i.status === 'open').length, more: 0, items, ...over,
});

const ITEMS = [
  item('beta', 'accepted', 'b1', 5),
  item('alpha', 'picked', 'a1', 1, { source: 'asked', answer: 'Yes' }),
  item('alpha', 'rejected', 'a2', 4),
  item('gamma', 'deferred', 'g1', 2),
  item('beta', 'open', 'bq', 3),
  item('alpha', 'open', 'aq', 1),
];

describe('the tabs of the DECISIONS view', () => {
  it('put a pick and a decision under DECIDED and a question nobody answered under STILL OPEN', () => {
    expect(ITEMS.filter((i) => inTab(i, 'decided')).map((i) => i.text)).toEqual(['b1', 'a1', 'a2', 'g1']);
    expect(ITEMS.filter((i) => inTab(i, 'open')).map((i) => i.text)).toEqual(['bq', 'aq']);
  });

  it('count what the server counted, not what was sent', () => {
    const l = log(ITEMS.slice(0, 3), { decisions: 40, open: 7 });
    expect([tabCount(l, 'decided'), tabCount(l, 'open')]).toEqual([40, 7]);
  });

  it('start on DECIDED, unless nothing is decided and something is open', () => {
    expect(firstTab(log(ITEMS))).toBe('decided');
    expect(firstTab(log([]))).toBe('decided');
    expect(firstTab(log(ITEMS.filter((i) => i.status === 'open')))).toBe('open');
  });
});

describe('the groups of a tab', () => {
  it('are one per project, the project with the newest item first, each newest first', () => {
    const v = tabView(log(ITEMS), 'decided', false);
    expect(v.groups.map((g) => [g.project, g.items.map((i) => i.text)])).toEqual([
      ['alpha', ['a1', 'a2']],
      ['gamma', ['g1']],
      ['beta', ['b1']],
    ]);
    expect(v.groups.map((g) => g.total)).toEqual([2, 1, 1]);
    expect([v.hidden, v.loaded]).toEqual([0, 4]);
  });

  it('put the newest first even when the server did not', () => {
    const v = tabView(log([item('p', 'accepted', 'old', 9), item('p', 'accepted', 'new', 1)]), 'decided', false);
    expect(v.groups[0]!.items.map((i) => i.text)).toEqual(['new', 'old']);
  });

  it('show the first part of the whole list, cut after the order is made, and all of it on request', () => {
    // 3 projects, 30 decisions: the newest 20 by day, whichever project they are in
    const many = Array.from({ length: 30 }, (_, k) => item(['alpha', 'beta', 'gamma'][k % 3]!, 'accepted', `d${k}`, k + 1));
    const v = tabView(log(many), 'decided', false);
    expect(v.groups.reduce((n, g) => n + g.items.length, 0)).toBe(SHOWN);
    expect(v.hidden).toBe(10);
    expect(v.groups.map((g) => g.project)).toEqual(['alpha', 'beta', 'gamma']);
    // a group's number is all of its items, shown or not
    expect(v.groups.map((g) => g.total)).toEqual([10, 10, 10]);
    expect(v.groups.map((g) => g.items.length)).toEqual([7, 7, 6]);
    const all = tabView(log(many), 'decided', true);
    expect(all.hidden).toBe(0);
    expect(all.groups.reduce((n, g) => n + g.items.length, 0)).toBe(30);
  });

  it('leave out a project that has nothing in the tab', () => {
    const v = tabView(log(ITEMS), 'open', false);
    expect(v.groups.map((g) => g.project)).toEqual(['alpha', 'beta']);
  });
});

describe('what an empty tab says', () => {
  it('tells nothing logged, a search that found nothing, and a tab that is empty beside a full one', () => {
    expect(emptyText(log([]), 'decided', false)).toContain('Nothing is logged yet');
    expect(emptyText(log(ITEMS), 'open', true)).toBe('Nothing matches those words in this tab.');
    const decidedOnly = log(ITEMS.filter((i) => i.status !== 'open'));
    expect(emptyText(decidedOnly, 'open', false)).toBe('No question is open.');
    const openOnly = log(ITEMS.filter((i) => i.status === 'open'));
    expect(emptyText(openOnly, 'decided', false)).toBe('No decision is logged yet.');
  });
});
