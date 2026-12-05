import { useSignal } from '@preact/signals';
import { useLayoutEffect, useRef } from 'preact/hooks';
import type { ClockReport, ClockBand } from '../api/types';
import { colPath, FLOOR_PX, Tip, useChartFont, useNarrow, useTip } from './chartParts';
import {
  bandLabel, bandSpans, breakLine, clockUnit, FAINT_BELOW, hourRange, modelLine, niceMax, per100, rate1, thinkBaseline, thinkPercent, thinkSpan, toolLine, youLine,
} from './clockModel';

// The HOURS diagram: one 24-hour axis in local time, shared by three strips (you, the model, tool errors), each with
// its own unit and no second scale. All three are read by the same hover or focus: one hour, one tooltip. On a phone
// the drawing is 320 wide instead of 720, and its words are always 14.5 px on screen (`useChartFont`): the drawing leaves room
// for words of the size that takes, so a smaller screen gets a little more space around them, not smaller words.

const TITLE = 22;
/** The row above the strips that names the bad stretches, and one more row when two names would run into each other. */
const BANDS = 24;
const BAND_ROW = 22;

/**
 * The frame of the drawing: its width, where the hours start (room on the left for the widest axis word, "≥150%", at the size
 * `fs` the words have in these units), and the width of an hour.
 */
function frame(narrow: boolean, fs: number) {
  const W = narrow ? 320 : 720;
  const X0 = Math.ceil(fs * 3.1) + 12;
  const SLOT = (W - X0 - (narrow ? 4 : 8)) / 24;
  return { W, X0, SLOT, R: W - (narrow ? 4 : 8), hx: (h: number) => X0 + h * SLOT };
}

/** Where everything sits, for the wide drawing and the phone one; `rows` is how many rows of band names there are. */
function layout(narrow: boolean, rows: number, fs: number) {
  const BANDS_H = BANDS + (rows - 1) * BAND_ROW;
  const { W, X0, SLOT, R, hx } = frame(narrow, fs);
  const strips = { you: { y: BANDS_H, h: 120 }, model: { y: BANDS_H + 160, h: 96 }, tool: { y: BANDS_H + 296, h: 44 } };
  return { W, X0, SLOT, BAR: Math.min(20, SLOT - (narrow ? 3 : 6)), R, strips, H: BANDS_H + 392, top: BANDS_H, hx };
}

/** The tooltip of an hour: what you did, what the model did, what the tools did. */
function hourTip(c: ClockReport, h: number, base: number | null, g: ReturnType<typeof layout>) {
  const row = c.hours[h]!;
  return {
    left: ((g.hx(h) + g.SLOT / 2) / g.W) * 100,
    title: hourRange(h),
    lines: [{ text: youLine(row).replace(`${hourRange(h)} · `, '') }, { text: modelLine(row, base, clockUnit(c)) }, { text: toolLine(row) }],
  };
}

function Ticks({ g, y, h, max }: { g: ReturnType<typeof layout>; y: number; h: number; max: number }) {
  return (
    <>
      <line class="cgrid" x1={g.X0} x2={g.R} y1={y + TITLE} y2={y + TITLE} />
      <text class="clab" x={g.X0 - 8} y={y + TITLE + 4} text-anchor="end">{max}</text>
      <text class="clab" x={g.X0 - 8} y={y + h + 4} text-anchor="end">0</text>
    </>
  );
}

/**
 * The width of a band name in the drawing's units before the page has measured it: wide enough for capitals with their spacing
 * (iris draws these names that way), so the first drawing is never tighter than the real one.
 */
const guessWidth = (t: string, fs: number) => Math.ceil(t.length * fs * 0.8);

/** The width, in the drawing's units, that each band name really has: `undefined` for one the page has not measured yet. */
type Measured = (text: string) => number | undefined;

/**
 * Where each bad stretch's name goes: its x, which way it reads, and its row (a name that would touch the one before goes a row
 * down). `measured` is how wide the browser draws a name in this look; a name it has not measured takes a wide guess.
 */
export function bandNames(clock: ClockReport, narrow: boolean, fs = FLOOR_PX, measured: Measured = () => undefined) {
  const { W, R, hx } = frame(narrow, fs);
  const ends: number[] = [];
  return clock.bad.flatMap((b) => {
    const first = bandSpans(b)[0];
    if (!first) return [];
    const text = bandLabel(b), w = (measured(text) ?? guessWidth(text, fs)) + 6;
    // a label sits at its band's start, or ends at the band's end when it would run off the right edge
    const right = hx(first.from) + w > W;
    const x = right ? Math.min(hx(first.to), R) : hx(first.from);
    const from = right ? x - w : x;
    let row = 0;
    while (ends[row] !== undefined && ends[row]! > from) row++;
    ends[row] = right ? x : x + w;
    return [{ key: `${b.from_h}-${b.to_h}`, text, x, right, row }];
  });
}

