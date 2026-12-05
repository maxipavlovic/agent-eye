import type { DecisionsLog, LogItem } from '../api/types';

// What the DECISIONS view shows and how it lays it out. The server worked out every word, day and count (`date`,
// `label`, `decisions`, `open`): nothing here parses a sentence or works out a label.

export type DecisionsTab = 'decided' | 'open';

/** Items a tab shows before "+N MORE". */
export const SHOWN = 20;

/** What the view asks for: everything the engine will give, so a tab and its count agree. */
export const ASK_LIMIT = 5000;

/** Is this line in the tab? A question nobody answered is STILL OPEN; a pick and a decision are DECIDED. */
export const inTab = (i: LogItem, tab: DecisionsTab): boolean => (tab === 'open') === (i.status === 'open');

/** The items of one project in a tab: `total` is all of them, `items` the ones that are shown. */
export interface ProjectGroup {
  project: string;
  total: number;
  items: LogItem[];
}

export interface TabView {
  groups: ProjectGroup[];
  /** Items in the tab that "+N MORE" would show. */
  hidden: number;
  /** Items of the tab the engine sent. */
  loaded: number;
}

/**
 * A tab as groups: newest first, the projects in the order of their newest item. Only the first `SHOWN` items of the
 * whole list are shown, unless `all`, so the slice is cut after the order is made and never inside one project.
 */
export function tabView(log: DecisionsLog, tab: DecisionsTab, all: boolean): TabView {
  const items = log.items.filter((i) => inTab(i, tab)).sort((a, b) => b.at - a.at);
  const shown = all ? items : items.slice(0, SHOWN);
  const totals = new Map<string, number>();
  for (const i of items) totals.set(i.session.project, (totals.get(i.session.project) ?? 0) + 1);
  const groups = new Map<string, ProjectGroup>();
  for (const i of shown) {
    const g = groups.get(i.session.project) ?? { project: i.session.project, total: totals.get(i.session.project)!, items: [] };
    g.items.push(i);
    groups.set(i.session.project, g);
  }
  return { groups: [...groups.values()], hidden: items.length - shown.length, loaded: items.length };
}

/** The number on a tab: what matched, as the server counted it. */
export const tabCount = (log: DecisionsLog, tab: DecisionsTab): number => (tab === 'open' ? log.open : log.decisions);

/** The tab to start on: DECIDED, unless nothing is decided and something is open. */
export const firstTab = (log: DecisionsLog): DecisionsTab => (log.decisions === 0 && log.open > 0 ? 'open' : 'decided');

/** What a tab with nothing in it says: nothing matched, nothing was logged, or the other tab holds it all. */
export function emptyText(log: DecisionsLog, tab: DecisionsTab, searching: boolean): string {
  if (searching) return 'Nothing matches those words in this tab.';
  if (log.decisions + log.open === 0) return 'Nothing is logged yet. Your answers to an agent\'s questions are kept as they come, and the nightly pass adds the decisions and open questions it finds when it reads a session.';
  return tab === 'open' ? 'No question is open.' : 'No decision is logged yet.';
}
