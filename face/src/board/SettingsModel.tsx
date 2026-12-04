import { useEffect, useRef } from 'preact/hooks';
import { useSignal } from '@preact/signals';
import type { ModelOption, ModelSetting, SettingsInput } from '../api/types';
import { restartNote } from './SettingsParts';

/** The value of "Other…" in the choice: never a model name, which has no spaces. */
const OTHER = ' other';

/**
 * The choice's options before "Other…", as [value, text], for an engine that sends no pairs: the agent's default (an
 * empty value), each other name it takes, and the value now when it is none of those.
 */
export function modelOptions(m: ModelSetting): Array<[string, string]> {
  const def = m.default ?? '';
  const named = (m.choices ?? []).filter((c) => c !== def);
  const out: Array<[string, string]> = [['', def ? `Default: ${def}` : 'Default'], ...named.map((c): [string, string] => [c, c])];
  if (m.value && !named.includes(m.value)) out.push([m.value, m.value]);
  return out;
}

/** What an option stands for in the choice: its agent and the model it sets. */
const keyOf = (o: Pick<ModelOption, 'agent' | 'value'>) => `${o.agent}|${o.value}`;

/** The pairs of one agent under the agent's name, in the order the engine sent them. */
function byAgent(options: ModelOption[]): Array<{ agent: string; name: string; options: ModelOption[] }> {
  const out: Array<{ agent: string; name: string; options: ModelOption[] }> = [];
  for (const o of options) {
    const g = out.find((x) => x.agent === o.agent);
    if (g) g.options.push(o); else out.push({ agent: o.agent, name: o.agent_name, options: [o] });
  }
  return out;
}

/**
 * The agent and model that write summaries, judge corrections and read sessions for decisions: one choice of agent ·
 * model pairs, each saying what it covers in the engine's own words, saved at once as `summary.agent` and
 * `summary.model`, and "Other…", which shows a field for any other model name of the agent in use. An engine that sends
 * no pairs gets the model alone.
 */
export function ModelPick({ m, sample, save }: { m: ModelSetting; sample: boolean; save: (input: SettingsInput) => Promise<boolean> }) {
  const other = useSignal(false);
  const draft = useSignal('');
  const field = useRef<HTMLInputElement>(null);
  useEffect(() => { if (other.value) field.current?.focus(); }, [other.value]);
  const pairs = m.options ?? [];
  const now = pairs.find((o) => o.selected);
  const shown = pairs.length ? (now ? keyOf(now) : '') : m.value;
  const pick = async (e: Event) => {
    const select = e.currentTarget as HTMLSelectElement;
    const v = select.value;
    if (v === OTHER) {
      // a name of its own is there to edit; a listed one is in the choice already
      draft.value = (m.choices ?? []).includes(m.value) ? '' : m.value;
      other.value = true;
      return;
    }
    other.value = false;
    const chosen = pairs.find((o) => keyOf(o) === v);
    if (chosen) {
      if (v !== shown && !(await save({ 'summary.agent': chosen.agent, 'summary.model': chosen.value }))) select.value = shown;
    } else if (v !== m.value && !(await save({ 'summary.model': v }))) {
      select.value = m.value;
    }
  };
  const submit = async (e: Event) => {
    e.preventDefault();
    const v = draft.value.trim();
    if (v === m.value || (await save({ 'summary.model': v }))) other.value = false;
  };
  return (
    <form class="nset" onSubmit={submit}>
      <label>{pairs.length ? 'AGENT · MODEL' : 'MODEL FOR SUMMARIES'}
        <select value={other.value ? OTHER : shown} disabled={sample} onChange={pick}>
          {pairs.length
            ? byAgent(pairs).map((g) => (
              <optgroup key={g.agent} label={g.name}>
                {g.options.map((o) => <option key={keyOf(o)} value={keyOf(o)} disabled={!o.usable}>{o.label} — {o.covers}</option>)}
              </optgroup>
            ))
            : modelOptions(m).map(([v, text]) => <option key={v} value={v}>{text}</option>)}
          <option value={OTHER}>Other…</option>
        </select>
      </label>
      {other.value && (
        <>
          <label>MODEL NAME
            <input ref={field} value={draft.value} maxLength={m.max} disabled={sample} onInput={(e) => { draft.value = e.currentTarget.value; }} placeholder="empty: the agent's default" autocomplete="off" spellcheck={false} />
          </label>
          <button class="btn sm" type="submit" disabled={sample}>SET</button>
        </>
      )}
      <span class="hint">
        {pairs.length
          ? <>The agent and model {m.agent ?? 'your agent'} uses to write summaries, judge corrections and read sessions for decisions. {m.decisions?.text} A summary is short, so a small model is fine for it.</>
          : <>The model {m.agent ?? 'your agent'} writes summaries with, and judges corrections with from the next nightly pass. Small is fine: a summary is short.</>}
        {restartNote(m.restart, 'Summaries')}
      </span>
    </form>
  );
}
