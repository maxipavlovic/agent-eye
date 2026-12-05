import { useEffect } from 'preact/hooks';
import { signal, useSignal, type Signal } from '@preact/signals';
import type { Store } from '../store';
import type { DecisionsLog, LogItem } from '../api/types';
import { Hl, HlWords, hlPattern } from './highlight';
import { Sec } from './Sections';
import { ASK_LIMIT, emptyText, firstTab, tabCount, tabView, type DecisionsTab } from './decisionsModel';
import { usePanelEsc } from './panelEsc';

/** Is the DECISIONS view open? The header button sets it. */
export const decisionsPanel = signal(false);

/** What the view says when the engine has no decisions list (one older than the view). */
const OLD_ENGINE = 'This engine cannot list decisions. Update eye, then reload.';

/** How long the search waits for the next key before it asks. */
const TYPING_MS = 250;

const TABS: Array<{ tab: DecisionsTab; label: string }> = [{ tab: 'decided', label: 'DECIDED' }, { tab: 'open', label: 'STILL OPEN' }];

/**
 * One line of the log: when and its status (the server's words), the item, your words under it as the session's panel
 * shows them, then the session it came from. The whole item opens that session; a selection of its text does not.
 */
function Item({ i, open }: { i: LogItem; open: (id: string) => void }) {
  const pick = () => { if (!getSelection()?.toString()) open(i.session.id); };
  return (
    <li class={i.status} onClick={pick}>
      <p class="dmeta">
        {i.status !== 'open' && <time dateTime={new Date(i.at).toISOString()}>{i.date}</time>}
        <span class="dstat">{i.label}</span>
      </p>
      <p class="dtext"><Hl s={i.question} /></p>
      {i.answer && <p class="dans"><Hl s={i.answer} /></p>}
      {i.note && <p class="dnote2"><Hl s={i.note} /></p>}
      {i.quote && <q class="dquote"><Hl s={i.quote} /></q>}
      <button type="button" class="dsess" title="Open this session">{i.session.title}</button>
    </li>
  );
}

/** A tab: its items grouped by project, newest first, with "+N MORE" under a long list. */
function TabList({ log, tab, searching, all, open }: { log: DecisionsLog; tab: DecisionsTab; searching: boolean; all: Signal<boolean>; open: (id: string) => void }) {
  const view = tabView(log, tab, all.value);
  const missing = tabCount(log, tab) - view.loaded;
  if (view.loaded === 0) return <p class="uempty">{emptyText(log, tab, searching)}</p>;
  return (
    <>
      {tab === 'open' && <p class="dnote">Open as of the day shown: a later session may have settled them.</p>}
      {view.groups.map((g) => (
        <Sec key={g.project} t={g.project} n={g.total}>
          <ul class="dlog">{g.items.map((i, k) => <Item key={`${i.session.id}|${i.at}|${k}`} i={i} open={open} />)}</ul>
        </Sec>
      ))}
      {(view.hidden > 0 || all.value) && (
        <p class="dmore"><button class="lnk" aria-expanded={all.value} onClick={() => { all.value = !all.value; }}>{all.value ? 'SHOW LESS' : `+${view.hidden} MORE`}</button></p>
      )}
      {missing > 0 && <p class="unote">{missing} more matched and are not loaded. Search for words to narrow them.</p>}
    </>
  );
}

/**
 * The DECISIONS view: what was decided and what is still open across every project, from `GET /api/decisions` (the log
 * `eye decisions` prints). DECIDED and STILL OPEN are two tabs with their counts, a search over the items' words is
 * the server's (the board's own search finds sessions), and an item opens its session.
 */
export function DecisionsHost({ store }: { store: Store }) {
  const open = decisionsPanel.value;
  const typed = useSignal('');
  /** The words the log was last asked for: what was typed, once the typing paused. */
  const words = useSignal('');
  const log = useSignal<DecisionsLog | null>(null);
  /** Why the log is not there, in the engine's words (an older engine: the line to update). */
  const failed = useSignal<string | null>(null);
  const tab = useSignal<DecisionsTab>('decided');
  const all = useSignal(false);
  useEffect(() => {
    if (!open) return;
    typed.value = '';
    words.value = '';
    log.value = null;
    failed.value = null;
    tab.value = 'decided';
    all.value = false;
  }, [open]);
  useEffect(() => {
    if (!open) return;
    const t = setTimeout(() => { words.value = typed.value.trim(); }, TYPING_MS);
    return () => clearTimeout(t);
  }, [open, typed.value]);
  useEffect(() => {
    if (!open) return;
    let live = true;
    failed.value = null;
    void store.decisions({ words: words.value, limit: ASK_LIMIT }).then((r) => {
      if (!live) return;
      // the tab to start on is chosen from the first answer, before anything was searched
      if (r && log.value === null && words.value === '') tab.value = firstTab(r);
      log.value = r;
      failed.value = r === null ? OLD_ENGINE : null;
      all.value = false;
    }, (e: unknown) => {
      if (!live) return;
      // a search the engine refused says why, in its words; the view never blames the version for it
      log.value = null;
      failed.value = e instanceof Error ? e.message : String(e);
    });
    return () => { live = false; };
  }, [open, words.value]);
  usePanelEsc(decisionsPanel);
  if (!open) return null;
  const close = () => { decisionsPanel.value = false; };
  const pick = (id: string) => { close(); store.open(id); };
  const l = log.value;
  const searching = words.value !== '';
  return (
    <>
      <div class="scrim" role="presentation" onClick={close} />
      <aside class="pagewrap" aria-label="Decisions">
        <div class="page decisions">
          <button class="x" onClick={close} aria-label="Close (Esc)">ESC ✕</button>
          <header class="dh"><div><h2>Decisions</h2><p class="umeta">{l ? l.header : 'What you decided with your agents, and what is still open'}</p></div></header>
          <label class="dsearch">
            <input type="search" aria-label="Search the decisions" placeholder="Search the decisions" autocomplete="off" value={typed.value} onInput={(e) => { typed.value = e.currentTarget.value; }} />
          </label>
          <div class="acts" role="tablist" aria-label="Decisions">
            {TABS.map((t) => (
              <button key={t.tab} role="tab" aria-selected={tab.value === t.tab} class={`btn sm${tab.value === t.tab ? '' : ' ghost'}`} onClick={() => { tab.value = t.tab; all.value = false; }}>
                {t.label}{l && <b class="dn"> {tabCount(l, t.tab)}</b>}
              </button>
            ))}
          </div>
          {!l && !failed.value && <p class="state">Loading…<i class="dots" /></p>}
          {failed.value && <p class="state">{failed.value}</p>}
          {l && (
            <HlWords.Provider value={hlPattern(words.value)}>
              <div role="tabpanel" aria-label={TABS.find((t) => t.tab === tab.value)!.label}>
                <TabList log={l} tab={tab.value} searching={searching} all={all} open={pick} />
              </div>
            </HlWords.Provider>
          )}
        </div>
        <div class="dis" />
      </aside>
    </>
  );
}
