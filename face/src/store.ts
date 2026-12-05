import { ACCENTS, parseAccent, type AccentId } from './accents';
import { remindWhen } from './format';
import { pushPref } from './prefs';
import { ApiError } from './data/live';
import { ideaActions } from './store/ideas';
import { looseActions } from './store/loose';
import { nightActions } from './store/night';
import { tidyActions } from './store/tidy';
import { planNote } from './store/plan';
import { settingsActions } from './store/settings';
import { failure, type State, type Toast } from './store/state';
import { signal, computed, effect, batch, type Signal, type ReadonlySignal } from '@preact/signals';
import type {
  Agent, ArchivePage, Board, Card, CardDetail, ColumnId, Connection, ConversationPage, DecisionsLog, DecisionsQuery, IdeaInput, MoveTarget,
  ClockHint, ClockReport, FolderCheck, LooseAct, NightPlanInput, NightState, RemindInput, RemindSettings, ResumePlan, SearchHit, SettingsInput, SettingsState, Source, StartPlan, TidyPlanInput, MemoryStore, ToolsReport, UsageReport,
} from './api/types';

/** The weeks the hint is worked out over: the window HOURS and the picker use by default. */
const CLOCK_HINT_WEEKS = 4;
/** How often the board asks the clock for its hint while hints are on. */
const CLOCK_HINT_EVERY_MS = 5 * 60_000;

export type ThemePref = 'auto' | 'light' | 'dark';
export type Theme = 'light' | 'dark';

export type { Toast };

/** Everything a look needs. Looks read signals and call actions; they never fetch. */
export interface Store {
  readonly source: Source['name'];
  board: ReadonlySignal<Board | null>;
  /** id of the card whose detail is open, or null. */
  selected: ReadonlySignal<string | null>;
  detail: ReadonlySignal<CardDetail | null>;
  query: ReadonlySignal<string>;
  /** null when the query is empty. */
  results: ReadonlySignal<SearchHit[] | null>;
  searching: ReadonlySignal<boolean>;
  connection: ReadonlySignal<Connection>;
  themePref: ReadonlySignal<ThemePref>;
  /** The accent colour; also set as <html data-accent="..."> (not for the default, vermilion). */
  accent: ReadonlySignal<AccentId>;
  /** Resolved theme; also set as <html data-theme="light|dark">. */
  theme: ReadonlySignal<Theme>;
  toasts: ReadonlySignal<Toast[]>;
  /** The enabled agents; empty until known (or when the engine has no agent list). */
  agents: ReadonlySignal<Agent[]>;
  /** The desktop notice for due reminders; null until loaded, and when the engine has no such setting (the switch is hidden). */
  notice: ReadonlySignal<RemindSettings | null>;
  /** Number of cards in Needs you. */
  needsYou: ReadonlySignal<number>;
  /** The quiet "your corrections usually rise now" line; null unless `[clock] hints` is on and it is that time. */
  clockHint: ReadonlySignal<ClockHint | null>;
  error: ReadonlySignal<string | null>;

