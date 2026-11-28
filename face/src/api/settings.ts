// Shapes of GET and POST /api/settings and /api/remind/settings (docs/api.md).

/** GET and POST /api/remind/settings: the desktop notice when a reminder falls due, for every reminder on this machine. */
export interface RemindSettings {
  notify: boolean;
  /** This machine can show a desktop notice at all; when false the board offers no switch. */
  available: boolean;
}

/** One setting of GET /api/settings; `restart` says the daemon reads it only when it starts. */
export interface BoolSetting { type: 'bool'; value: boolean; restart?: boolean }
export interface TextSetting { type: 'text'; max: number; value: string; restart?: boolean }
/**
 * `summary.model`: also the agent that writes summaries (its name, null when none does), the model it is given while
 * `value` is empty (`""` when it names none) and the model names it takes, the default first. Older engines send none of the three.
 */
export interface ModelSetting extends TextSetting { agent?: string | null; default?: string; choices?: string[] }
export interface IntSetting { type: 'int'; min: number; max: number; value: number; restart?: boolean }
export interface ChoiceSetting { type: 'choice'; choices: string[]; value: string; restart?: boolean }
/** `HH:MM-HH:MM`, local time. */
export interface WindowSetting { type: 'window'; value: string; restart?: boolean }
/** The agents eye follows: `value` is the enabled ids in order, `choices` every agent eye knows. */
export interface AgentsSetting { type: 'agents'; choices: Array<{ id: string; name: string }>; value: string[]; restart?: boolean }
/**
 * A program origin found on this machine: `name` is the word a card shows (App, Headless), `about` what started its
 * sessions, `sessions` how many it has (not hidden, not archived by hand), `needs_you` how many quiet takes out of
 * Needs you (a due reminder or a move by hand keeps one there), whether it is on now or not.
 */
export interface OriginChoice { id: string; name: string; about: string; sessions: number; needs_you: number }
/**
 * `board.quiet`: the origins whose sessions are quiet (`value`, as set) and the program origins found here (`choices`),
 * plus any that is set with no sessions left. Empty `choices`: no session started by a program on this machine.
 */
export interface OriginsSetting { type: 'origins'; choices: OriginChoice[]; value: string[]; restart?: boolean }

/** GET and POST /api/settings: the config keys the board may change, read from the file each time. */
export interface SettingsState {
  settings: {
    'summary.enabled': BoolSetting;
    'summary.model': ModelSetting;
    'board.quiet': OriginsSetting;
    'night.enabled': BoolSetting;
    'night.window': WindowSetting;
    'night.parallel': IntSetting;
    'night.isolation': ChoiceSetting;
    'remind.notify': BoolSetting;
    'agents.enabled': AgentsSetting;
    'clock.enabled': BoolSetting;
    'clock.llm': BoolSetting;
    'clock.hints': BoolSetting;
    'clock.break_minutes': IntSetting;
    'clock.idle': BoolSetting & { available?: boolean };
  };
}

/** Body of POST /api/settings: any of the keys, each with its new value; the engine checks all before it writes. */
export type SettingsInput = { [K in keyof SettingsState['settings']]?: SettingsState['settings'][K]['value'] };
