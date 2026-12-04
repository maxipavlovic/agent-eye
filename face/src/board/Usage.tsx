import { useEffect } from 'preact/hooks';
import { signal, useSignal } from '@preact/signals';
import type { Store } from '../store';
import type { ToolsReport, UsageLimits, UsageReport, UsageRow, UsageSum } from '../api/types';
import { ChartFrame } from './chartParts';
import { Sec } from './Sections';
import { ToolsView } from './Tools';
import { UsageDaysChart, UsageDaysTable, UsageLegend } from './CostChart';
import { noCost } from './dailyCost';
import { barPercents, costText, limitHot, percentText, resetText, seenText, tokensText } from './usageText';
import { usePanelEsc } from './panelEsc';

/** Is the USAGE panel open? The header button sets it. */
export const usagePanel = signal(false);

/** The cost and the tokens of a row, in two right-aligned columns of fixed width. */
function Vals({ s }: { s: UsageSum }) {
  const cost = costText(s);
  return (<><b class="uc" title={cost}>{cost}</b><small class="ut">{tokensText(s)}</small></>);
}

/** Horizontal bars, one row each: the name, a bar scaled to the largest, then the cost and tokens.
 *  Every row is the same grid, so every bar track is as wide as the next. */
function Bars({ rows, onPick }: { rows: UsageRow[]; onPick?: (r: UsageRow) => void }) {
  const pct = barPercents(rows);
  return (
    <ul class="ubars">
      {rows.map((r, i) => (
        <li key={r.id ?? r.name}>
          {onPick && r.id ? <button class="uname" onClick={() => onPick(r)} title="Open this session">{r.name || r.id.slice(0, 8)}</button> : <span class="uname" title={r.name}>{r.name}</span>}
          <span class="utrack" aria-hidden="true"><i style={`width:${pct[i]}%`} /></span>
          <Vals s={r} />
        </li>
      ))}
    </ul>
  );
}

function LimitLines({ limits }: { limits: UsageLimits[] }) {
  return (
    <ul class="ulimits">
      {limits.flatMap((l) => l.windows.map((w) => (
        <li key={`${l.agent}-${w.label}`} class={limitHot(w) ? 'hot' : ''}>
          <b>{l.name}</b>: {percentText(w.used_percent)} of the {w.label} limit
          {w.reset ? ' (window has reset since)' : w.resets_at ? `, resets ${resetText(w.resets_at)}` : ''}
          <small> seen {seenText(l.seen_at)}</small>
        </li>
      )))}
    </ul>
  );
}

function Trend({ weeks }: { weeks: UsageReport['weeks'] }) {
  const pct = barPercents(weeks);
  return (
    <ul class="ubars">
      {weeks.map((w, i) => (
        <li key={w.from}>
          <span class="uname">{w.from.slice(5)} to {w.to.slice(5)}</span>
          <span class="utrack" aria-hidden="true"><i style={`width:${pct[i]}%`} /></span>
          <Vals s={w} />
        </li>
      ))}
    </ul>
  );
}

const WINDOWS = [{ days: 7, label: 'WEEK' }, { days: 30, label: 'MONTH' }];
const VIEWS = [{ view: 'cost', label: 'COST' }, { view: 'tools', label: 'TOOLS' }] as const;
/** What the TOOLS view is about, in a line: it holds names and counts, never what a tool was given. */
const TOOLS_META = 'What each agent carries and calls, by name. Names and counts only: eye keeps no commands, paths or arguments here.';
const SPLITS = [{ by: 'project', label: 'BY PROJECT' }, { by: 'model', label: 'BY MODEL' }] as const;