  open(id: string): void;
  close(): void;
  search(q: string): void;
  move(id: string, to: MoveTarget): Promise<void>;
  /** Hides (or shows again) a session; hidden ones are left out of the board and search. */
  setHidden(id: string, hidden: boolean): Promise<void>;
  /** Removes a session from eye (and with `transcript` from its agent); true when it went, else a toast says why. */
  forget(id: string, transcript: boolean): Promise<boolean>;
  /** Runs the resume plan for real on the live source (opens iTerm); returns the plan. */
  resume(id: string, fork?: boolean): Promise<ResumePlan | null>;
  /** Usage over the last `days` days; null (quietly) when the engine cannot say. */
  usage(days: number, series?: 'project' | 'model'): Promise<UsageReport | null>;
  /** The tool calls of the last `days` days and what each agent carries; null (quietly) when the engine cannot say. */
  tools(days: number): Promise<ToolsReport | null>;
  /** The steering clock over `weeks` weeks; null (quietly) when the engine has no clock (a 404); any other failure is thrown. */
  clock(weeks: number): Promise<ClockReport | null>;
  /** What was decided and what is still open in every project; null (quietly) when the engine has no such list (a 404); any other failure is thrown. */
  decisions(q: DecisionsQuery): Promise<DecisionsLog | null>;
  /** The config keys the board may change; null (quietly) when the engine has no settings. */
  settings(): Promise<SettingsState | null>;
  /** Saves the given keys; the new state, or null with a toast that says why nothing was saved. */
  saveSettings(input: SettingsInput): Promise<SettingsState | null>;
  /** Messages of a session, newest page first; null (quietly) when they cannot be had. */
  conversation(id: string, before?: number | null, limit?: number): Promise<ConversationPage | null>;
  /** One session as a page to save, with its file name; null after a toast says why there is none. */
  exportSession(id: string): Promise<{ name: string; blob: Blob } | null>;
  /** True when saved; on failure a toast says why and the caller keeps the form open. */
  /** The saved idea's card (its `idea_id` plans it for tonight), or null after a toast says why. */
  addIdea(input: IdeaInput): Promise<Card | null>;
  editIdea(ideaId: number, input: Partial<IdeaInput>): Promise<boolean>;
  startIdea(card: Card, background: boolean): Promise<StartPlan | null>;
  /** What a typed folder is (the idea form's hint); rejects when the engine cannot say. */
  folderCheck(path: string): Promise<FolderCheck>;
  /** Sets (`when`, in the words of `eye remind`) or clears a reminder; true when saved, else a toast says why. */
  remind(id: string, input: RemindInput): Promise<boolean>;
  /** Stops, removes or ignores one thing a session left behind; the page asked first. True when done, else a toast says why. */
  looseAct(action: LooseAct, key: string): Promise<boolean>;
  /** Opens the session with a message that lists what it left behind. */
  looseSend(id: string): Promise<boolean>;
  /** Several leftover actions in a row (REMOVE ALL, IGNORE ALL), with one toast and one refresh; true when all worked. */
  looseActAll(acts: { action: LooseAct; key: string }[]): Promise<boolean>;
  /** The night shift: null until loaded, and when the engine has none (the chip and sections stay hidden). */
  night: ReadonlySignal<NightState | null>;
  loadNight(): void;
  /** Switch on or off, the window, `parallel`; true when saved, else a toast says why. */
  nightSettings(input: { enabled?: boolean; window?: string; parallel?: number }): Promise<boolean>;
  /** Plans a run for tonight; true when planned, else a toast says why (a missing prompt, a limit eye cannot check). */
  nightPlan(input: NightPlanInput): Promise<boolean>;
  nightCancel(id: number): Promise<boolean>;
  nightLimit(id: number, limit: string): Promise<boolean>;
  /** Removes the run's worktree and branch (or copy); the page asked first. */
  nightDiscard(id: number, loseChanges: boolean): Promise<boolean>;
  nightOpen(id: number): Promise<boolean>;
  /** Puts a repo copy's night branch into the original repo; the page asked first. */
  nightBring(id: number): Promise<boolean>;
  /** The memory stores that can be tidied and where their latest tidy stands: null until loaded, and when the engine has none. */
  tidyStores: ReadonlySignal<MemoryStore[] | null>;
  loadTidyStores(): void;
  /** Plans a tidy of one store for tonight; true when planned, else a toast says why. */
  tidyPlan(input: TidyPlanInput): Promise<boolean>;
  /** What a tidy changed, as text (it holds the text of memories), or null after a toast says why. */
  tidyDiff(id: number): Promise<string | null>;
  /** Backs your memory up and replaces it with the result; the page asked first. */
  tidyApply(id: number): Promise<boolean>;
  /** Puts back the backup APPLY made; the page asked first. `evenIfChanged`: also when the memory changed since (it is backed up first). */
  tidyUndo(id: number, evenIfChanged: boolean): Promise<boolean>;
  /** Reads the desktop notice setting into `notice`; an engine without it leaves `notice` null, quietly. */
  loadNotice(): void;
  /** Asks the clock whether to show its hint now; it asks again every few minutes while hints are on. */
  loadClockHint(): void;
  /** Turns the desktop notice for every reminder on or off; a toast says why when it cannot. */
  setNotice(on: boolean): Promise<void>;
  archive(offset: number, limit?: number): Promise<ArchivePage>;
  setTheme(pref: ThemePref): void;
  setAccent(id: AccentId): void;
  toast(text: string, tone?: Toast['tone'], action?: Toast['action']): number;
  dismissToast(id: number): void;
  refresh(): Promise<void>;
}

const THEME_KEY = 'eye.theme';
const ACCENT_KEY = 'eye.accent';

function readPref(fallback: ThemePref): ThemePref {
  try {
    const v = localStorage.getItem(THEME_KEY);
    if (v === 'light' || v === 'dark' || v === 'auto') return v;
  } catch { /* storage blocked */ }
  return fallback;
}

function readAccent(): AccentId {
  try { return parseAccent(localStorage.getItem(ACCENT_KEY)); } catch { /* storage blocked */ }
  return parseAccent(null);
}

