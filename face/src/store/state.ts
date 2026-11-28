import type { Signal } from '@preact/signals';
import type { NightState, RemindSettings } from '../api/types';

export interface Toast {
  id: number;
  text: string;
  tone: 'info' | 'error';
  /** A button on the toast, e.g. Undo. */
  action?: { label: string; run: () => void };
}

/** Shows a toast and gives back its id (`Store.toast`). */
export type Notify = (text: string, tone?: Toast['tone'], action?: Toast['action']) => number;

/** What the parts of the store share: the signals more than one part writes, and the refresh most actions end with. */
export interface State {
  night: Signal<NightState | null>;
  notice: Signal<RemindSettings | null>;
  /** Reloads the board, the night shift and the open card. */
  refresh(): Promise<void>;
}

/** What a failed call does: a toast with the error's message, and `null` for the action to return. */
export function failure(toast: Notify): (e: unknown) => null {
  return (e) => {
    toast(e instanceof Error ? e.message : String(e), 'error');
    return null;
  };
}
