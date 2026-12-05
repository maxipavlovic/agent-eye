// @vitest-environment happy-dom
import { h, render } from 'preact';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { FLOOR_PX, useChartFont } from './chartParts';

let root: HTMLElement;
let shown = 0;
let watchers: Array<() => void> = [];

function Box({ width }: { width: number }) {
  const { ref, fs } = useChartFont(width);
  return h('div', { ref, 'data-fs': String(fs) });
}
const size = () => root.querySelector('div')!.getAttribute('data-fs');
const draw = (width: number) => {
  root = document.createElement('div');
  document.body.appendChild(root);
  render(h(Box, { width }), root);
};

beforeEach(() => {
  watchers = [];
  vi.stubGlobal('ResizeObserver', class {
    constructor(private cb: () => void) { watchers.push(cb); }
    observe() { this.cb(); }
    disconnect() {}
  });
  Object.defineProperty(HTMLElement.prototype, 'clientWidth', { configurable: true, get: () => shown });
});
afterEach(() => {
  render(null, root);
  root.remove();
  vi.unstubAllGlobals();
  Reflect.deleteProperty(HTMLElement.prototype, 'clientWidth');
});

describe('the size of a chart\'s words', () => {
  it('is the floor in the drawing\'s units when the drawing is shown at its own width', async () => {
    shown = 720;
    draw(720);
    await vi.waitFor(() => expect(size()).toBe(String(FLOOR_PX)));
  });

  it('grows when the drawing is shown smaller, so the words stay at the floor on screen', async () => {
    shown = 576;
    draw(720);
    // 14.5 / 0.8 = 18.125, rounded up to a tenth: 18.2 units are at least 14.5 px at 80%
    await vi.waitFor(() => expect(size()).toBe('18.2'));
    expect(18.2 * (576 / 720)).toBeGreaterThanOrEqual(FLOOR_PX);
  });

  it('shrinks when the drawing is shown larger, and follows the box when it is resized', async () => {
    shown = 160;
    draw(320);
    await vi.waitFor(() => expect(size()).toBe('29'));
    shown = 640;
    watchers.forEach((w) => w());
    await vi.waitFor(() => expect(size()).toBe('7.3'));
  });

  it('keeps the floor in the drawing\'s units where the box cannot be watched', async () => {
    vi.stubGlobal('ResizeObserver', undefined);
    shown = 100;
    draw(320);
    await new Promise((ok) => setTimeout(ok, 20));
    expect(size()).toBe(String(FLOOR_PX));
  });
});