/**
 * How wide a drawn name is, in the drawing's units. The look decides the case, the spacing and the face, so no formula of the letters
 * can say it, and the engines differ: WebKit's text length leaves the letter spacing out and its bounding box has it, so the wider of
 * the two is the width. An element that is not drawn (or an engine without the call) has none.
 */
function drawnWidth(el: SVGTextElement): number {
  try {
    return Math.max(typeof el.getComputedTextLength === 'function' ? el.getComputedTextLength() : 0, typeof el.getBBox === 'function' ? el.getBBox().width : 0);
  } catch {
    return 0;
  }
}

/**
 * The width each band name takes on screen, read from the drawn words. Read after each drawing; the names are placed again when a
 * width differs, which one more drawing settles because a name's width does not depend on its place.
 */
function useNameWidths(svg: { current: SVGSVGElement | null }, texts: string, fs: number) {
  const widths = useSignal<ReadonlyMap<string, number>>(new Map());
  useLayoutEffect(() => {
    let live = true;
    const read = () => {
      const next = new Map<string, number>();
      for (const el of svg.current?.querySelectorAll<SVGTextElement>('.cband-label') ?? []) {
        const w = drawnWidth(el);
        if (w > 0 && el.textContent) next.set(el.textContent, Math.ceil(w));
      }
      const was = widths.value;
      if (live && (next.size !== was.size || [...next].some(([t, w]) => was.get(t) !== w))) widths.value = next;
    };
    read();
    // a face that loads after the first drawing changes every width
    void document.fonts?.ready.then(read);
    return () => { live = false; };
  }, [texts, fs]);
  return (text: string) => widths.value.get(text);
}

