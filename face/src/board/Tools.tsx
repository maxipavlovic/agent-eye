import { Fragment } from 'preact';
import { useRef } from 'preact/hooks';
import { useSignal } from '@preact/signals';
import type { ToolOutcomeName, ToolsCarried, ToolsReport, ToolsTool } from '../api/types';
import type { Store } from '../store';
import { ChartFrame, Tip, useTip } from './chartParts';
import { Sec } from './Sections';
import { MemoryDetail } from './Tidy';
import { barPercent, callItems, carriedAgents, count, countOf, kindText, nextSort, NOT_REPORTED, OUTCOMES, programItems, sortCarried, type BarItem, type CarriedSort, type CarriedSortKey } from './toolsModel';

// The TOOLS view of USAGE: what each agent carries, what it calls, and the shell programs. The server writes every
// sentence and every number; this only lays them out. Bars are HTML rows on one axis, with a tooltip on every row
// (pointer, focus and the arrow keys) and a table view, like the charts.

/** Tool rows and programs shown before "+N MORE". */
const SHOWN = 10;
/** Carried rows shown before "+N MORE": the unused ones come first, so these are the ones worth a look. */
const CARRIED_SHOWN = 15;

/** One list of bars: a name, a bar of the first number, then the numbers. A folded MCP server opens to its tools. */
function BarList({ items, heads, label }: { items: BarItem[]; heads: string[]; label: string }) {
  const { tip, show, hide } = useTip();
  const opened = useSignal<string[]>([]);
  const more = useSignal(false);
  const active = useSignal<number | null>(null);
  const list = useRef<HTMLUListElement>(null);
  const wrap = useRef<HTMLDivElement>(null);
  const shown = more.value ? items : items.slice(0, SHOWN);
  const max = Math.max(0, ...items.map((i) => i.value));
  // the rows on screen in order: an opened server is followed by its tools
  const rows = shown.flatMap((item) => [{ item, kid: false }, ...(opened.value.includes(item.key) ? (item.kids ?? []).map((k) => ({ item: k, kid: true })) : [])]);
  const cols = heads.length - 1;
  const tipOf = (i: number, el?: Element) => {
    const row = rows[i];
    if (!row) return;
    active.value = i;
    const li = (el ?? list.current?.children[i]) as HTMLElement | undefined;
    show({ left: 8, top: li ? li.offsetTop + li.offsetHeight + 2 : undefined, title: row.item.tip.title, lines: row.item.tip.lines });
  };
  const off = () => { active.value = null; hide(); };
  const onKey = (e: KeyboardEvent) => {
    if (e.target !== e.currentTarget) return;
    const at = active.value ?? -1;
    const last = rows.length - 1;
    const next = e.key === 'ArrowDown' ? Math.min(last, at + 1) : e.key === 'ArrowUp' ? Math.max(0, at < 0 ? 0 : at - 1) : e.key === 'Home' ? 0 : e.key === 'End' ? last : null;
    if (next === null) return;
    e.preventDefault();
    tipOf(next);
  };
  const toggle = (key: string) => { opened.value = opened.value.includes(key) ? opened.value.filter((k) => k !== key) : [...opened.value, key]; };
  return (
    <div class="cwrap tvwrap cfocus" ref={wrap} role="group" tabIndex={0} aria-label={`${label}. Use the arrow keys to read each row.`} onFocus={(e) => { if (e.target === e.currentTarget && active.value === null && rows.length > 0) tipOf(0); }} onBlur={(e) => { if (e.target === e.currentTarget) off(); }} onKeyDown={onKey}>
      <div class={`tvcols tvgrid c${cols}`}>
        <span class="tvname">{heads[0]}</span>
        <span class="tvgap" />
        {heads.slice(1).map((h) => <span key={h} class="tvnum">{h}</span>)}
      </div>
      <ul class="tvbars" ref={list}>
        {rows.map(({ item, kid }, i) => {
          const folded = !kid && !!item.kids;
          const name = (<><span class="tvtext">{item.name}</span>{item.mark && <small class="tvmark">{item.mark}</small>}</>);
          return (
            <li key={item.key} class={`tvrow tvgrid c${cols}${kid ? ' kid' : ''}${active.value === i ? ' act' : ''}`} onPointerEnter={(e) => { if (e.pointerType === 'mouse') tipOf(i, e.currentTarget); }} onPointerLeave={(e) => { if (e.pointerType === 'mouse' && document.activeElement !== wrap.current) off(); }} onClick={(e) => tipOf(i, e.currentTarget)}>
              {folded
                ? <button type="button" class="tvname tvfold" aria-expanded={opened.value.includes(item.key)} title={item.full} onClick={() => toggle(item.key)}>{name}</button>
                : <span class="tvname" title={item.full}>{name}</span>}
              <span class="tvtrack" aria-hidden="true"><i style={`width:${barPercent(item.value, max)}%`} /></span>
              {item.cells.map((c, j) => <span key={j} class={`tvnum${j === 0 ? ' main' : ''}${c === null ? ' nr' : ''}`}>{c ?? NOT_REPORTED}</span>)}
            </li>
          );
        })}
        {items.length > SHOWN && (
          <li class="more">
            <button class="lnk" aria-expanded={more.value} onClick={() => { more.value = !more.value; active.value = null; hide(); }}>{more.value ? 'SHOW LESS' : `+${items.length - SHOWN} MORE`}</button>
          </li>
        )}
      </ul>
      <Tip tip={tip} />
    </div>
  );
}

