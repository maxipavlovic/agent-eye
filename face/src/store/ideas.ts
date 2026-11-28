import type { Card, IdeaInput, Source } from '../api/types';
import { planNote } from './plan';
import { failure, type Notify, type State } from './state';

/** Ideas: save one, change one, start one. */
export function ideaActions(src: Source, state: State, toast: Notify) {
  const { refresh } = state;
  const fail = failure(toast);

  async function addIdea(input: IdeaInput) {
    try {
      const card = await src.addIdea(input);
      toast('Idea saved');
      await refresh();
      return card;
    } catch (e) {
      fail(e);
      return null;
    }
  }

  async function editIdea(ideaId: number, input: Partial<IdeaInput>) {
    try {
      await src.editIdea(ideaId, input);
      toast('Idea saved');
      await refresh();
      return true;
    } catch (e) {
      fail(e);
      return false;
    }
  }

  async function startIdea(card: Card, background: boolean) {
    if (card.idea_id == null) return fail(new Error('Not an idea'));
    try {
      // a folder that is missing and may be made is made by the start (the button says so)
      const plan = await src.startIdea(card.idea_id, background, false, card.folder_state === 'missing' && card.folder_creatable === true);
      // a background start ran its command: there is nothing to copy
      toast(background ? plan.note || `Started in the background (${plan.job ?? 'job'})` : await planNote(plan, 'Starting'));
      await refresh();
      return plan;
    } catch (e) {
      return fail(e);
    }
  }

  return { addIdea, editIdea, startIdea, folderCheck: (path: string) => src.folderCheck(path) };
}
