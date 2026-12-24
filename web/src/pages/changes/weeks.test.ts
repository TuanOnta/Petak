import { describe, expect, it } from 'vitest';
import { dayOf, daysUntil, HIGHEST, heightsOf, startOf } from './weeks';

describe('five weeks of changes', () => {
  it('ends today, and starts on a Monday', () => {
    // A Friday.
    const days = daysUntil(new Date(2026, 11, 25, 4, 30), new Map([['2026-12-24', 3]]));
    expect(days).toHaveLength(33);
    expect(days[0]).toEqual({ day: '2026-11-23', changes: 0, column: 0, row: 0 });
    expect(days.at(-2)).toEqual({ day: '2026-12-24', changes: 3, column: 3, row: 4 });
    expect(days.at(-1)?.day).toBe('2026-12-25');
    expect(daysUntil(new Date(2026, 11, 27), new Map())).toHaveLength(35);
    expect(daysUntil(new Date(2026, 11, 28), new Map())).toHaveLength(29);
  });

  it('knows when a day starts and ends', () => {
    expect(startOf('2026-12-24')).toEqual(new Date(2026, 11, 24));
    expect(startOf('2026-12-31', 1)).toEqual(new Date(2027, 0, 1));
    expect(dayOf(new Date(2026, 0, 5, 23, 59))).toBe('2026-01-05');
    for (const wrong of ['', 'today', '2026-13-01', '2026-02-30']) expect(startOf(wrong)).toBeUndefined();
  });

  it('gives quiet days low towers, however quiet all of them are', () => {
    const day = (changes: number) => ({ day: `${changes}`, changes, column: 0, row: 0 });
    const [none, one, two, most] = heightsOf([day(0), day(1), day(2), day(400)]);
    expect(none).toBe(0);
    expect(one).toBeLessThan(two ?? 0);
    expect(most).toBe(HIGHEST);
    expect(heightsOf([day(1)])[0]).toBeLessThan(HIGHEST / 2);
  });
});