/** The numbers behind the calls: one row per tool, every way a call ends in its own column. */
function CallsTable({ tools, agent, name, outcomes }: { tools: ToolsTool[]; agent: string; name: string; outcomes: ToolOutcomeName[] }) {
  return (
    <div class="tvscroll" role="region" aria-label={`Calls by tool, ${name}, as a table`} tabIndex={0}>
      <table class="ctable tvtable">
        <caption>Calls by tool, {name}</caption>
        <thead><tr><th>Tool</th><th>Calls</th><th>Failed</th><th>Blocked</th><th>Declined</th><th title="Stopped by you at the prompt">Stopped</th><th title="Calls to a tool that does not exist">Unknown</th></tr></thead>
        <tbody>
          {tools.filter((t) => t.agent === agent).map((t) => (
            <tr key={t.tool}>
              <th scope="row">{t.tool}{t.kind === 'unknown' && <small class="tvmark"> not a real tool</small>}</th>
              <td>{count(t.calls)}</td>
              {OUTCOMES.map(([key]) => {
                const n = countOf(t, key, outcomes);
                return n === null ? <td key={key} class="nr">{NOT_REPORTED}</td> : <td key={key}>{count(n)}</td>;
              })}
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  );
}

function ProgramsTable({ r }: { r: ToolsReport }) {
  return (
    <>
      <table class="ctable tvtable">
        <caption>Programs that start commands</caption>
        <thead><tr><th>Program</th><th>Starts</th><th>Lines</th></tr></thead>
        <tbody>{r.programs.map((p) => <tr key={p.program}><th scope="row">{p.program}</th><td>{count(p.starts)}</td><td>{count(p.lines)}</td></tr>)}</tbody>
      </table>
      {r.filters.programs.length > 0 && (
        <table class="ctable tvtable">
          <caption>Used as filters after a pipe</caption>
          <thead><tr><th>Program</th><th>Lines</th></tr></thead>
          <tbody>{r.filters.programs.map((p) => <tr key={p.program}><th scope="row">{p.program}</th><td>{count(p.piped)}</td></tr>)}</tbody>
        </table>
      )}
    </>
  );
}

/** What each agent loads before you type, one table for every agent, carried but unused first (the server's order). */
function Carried({ rows, help, agentName, store }: { rows: ToolsCarried[]; help: string; agentName: (id: string) => string; store: Store }) {
  const picked = useSignal<string | null>(null);
  /** The memory row whose detail is open (its key). */
  const opened = useSignal<string | null>(null);
  const all = useSignal(false);
  /** The column the table is sorted by; none: the server's order. It covers the whole list, before "+N MORE" cuts it. */
  const sort = useSignal<CarriedSort | null>(null);
  const agents = carriedAgents(rows);
  const agent = picked.value && agents.includes(picked.value) ? picked.value : null;
  const list = sortCarried(agent ? rows.filter((r) => r.agent === agent) : rows, sort.value);
  const shown = all.value ? list : list.slice(0, CARRIED_SHOWN);
  /** The header cell of a column that sorts: a button, and `aria-sort` while the table is sorted by it. */
  const head = (key: CarriedSortKey, label: string) => {
    const now = sort.value?.key === key ? sort.value : null;
    const by = key === 'size' ? 'size' : key === 'used' ? 'the sessions that used it' : 'the sessions that carried it';
    return (
      <span role="columnheader" class="tvsortcell" aria-sort={now ? (now.dir === 'asc' ? 'ascending' : 'descending') : undefined}>
        <button type="button" class="tvsort" title={now?.dir === 'desc' ? `Sorted by ${by}, most first. Press for least first` : `Sort by ${by}, most first`} onClick={() => { sort.value = nextSort(sort.value, key); }}>{label}{now && <span class="tvarrow" aria-hidden="true"> {now.dir === 'asc' ? '▴' : '▾'}</span>}</button>
      </span>
    );
  };
  return (
    <Sec t="CARRIED" n={list.length}>
      <p class="tvhelp">{help}</p>
      {rows.length === 0 && <p class="uempty">No agent reports anything carried yet.</p>}
      {agents.length > 1 && (
        <div class="acts tvfilter" role="group" aria-label="Agent">
          {[null, ...agents].map((a) => (
            <button key={a ?? 'all'} class={`btn sm${agent === a ? '' : ' ghost'}`} aria-pressed={agent === a} onClick={() => { picked.value = a; all.value = false; }}>{a === null ? 'ALL' : agentName(a).toUpperCase()}</button>
          ))}
        </div>
      )}
      {rows.length > 0 && (
        <div class="tvtab" role="table" aria-label="What each agent carries">
          <div class="tvc head" role="row">
            <span class="tvsortlab" aria-hidden="true">Sort by</span>
            {['Agent', 'Kind', 'Name', 'From'].map((h) => <span key={h} role="columnheader" class="tvplain">{h}</span>)}
            {head('size', 'Size')}
            <span role="none" class="tvsortpair">{head('used', 'Used')}{head('sessions', 'Sessions')}</span>
            <span role="columnheader" class="tvhid">Note</span>
          </div>
          {shown.map((r) => {
            const key = `${r.agent}|${r.kind}|${r.name}|${r.from}`;
            // the memory row opens its detail; every other row is plain
            const memory = r.kind === 'memory';
            const open = memory && opened.value === key;
            return (
              <Fragment key={key}>
                <div class="tvc" role="row">
                  <span role="cell" class="tva">{agentName(r.agent)}</span>
                  <span role="cell" class="tvk">{kindText(r.kind)}</span>
                  <span role="cell" class="tvn" title={r.name}>
                    {memory
                      ? <button type="button" class="tvopen" aria-expanded={open} title="What eye found in this memory, and a tidy for tonight" onClick={() => { if (!open) store.loadTidyStores(); opened.value = open ? null : key; }}>{r.name}</button>
                      : r.name}
                  </span>
                  <span role="cell" class="tvf">{r.from}</span>
                  <span role="cell" class="tvs">{r.size_text}</span>
                  <span role="cell" class="tvu">{r.used_text}</span>
                  {r.note && <span role="cell" class="tvt">{r.note}</span>}
                </div>
                {open && <div class="tvdetail" role="row"><div role="cell"><MemoryDetail store={store} agent={r.agent} name={r.name} /></div></div>}
              </Fragment>
            );
          })}
        </div>
      )}
      {list.length > CARRIED_SHOWN && (
        <p class="tvmore"><button class="lnk" aria-expanded={all.value} onClick={() => { all.value = !all.value; }}>{all.value ? 'SHOW LESS' : `+${list.length - CARRIED_SHOWN} MORE`}</button></p>
      )}
    </Sec>
  );
}

/** The calls of each agent: the server's sentence about them, then a row per tool. */
function Calls({ r, agentName }: { r: ToolsReport; agentName: (id: string) => string }) {
  const table = useSignal(false);
  if (r.agents.length === 0) return <Sec t="CALLS"><p class="uempty">No tool calls were counted in this window.</p></Sec>;
  return (
    <Sec t="CALLS">
      <ChartFrame title="Calls by tool" table={table.value} onTable={(t) => { table.value = t; }}>
        {r.agents.map((a) => (
          <div class="tvagent" key={a.agent}>
            <h5>{agentName(a.agent)}</h5>
            {a.text && <p class="tvline">{a.text}</p>}
            {table.value
              ? <CallsTable tools={r.tools} agent={a.agent} name={agentName(a.agent)} outcomes={a.outcomes} />
              : <BarList items={callItems(r.tools, r.servers, a.agent, a.outcomes)} heads={['TOOL', 'CALLS', 'FAILED', 'BLOCKED']} label={`Calls by tool, ${agentName(a.agent)}`} />}
          </div>
        ))}
      </ChartFrame>
    </Sec>
  );
}

/** The shell programs, by how often they start a command. There is no failure rate per program, and the note says why. */
function Programs({ r }: { r: ToolsReport }) {
  const table = useSignal(false);
  if (r.programs.length === 0 && r.filters.programs.length === 0) return <Sec t="PROGRAMS"><p class="uempty">No shell commands were counted in this window.</p></Sec>;
  return (
    <Sec t="PROGRAMS">
      <ChartFrame title="Programs by the lines they start" table={table.value} onTable={(t) => { table.value = t; }}>
        {table.value ? <ProgramsTable r={r} /> : <BarList items={programItems(r.programs)} heads={['PROGRAM', 'STARTS', 'LINES']} label="Programs by the lines they start" />}
      </ChartFrame>
      {r.filters.text && <p class="tvline">{r.filters.text}</p>}
      <p class="tvhelp">STARTS counts the lines where a program began a command. LINES counts every line that used it. There is no failure rate per program: a line often runs several, and eye sees only whether the whole command failed.</p>
    </Sec>
  );
}

/** The TOOLS view: CARRIED first, then CALLS, then PROGRAMS. */
export function ToolsView({ r, store }: { r: ToolsReport; store: Store }) {
  const agentName = (id: string) => store.agents.value.find((a) => a.id === id)?.short ?? id;
  if (r.agents.length === 0 && r.carried.length === 0 && r.programs.length === 0 && r.filters.programs.length === 0) {
    return (
      <Sec t="NO TOOL CALLS YET">
        <p class="uempty">Nothing has been counted for this window. eye counts the tools a session calls as it reads it; sessions from before are counted in the background{r.backfill_left > 0 ? ` (${r.backfill_left} to go)` : ''}.</p>
      </Sec>
    );
  }
  return (
    <div class="tvroot">
      <Carried rows={r.carried} help={r.carried_text} agentName={agentName} store={store} />
      <Calls r={r} agentName={agentName} />
      <Programs r={r} />
      {r.backfill_left > 0 && <p class="unote">{r.backfill_left} older sessions are still being counted.</p>}
    </div>
  );
}
