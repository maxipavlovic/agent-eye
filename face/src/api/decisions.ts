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
