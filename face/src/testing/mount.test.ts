// @vitest-environment happy-dom
import { afterEach, beforeAll, describe, expect, it } from 'vitest';
import { fixtureSource } from '../data/fixture';
import { keepPrefsLocal } from '../prefs';
import { LOOKS } from './looks';
import { mountBoard, unmount } from './mount';

beforeAll(keepPrefsLocal);
afterEach(unmount);

describe('unmount', () => {
  it('takes down every board a test drew, and their key handlers with them', async () => {
    const { Root } = LOOKS[0]!;
    const first = await mountBoard(Root, fixtureSource());
    await mountBoard(Root, fixtureSource());
    unmount();
    expect(document.body.children).toHaveLength(0);
    // a board that was left up would take this Esc and close the card
    first.store.open(first.store.board.value!.columns.flatMap((c) => c.cards)[0]!.id);
    document.body.dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }));
    expect(first.store.selected.value).not.toBeNull();
  });
});