/** The USAGE panel: its COST view has limits, the cost of each day, this week by project and by agent, the top 10 sessions and four weeks; its TOOLS view has what each agent carries, its calls and the shell programs. */
export function UsageHost({ store }: { store: Store }) {
  const open = usagePanel.value;
  // the daily chart's colours follow the accent and the theme: a change of either draws it again
  const colourKey = `${store.accent.value}/${store.theme.value}`;
  const days = useSignal(7);
  const data = useSignal<UsageReport | null>(null);
  const failed = useSignal(false);
  const split = useSignal<'project' | 'model'>('project');
  const table = useSignal(false);
  const view = useSignal<'cost' | 'tools'>('cost');
  const tools = useSignal<ToolsReport | null>(null);
  const toolsFailed = useSignal(false);
  useEffect(() => {
    if (!open || view.value !== 'tools') return;
    let live = true;
    toolsFailed.value = false;
    void store.tools(days.value).then((r) => {
      if (!live) return;
      tools.value = r;
      toolsFailed.value = r === null;
    });
    return () => { live = false; };
  }, [open, view.value, days.value]);
  useEffect(() => { tools.value = null; }, [open, days.value]);
  useEffect(() => {
    if (!open || view.value !== 'cost') return;
    let live = true;
    failed.value = false;
    // a new split keeps what is on screen until the answer comes; a new window or a new opening starts clean
    void store.usage(days.value, split.value).then((r) => {
      if (!live) return;
      data.value = r;
      failed.value = r === null;
    });
    return () => { live = false; };
  }, [open, view.value, days.value, split.value]);
  useEffect(() => { data.value = null; }, [open, days.value]);
  usePanelEsc(usagePanel);
  if (!open) return null;
  const close = () => { usagePanel.value = false; };
  const r = data.value;
  const empty = !!r && r.totals.total === 0;
  const range = days.value === 7 ? 'THIS WEEK' : 'THIS MONTH';
  const cost = view.value === 'cost';
  const pick = (row: UsageRow) => { close(); store.open(row.id!); };
  return (
    <>
      <div class="scrim" role="presentation" onClick={close} />
      <aside class={`pagewrap${cost ? '' : ' wide'}`} aria-label="Usage">
        <div class="page usage">
          <button class="x" onClick={close} aria-label="Close (Esc)">ESC ✕</button>
          <header class="dh"><div><h2>Usage</h2><p class="umeta">{!cost ? TOOLS_META : r ? r.estimate : 'API-equivalent estimate, not your bill'}</p></div></header>
          <div class="acts" role="group" aria-label="View">
            {VIEWS.map((v) => (
              <button key={v.view} class={`btn sm${view.value === v.view ? '' : ' ghost'}`} aria-pressed={view.value === v.view} onClick={() => { view.value = v.view; }}>{v.label}</button>
            ))}
          </div>
          <div class="acts">
            {WINDOWS.map((w) => (
              <button key={w.days} class={`btn sm${days.value === w.days ? '' : ' ghost'}`} aria-pressed={days.value === w.days} onClick={() => { days.value = w.days; }}>{w.label}</button>
            ))}
            {cost && SPLITS.map((x) => (
              <button key={x.by} class={`btn sm${split.value === x.by ? '' : ' ghost'}`} aria-pressed={split.value === x.by} title="Splits the daily chart" onClick={() => { split.value = x.by; }}>{x.label}</button>
            ))}
          </div>
          {!cost && !tools.value && !toolsFailed.value && <p class="state">Loading…<i class="dots" /></p>}
          {!cost && toolsFailed.value && <p class="state">This engine cannot report tools. Update eye, then reload.</p>}
          {!cost && tools.value && <ToolsView r={tools.value} store={store} />}
          {cost && !r && !failed.value && <p class="state">Loading…<i class="dots" /></p>}
          {cost && failed.value && <p class="state">This engine cannot report usage. Update eye, then reload.</p>}
          {cost && r && r.limits.length > 0 && <Sec t="PLAN LIMITS"><LimitLines limits={r.limits} /></Sec>}
          {cost && r && empty && (
            <Sec t="NO USAGE YET">
              <p class="uempty">Nothing has been counted for {days.value === 7 ? 'the last week' : 'the last month'}. eye counts what a session uses as it reads it; sessions from before are counted in the background{r.backfill_left > 0 ? ` (${r.backfill_left} to go)` : ''}.</p>
            </Sec>
          )}
          {cost && r && !empty && (
            <>
              {r.series && !noCost(r.series) && (
                <Sec t={`DAILY COST, LAST ${days.value} DAYS`}>
                  <ChartFrame title={`by ${r.series.by}`} table={table.value} onTable={(t) => { table.value = t; }}>
                    <UsageLegend key={colourKey} series={r.series} />
                    {table.value ? <UsageDaysTable key={colourKey} series={r.series} /> : <UsageDaysChart key={colourKey} series={r.series} />}
                  </ChartFrame>
                </Sec>
              )}
              <Sec t={`${range} BY PROJECT`} n={costText(r.totals)}><Bars rows={r.by_project} /></Sec>
              <Sec t="BY AGENT"><Bars rows={r.by_agent} /></Sec>
              <Sec t="TOP 10 SESSIONS"><Bars rows={r.top_sessions} onPick={pick} /></Sec>
              <Sec t="LAST 4 WEEKS"><Trend weeks={r.weeks} /></Sec>
              {r.totals.unpriced_tokens > 0 && <p class="unote">{tokensText({ total: r.totals.unpriced_tokens } as UsageSum)} are on models without a price, so their cost is not counted.</p>}
              {r.backfill_left > 0 && <p class="unote">{r.backfill_left} older sessions are still being counted.</p>}
            </>
          )}
        </div>
        <div class="dis" />
      </aside>
    </>
  );
}