/** `defaultTheme`: the theme until one is chosen (the offline board opens in daylight). */
export function createStore(src: Source, { defaultTheme = 'auto' }: { defaultTheme?: ThemePref } = {}): Store {
  const board = signal<Board | null>(null);
  const selected = signal<string | null>(null);
  const detail = signal<CardDetail | null>(null);
  const query = signal('');
  const results = signal<SearchHit[] | null>(null);
  const searching = signal(false);
  const connection = signal<Connection>(src.name === 'fixture' ? 'fixture' : 'connecting');
  const toasts = signal<Toast[]>([]);
  const error = signal<string | null>(null);
  const themePref = signal<ThemePref>(readPref(defaultTheme));
  const agents = signal<Agent[]>([]);
  const notice = signal<RemindSettings | null>(null);
  const night = signal<NightState | null>(null);
  const clockHint = signal<ClockHint | null>(null);

  const mq = typeof matchMedia === 'function' ? matchMedia('(prefers-color-scheme: dark)') : null;
  const systemDark = signal(mq?.matches ?? false);
  mq?.addEventListener('change', (e) => { systemDark.value = e.matches; });
  // another page of this origin (the site's own theme switch, around the embedded demo board) changed the saved theme
  if (typeof addEventListener === 'function') {
    addEventListener('storage', (e) => {
      if (e.key === THEME_KEY && (e.newValue === 'light' || e.newValue === 'dark' || e.newValue === 'auto')) themePref.value = e.newValue;
    });
  }
  const theme = computed<Theme>(() =>
    themePref.value === 'auto' ? (systemDark.value ? 'dark' : 'light') : themePref.value);
  effect(() => { document.documentElement.dataset.theme = theme.value; });
  const accent = signal<AccentId>(readAccent());
  effect(() => {
    // vermilion is what the style sheet says without an attribute
    if (accent.value === ACCENTS[0].id) delete document.documentElement.dataset.accent;
    else document.documentElement.dataset.accent = accent.value;
  });

  const needsYou = computed(() =>
    board.value?.columns.find((c) => c.id === 'needs_you')?.cards.length ?? 0);

  let toastSeq = 0;
  function dismissToast(id: number) {
    toasts.value = toasts.value.filter((x) => x.id !== id);
  }
  function toast(text: string, tone: Toast['tone'] = 'info', action?: Toast['action']) {
    const t: Toast = { id: ++toastSeq, text, tone, action };
    toasts.value = [...toasts.value, t];
    setTimeout(() => dismissToast(t.id), tone === 'error' || action ? 8000 : 4000);
    return t.id;
  }

  const fail = failure(toast);
  const state: State = { night, notice, refresh };
  const nights = nightActions(src, state, toast);
  const tidies = tidyActions(src, state, toast);

  async function refresh() {
    try {
      const b = await src.board();
      batch(() => { board.value = b; error.value = null; });
      nights.loadNight();
      const id = selected.value;
      if (id) detail.value = await src.card(id);
    } catch (e) {
      error.value = e instanceof Error ? e.message : String(e);
    }
  }

  let openSeq = 0;
  function open(id: string) {
    const seq = ++openSeq;
    selected.value = id;
    const known = board.value?.columns.flatMap((c) => c.cards).find((c) => c.id === id);
    detail.value = known ? { prompts: [], first_prompt: null, last_assistant_text: null, resume_mode: '', ...known } : null;
    src.card(id).then((d) => { if (seq === openSeq) detail.value = d; }, fail);
  }

  function close() {
    openSeq++;
    batch(() => { selected.value = null; detail.value = null; });
  }

  let searchTimer: ReturnType<typeof setTimeout> | undefined;
  let searchSeq = 0;
  function search(q: string) {
    query.value = q;
    clearTimeout(searchTimer);
    if (!q.trim()) {
      searchSeq++;
      batch(() => { results.value = null; searching.value = false; });
      return;
    }
    searching.value = true;
    searchTimer = setTimeout(() => {
      const seq = ++searchSeq;
      src.search(q.trim()).then((r) => {
        if (seq !== searchSeq) return;
        batch(() => { results.value = r.results; searching.value = false; });
      }, (e) => { searching.value = false; fail(e); });
    }, 150);
  }

  /** Moves the card locally right away; the server's answer (or the next refresh) corrects it. */
  function placeLocally(id: string, to: ColumnId) {
    const b = board.value;
    if (!b) return;
    let moved: Card | undefined;
    const columns = b.columns.map((c) => {
      const keep = c.cards.filter((x) => (x.id === id ? ((moved = x), false) : true));
      return keep.length === c.cards.length ? c : { ...c, cards: keep };
    });
    if (!moved) return;
    const card: Card = { ...moved, column: to, manual: true };
    board.value = {
      ...b,
      columns: columns.map((c) => (c.id === to ? { ...c, cards: [card, ...c.cards] } : c)),
    };
  }

  async function move(id: string, to: MoveTarget) {
    const before = board.value;
    if (to !== 'auto' && to !== 'archive') {
      placeLocally(id, to);
      // The open panel follows at once, before the server answers.
      const d = detail.value;
      if (d && d.id === id) detail.value = { ...d, column: to, manual: true };
    }
    try {
      await src.move(id, to);
      await refresh();
    } catch (e) {
      board.value = before;
      fail(e);
    }
  }

  async function setHidden(id: string, hide: boolean) {
    const before = { board: board.value, results: results.value };
    if (hide) {
      batch(() => {
        const b = board.value;
        if (b) board.value = { ...b, columns: b.columns.map((c) => ({ ...c, cards: c.cards.filter((x) => x.id !== id) })) };
        if (results.value) results.value = results.value.filter((h) => h.card.id !== id);
      });
    }
    try {
      await src.setHidden(id, hide);
      await refresh();
      if (!hide && query.value.trim()) search(query.value);
    } catch (e) {
      batch(() => { board.value = before.board; results.value = before.results; });
      fail(e);
    }
  }

  async function forget(id: string, transcript: boolean) {
    try {
      await src.forget(id, transcript);
      if (selected.value === id) close();
      toast(transcript ? 'Forgotten, with its transcript' : 'Forgotten');
      await refresh();
      return true;
    } catch (e) {
      fail(e);
      await refresh();
      return false;
    }
  }

  async function usage(days: number, series?: 'project' | 'model') {
    try {
      return await src.usage(days, series);
    } catch {
      return null;
    }
  }

  async function tools(days: number) {
    try {
      return await src.tools(days);
    } catch {
      return null;
    }
  }

  async function decisions(q: DecisionsQuery) {
    try {
      return await src.decisions(q);
    } catch (e) {
      if (e instanceof ApiError && e.status === 404) return null;
      throw e;
    }
  }

  async function clock(weeks: number) {
    try {
      return await src.clock(weeks);
    } catch (e) {
      if (e instanceof ApiError && e.status === 404) return null;
      throw e;
    }
  }

  async function conversation(id: string, before: number | null = null, limit = 10) {
    try {
      return await src.conversation(id, limit, before);
    } catch {
      return null;
    }
  }

  async function exportSession(id: string) {
    try {
      return await src.exportSession(id);
    } catch (e) {
      fail(e);
      return null;
    }
  }

  async function resume(id: string, fork = false) {
    try {
      const plan = await src.resume(id, false, fork);
      toast(await planNote(plan, fork ? 'Forking' : 'Opening'));
      return plan;
    } catch (e) {
      return fail(e);
    }
  }

  function setAccent(id: AccentId) {
    accent.value = id;
    pushPref(ACCENT_KEY, id);
  }

  async function remind(id: string, input: RemindInput) {
    try {
      const c = await src.remind(id, input);
      toast(input.clear ? 'Reminder cleared' : `Reminder set: ${remindWhen(c.remind_at ?? Date.now())}`);
      await refresh();
      return true;
    } catch (e) {
      fail(e);
      return false;
    }
  }

  let hintTimer: ReturnType<typeof setTimeout> | undefined;
  function loadClockHint() {
    clearTimeout(hintTimer);
    src.clock(CLOCK_HINT_WEEKS).then((c) => {
      clockHint.value = c.enabled && c.hints ? c.now.hint ?? null : null;
      // nobody needs the question again until hints are switched on, and the settings panel asks then
      if (c.enabled && c.hints) hintTimer = setTimeout(loadClockHint, CLOCK_HINT_EVERY_MS);
    }, () => { clockHint.value = null; });
  }

  function setTheme(pref: ThemePref) {
    themePref.value = pref;
    pushPref(THEME_KEY, pref);
  }

  src.subscribe(() => { void refresh(); }, (s) => { connection.value = s; });
  void refresh();
  loadClockHint();
  src.agents().then((r) => { agents.value = r.agents; }, () => { /* an older engine has no agent list: one agent */ });

  return {
    ...nights,
    ...tidies,
    ...looseActions(src, state, toast),
    ...ideaActions(src, state, toast),
    ...settingsActions(src, state, toast),
    source: src.name,
    board, selected, detail, query, results, searching, connection, themePref, accent, theme, toasts, agents, notice, night, needsYou, clockHint, error,
    open, close, search, move, setHidden, forget, resume, usage, tools, clock, decisions, conversation, exportSession, remind, loadClockHint,
    archive: (offset, limit = 50) => src.archive(offset, limit),
    setTheme, setAccent, toast, dismissToast, refresh,
  };
}

export type { Signal };
