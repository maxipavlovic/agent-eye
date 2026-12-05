// Shapes of what the nightly pass found in a session (docs/api.md): decisions and questions. Times are Unix milliseconds.

/** A decision the pass found: what you chose, said or agreed to. `deferred` is one you left for later. */
export type DecisionStatus = 'accepted' | 'rejected' | 'deferred';
/** A question the pass found: open at the end of what it read, or settled since. */
export type QuestionStatus = 'open' | 'resolved';

/** What a card in Needs you says about the questions the pass found open, as part of why it is there. It never moves a card. */
export interface OpenQuestions {
  count: number;
  /** One sentence, worded by the engine: "2 questions still open". */
  text: string;
}

/** What a line of the log says about itself: `picked` is your answer to a multiple-choice question the agent asked, `open` a question nobody answered. */
export type LogStatus = 'picked' | 'accepted' | 'rejected' | 'deferred' | 'open';

/** The session a line of the log comes from. */
export interface LogSession {
  id: string;
  short_id: string;
  title: string;
  /** The project as the board names it (`other` for a session with no folder). */
  project: string;
  agent: string;
}

/** One line of the log (GET /api/decisions: what `eye decisions --json` prints). The server wrote `date`, `label`, `text` and `line`; the board shows them as they are. */
export interface LogItem {
  status: LogStatus;
  /** When it was decided; for an open question, when it was asked or last seen open (Unix ms). */
  at: number;
  /** The day, as the server words it: `17 Nov`, with the year when it is not this year's. */
  date: string;
  /** The status as the line says it: `accepted`, `rejected`, `deferred`, `picked`, and for a question `open as of 17 Nov`. */
  label: string;
  /** What the line says: the question and the pick, the decision, or the question. */
  text: string;
  /** The question asked, or the decision's own words. */
  question: string;
  /** What you picked (`picked` only). */
  answer: string | null;
  /** What you typed beside your pick. */
  note: string | null;
  /** `asked`: a multiple-choice question. `read`: found by the nightly pass reading the conversation. */
  source: 'asked' | 'read';
  /** For `read`: your words it rests on. */
  quote: string | null;
  session: LogSession;
  /** The line as `eye decisions` prints it (columns lined up, for a terminal). */
  line: string;
}

/** The log: the counts are of everything that matched, `items` the newest first (decisions, then the open questions) up to the limit asked for, `more` what the limit left out. */
export interface DecisionsLog {
  header: string;
  project: string | null;
  words: string[];
  decisions: number;
  open: number;
  more: number;
  items: LogItem[];
}

/** What the board asks the log for. */
export interface DecisionsQuery {
  /** Words an item must match, as typed. */
  words?: string;
  /** Only the questions still open. */
  open?: boolean;
  /** Only this project, by name. */
  project?: string;
  /** Archived and hidden sessions too. */
  all?: boolean;
  limit?: number;
}
