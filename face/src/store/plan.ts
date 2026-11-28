import type { ResumePlan } from '../api/types';

/** Puts text on the clipboard from the page; false when the page may not (an insecure context, no permission). */
async function copyText(text: string): Promise<boolean> {
  try {
    await navigator.clipboard.writeText(text);
    return true;
  } catch {
    return false;
  }
}

/**
 * What a resume or a start did, as one sentence. A plan in copy mode is also copied here, in the
 * browser: the daemon often cannot reach the clipboard (Linux without a session clipboard), the page can.
 */
export async function planNote(plan: ResumePlan, doing: string): Promise<string> {
  if (plan.mode === 'copy') return (await copyText(plan.command)) ? 'Command copied' : plan.note || 'Copy the command from the panel';
  return plan.note || `${doing} in a new terminal`;
}
