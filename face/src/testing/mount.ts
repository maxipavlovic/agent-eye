import { h, render, type ComponentChild, type ComponentType } from 'preact';
import { act } from 'preact/test-utils';
import { expect, vi } from 'vitest';
import type { Source } from '../api/types';
import { LookProvider } from '../board/look';
import { TEST_LOOK } from '../board/testLook';
import { createStore, type Store } from '../store';

// What the component tests share: drawing a look's board (or one shared part) on a page and taking it down again.

const mounted = new Set<HTMLElement>();

/** A new element on the page; `unmount` takes it down. */
function place(): HTMLElement {
  const root = document.createElement('div');
  document.body.appendChild(root);
  mounted.add(root);
  return root;
}

/** The board is up when the sample's cards are drawn. */
export const sampleCards = (root: HTMLElement) => expect(root.querySelectorAll('.card').length).toBeGreaterThan(5);

/** What `mountBoard` gives back: the store, the page's root and two selectors that look only inside it. */
export interface Mounted {
  store: Store;
  root: HTMLElement;
  $: <T extends Element = HTMLElement>(sel: string) => T | null;
  $$: <T extends Element = HTMLElement>(sel: string) => T[];
}

/** Draw a look's `Root` on a store over `src` and wait until `ready` holds (by default: the sample's cards are there). */
export async function mountBoard(Root: ComponentType<{ store: Store }>, src: Source, ready: (root: HTMLElement, store: Store) => void = sampleCards): Promise<Mounted> {
  const store = createStore(src);
  const root = place();
  render(h(Root, { store }), root);
  await vi.waitFor(() => ready(root, store));
  const $ = <T extends Element = HTMLElement>(sel: string) => root.querySelector<T>(sel);
  const $$ = <T extends Element = HTMLElement>(sel: string) => [...root.querySelectorAll<T>(sel)];
  return { store, root, $, $$ };
}

/** Draw one shared part on its own, in a look that draws nothing. */
export function mountPart(vnode: ComponentChild): HTMLElement {
  const root = place();
  render(h(LookProvider, { look: TEST_LOOK }, vnode), root);
  return root;
}

/** Take down everything `mountBoard` and `mountPart` drew, so no key handler outlives its test; call it from `afterEach`
 *  and between two mounts in one test. Preact runs the clean-up of an effect after the next paint; `act` runs it now. */
export function unmount(): void {
  void act(() => { for (const root of mounted) render(null, root); });
  for (const root of mounted) root.remove();
  mounted.clear();
}
