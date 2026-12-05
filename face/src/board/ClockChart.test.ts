import { describe, expect, it } from 'vitest';
import { demoClock } from '../data/clockSample';
import { FLOOR_PX } from './chartParts';
import { bandNames } from './ClockChart';

describe('the names of the bad stretches', () => {
  it('stay on one row when there is room, and a name that would reach the edge ends at its band', () => {
    const one = bandNames({ ...demoClock(4), bad: [{ from_h: 9, to_h: 12, label: 'morning' }] }, false);
    expect(one).toEqual([expect.objectContaining({ text: 'your morning', row: 0, right: false })]);
    const late = bandNames({ ...demoClock(4), bad: [{ from_h: 21, to_h: 23, label: 'evening' }] }, false);
    expect(late[0]).toMatchObject({ right: true, row: 0 });
  });

  it('follow the size of the words: names that share a row at the floor take two rows in larger words', () => {
    const far = { ...demoClock(4), bad: [{ from_h: 2, to_h: 4, label: 'morning' as const }, { from_h: 14, to_h: 16, label: 'afternoon' as const }] };
    expect(bandNames(far, false).map((n) => n.row)).toEqual([0, 0]);
    expect(bandNames(far, false, 40).map((n) => n.row)).toEqual([0, 1]);
  });

  // 6–8 h and 11–13 h start five hours (136 units on the wide drawing) apart. Iris draws "your morning" in capitals with letter
  // spacing, about 140 units wide against ink's 85: no formula of the letters tells them apart, so the width is what the page
  // measured on the drawn words (`useNameWidths`; e2e/tests/hours.spec.ts reads the real rows in both looks).
  it('follow the width the browser says the words have, not a formula of the letters', () => {
    const day = { ...demoClock(4), bad: [{ from_h: 6, to_h: 8, label: 'morning' as const }, { from_h: 11, to_h: 13, label: 'afternoon' as const }] };
    const ink: Record<string, number> = { 'your morning': 85, 'your afternoon': 100 };
    const iris: Record<string, number> = { 'your morning': 140, 'your afternoon': 160 };
    expect(bandNames(day, false, FLOOR_PX, (t) => ink[t]).map((n) => n.row)).toEqual([0, 0]);
    expect(bandNames(day, false, FLOOR_PX, (t) => iris[t]).map((n) => n.row)).toEqual([0, 1]);
  });

  it('take a wide guess for a name that has not been measured yet, never a tight one', () => {
    const day = { ...demoClock(4), bad: [{ from_h: 6, to_h: 8, label: 'morning' as const }, { from_h: 11, to_h: 13, label: 'afternoon' as const }] };
    expect(bandNames(day, false).map((n) => n.row)).toEqual([0, 1]);
  });

  it('put a name that would touch the one before it on the next row, on a phone', () => {
    const two = bandNames({ ...demoClock(4), bad: [{ from_h: 6, to_h: 8, label: 'morning' }, { from_h: 9, to_h: 11, label: 'afternoon' }] }, true);
    expect(two.map((n) => n.row)).toEqual([0, 1]);
  });
});