/** `toolAgent` is the name of the agent whose calls the tool strip shows (`tool_agent`), when more than one agent reports. */
export function HoursDiagram({ clock, toolAgent }: { clock: ClockReport; toolAgent?: string }) {
  const narrow = useNarrow();
  const { ref, fs } = useChartFont(narrow ? 320 : 720);
  const svg = useRef<SVGSVGElement>(null);
  const measured = useNameWidths(svg, clock.bad.map(bandLabel).join('|'), fs);
  const names = bandNames(clock, narrow, fs, measured);
  const g = layout(narrow, Math.max(1, ...names.map((n) => n.row + 1)), fs);
  const { W, X0, SLOT, BAR, R, hx } = g;
  const { tip, show, hide } = useTip();
  const active = useSignal<number | null>(null);
  const base = thinkBaseline(clock.hours);
  const set = (h: number | null) => {
    active.value = h;
    if (h === null) hide();
    else show(hourTip(clock, h, base, g));
  };
  const hourAt = (e: PointerEvent) => {
    const r = (e.currentTarget as SVGElement).getBoundingClientRect();
    return Math.max(0, Math.min(23, Math.floor(((e.clientX - r.left) / r.width * W - X0) / SLOT)));
  };
  const onKey = (e: KeyboardEvent) => {
    const at = active.value ?? -1;
    const next = e.key === 'ArrowRight' ? Math.min(23, at + 1) : e.key === 'ArrowLeft' ? Math.max(0, at < 0 ? 0 : at - 1) : e.key === 'Home' ? 0 : e.key === 'End' ? 23 : null;
    if (next === null) return;
    e.preventDefault();
    set(next);
  };
  const youMax = niceMax(Math.max(0, ...clock.hours.map((h) => (h.prompts < FAINT_BELOW ? 0 : per100(h.corrections, h.prompts) ?? 0))));
  const span = thinkSpan(clock.hours, base);
  const swings = clock.hours.map((h) => thinkPercent(h, base)).flatMap((p) => (p === null ? [] : [p - 100]));
  const cutUp = swings.some((d) => d > span), cutDown = swings.some((d) => d < -span);
  const toolMax = niceMax(Math.max(0, ...clock.hours.map((h) => per100(h.tool_errors, h.tool_calls) ?? 0)));
  const { you, model, tool } = g.strips;
  const yTop = (s: { y: number }) => s.y + TITLE;
  const half = (model.h - TITLE) / 2;
  const modelMid = yTop(model) + half;
  const bands = clock.bad.flatMap(bandSpans);
  const colX = (h: number) => hx(h) + (SLOT - BAR) / 2;
  return (
    <div class="cwrap cfocus" ref={ref} role="slider" tabIndex={0} aria-label="Your hours, one column per hour of the day. Use the arrow keys to read each hour." aria-orientation="horizontal" aria-valuemin={0} aria-valuemax={23} aria-valuenow={active.value ?? 0} aria-valuetext={active.value === null ? undefined : hourRange(active.value)} onFocus={() => { if (active.value === null) set(0); }} onBlur={() => set(null)} onKeyDown={onKey}>
      <svg class="cdiagram" ref={svg} style={`--cf:${fs}px`} viewBox={`0 0 ${W} ${g.H}`} aria-hidden="true" onPointerMove={(e) => set(hourAt(e))} onPointerDown={(e) => set(hourAt(e))} onPointerLeave={(e) => { if (document.activeElement !== e.currentTarget.parentElement) set(null); }}>
        {bands.map((b, i) => (
          [you, model, tool].map((s) => <rect key={`${i}-${s.y}`} class="cband" x={hx(b.from)} width={(b.to - b.from) * SLOT} y={yTop(s)} height={s.h - TITLE} />)
        ))}
        {active.value !== null && <rect class="cact" x={hx(active.value)} width={SLOT} y={g.top + TITLE} height={tool.y + tool.h - g.top - TITLE} />}

        {names.map((n) => <text key={n.key} class="cband-label" x={n.x} y={14 + n.row * BAND_ROW} text-anchor={n.right ? 'end' : 'start'}>{n.text}</text>)}

        <text class="cstrip" x={X0} y={you.y + 14}>{narrow ? 'YOU · corrections per 100' : 'YOU · corrections per 100 prompts'}</text>
        <Ticks g={g} y={you.y} h={you.h} max={youMax} />
        {clock.hours.map((h) => {
          const r = per100(h.corrections, h.prompts);
          if (r === null) return null;
          const faint = h.prompts < FAINT_BELOW;
          const top = you.y + you.h - (Math.min(r, youMax) / youMax) * (you.h - TITLE);
          const x = colX(h.h);
          return (
            <g key={h.h}>
              <path class={faint ? 'cbar faint' : 'cbar'} d={colPath(x, BAR, you.y + you.h, top)} />
              {faint && <line class="ccap" x1={x} x2={x + BAR} y1={top} y2={top} />}
            </g>
          );
        })}
        <line class="cbase" x1={X0} x2={R} y1={you.y + you.h} y2={you.y + you.h} />

        <text class="cstrip" x={X0} y={model.y + 14}>{narrow ? 'MODEL · thinking vs usual' : 'THE MODEL · thinking against its usual'}</text>
        <line class="cgrid" x1={X0} x2={R} y1={yTop(model)} y2={yTop(model)} />
        <text class="clab" x={X0 - 8} y={yTop(model) + 4} text-anchor="end">{cutUp ? '≥' : ''}{100 + span}%</text>
        <text class="clab" x={X0 - 8} y={modelMid + 4} text-anchor="end">100%</text>
        <text class="clab" x={X0 - 8} y={model.y + model.h + 4} text-anchor="end">{cutDown ? '≤' : ''}{100 - span}%</text>
        {clock.hours.map((h) => {
          const p = thinkPercent(h, base);
          if (p === null) return null;
          const dev = Math.max(-span, Math.min(span, p - 100));
          const end = modelMid - (dev / span) * half;
          const x = colX(h.h);
          return (
            <g key={h.h}>
              <path class={h.think_n < FAINT_BELOW ? 'cbar faint' : 'cbar'} d={colPath(x, BAR, modelMid, end)} />
              {Math.abs(p - 100) > span && <line class="ccut" x1={x - 2} x2={x + BAR + 2} y1={end} y2={end} />}
              <line class="ctick" x1={x} x2={x + BAR} y1={modelMid} y2={modelMid} />
            </g>
          );
        })}
        <line class="cbase" x1={X0} x2={R} y1={modelMid} y2={modelMid} />

        <text class="cstrip" x={X0} y={tool.y + 14}>{narrow ? `TOOL ERRORS${toolAgent ? ` · ${toolAgent}` : ' · per 100 calls'}` : `TOOL ERRORS${toolAgent ? ` · ${toolAgent}'s` : ' ·'} failed calls per 100`}</text>
        <Ticks g={g} y={tool.y} h={tool.h} max={toolMax} />
        {clock.hours.map((h) => {
          const r = per100(h.tool_errors, h.tool_calls);
          if (r === null) return null;
          const top = tool.y + tool.h - (Math.min(r, toolMax) / toolMax) * (tool.h - TITLE);
          return <path key={h.h} class="cbar" d={colPath(colX(h.h), BAR, tool.y + tool.h, top)} />;
        })}
        <line class="cbase" x1={X0} x2={R} y1={tool.y + tool.h} y2={tool.y + tool.h} />

        {Array.from({ length: 8 }, (_, i) => i * 3).map((h) => (
          <text key={h} class="clab" x={hx(h) + SLOT / 2} y={tool.y + tool.h + 22} text-anchor="middle">{String(h).padStart(2, '0')}</text>
        ))}
        <text class="clab" x={R} y={tool.y + tool.h + 44} text-anchor="end">local time</text>
      </svg>
      <Tip tip={tip} />
    </div>
  );
}

/** Corrections per 100 prompts by time since your last break: four columns, each its own hover and focus target. */
export function BreakChart({ rows }: { rows: ClockBand[] }) {
  const { tip, show, hide } = useTip();
  const narrow = useNarrow();
  const w = narrow ? 320 : 420, h = 150, top = 22, bottom = 118;
  const { ref, fs } = useChartFont(w);
  const x0 = Math.ceil(fs * 2) + 12;
  const rates = rows.map((r) => per100(r.corrections, r.prompts));
  const max = niceMax(Math.max(0, ...rates.map((r) => r ?? 0)));
  const slot = (w - x0 - 8) / Math.max(1, rows.length);
  const bw = Math.min(24, slot - 12);
  return (
    <div class="cwrap cbreak" ref={ref}>
      <svg style={`--cf:${fs}px`} viewBox={`0 0 ${w} ${h}`} role="group" aria-label="Corrections per 100 prompts by time since your last break">
        <line class="cgrid" x1={x0} x2={w - 8} y1={top} y2={top} />
        <text class="clab" x={x0 - 8} y={top + 4} text-anchor="end">{max}</text>
        <text class="clab" x={x0 - 8} y={bottom + 4} text-anchor="end">0</text>
        {rows.map((r, i) => {
          const rate = rates[i]!;
          const cx = x0 + slot * i + slot / 2;
          const y = rate === null ? bottom : bottom - (Math.min(rate, max) / max) * (bottom - top);
          const tipOf = () => show({ left: (cx / w) * 100, title: `since your last break: ${r.band}`, lines: [{ text: breakLine(r).replace(`${r.band} since a break · `, '') }] });
          return (
            <g key={r.band}>
              <path class="cbar" d={colPath(cx - bw / 2, bw, bottom, y)} />
              {rate !== null && <text class="cval" x={cx} y={y - 6} text-anchor="middle">{rate1(rate)}</text>}
              <text class="clab" x={cx} y={bottom + 20} text-anchor="middle">{r.band}</text>
              <rect class="chit" x={cx - slot / 2} y={top - 10} width={slot} height={h - top} tabIndex={0} aria-label={breakLine(r)} onPointerMove={tipOf} onPointerLeave={hide} onFocus={tipOf} onBlur={hide} />
            </g>
          );
        })}
        <line class="cbase" x1={x0} x2={w - 8} y1={bottom} y2={bottom} />
      </svg>
      <Tip tip={tip} />
    </div>
  );
}

const HOUR_HEAD = ['Hour', 'Prompts', 'Corrections', 'Per 100', 'Thinking vs usual', 'Tool errors per 100'] as const;
const BREAK_HEAD = ['Band', 'Prompts', 'Corrections', 'Per 100'] as const;

/** The numbers behind the diagram: one row per hour, then one per break band. Each cell names its column (`data-label`) for the phone, where a row stacks. */
export function HoursTable({ clock }: { clock: ClockReport }) {
  const base = thinkBaseline(clock.hours);
  const fmt = (n: number | null) => (n === null ? '–' : rate1(n));
  return (
    <>
      <table class="ctable">
        <caption>Hours of the day, local time</caption>
        <thead><tr>{HOUR_HEAD.map((t) => <th key={t}>{t}</th>)}</tr></thead>
        <tbody>
          {clock.hours.map((h) => {
            const p = thinkPercent(h, base);
            return (
              <tr key={h.h} class={h.prompts < FAINT_BELOW ? 'faint' : ''}>
                <th scope="row">{hourRange(h.h)}</th><td data-label={HOUR_HEAD[1]}>{h.prompts}</td><td data-label={HOUR_HEAD[2]}>{h.corrections}</td><td data-label={HOUR_HEAD[3]}>{fmt(per100(h.corrections, h.prompts))}</td>
                <td data-label={HOUR_HEAD[4]}>{p === null ? '–' : `${Math.round(p)}%`}</td><td data-label={HOUR_HEAD[5]}>{fmt(per100(h.tool_errors, h.tool_calls))}</td>
              </tr>
            );
          })}
        </tbody>
      </table>
      <table class="ctable">
        <caption>Since your last break</caption>
        <thead><tr>{BREAK_HEAD.map((t) => <th key={t}>{t}</th>)}</tr></thead>
        <tbody>
          {clock.since_break.map((b) => <tr key={b.band}><th scope="row">{b.band}</th><td data-label={BREAK_HEAD[1]}>{b.prompts}</td><td data-label={BREAK_HEAD[2]}>{b.corrections}</td><td data-label={BREAK_HEAD[3]}>{fmt(per100(b.corrections, b.prompts))}</td></tr>)}
        </tbody>
      </table>
    </>
  );
}
