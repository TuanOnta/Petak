import { describe, expect, it } from 'vitest';
import { placeOf } from './CityMap';

describe('the place of a district', () => {
  it('fills a square from the inside, so nothing ever moves', () => {
    const places = Array.from({ length: 25 }, (_, slot) => placeOf(slot));
    expect(new Set(places.map((place) => `${place.column} ${place.row}`)).size).toBe(25);
    for (const [size, side] of [
      [9, 3],
      [16, 4],
      [25, 5],
    ] as const) {
      expect(Math.max(...places.slice(0, size).flatMap((place) => [place.column, place.row]))).toBe(side - 1);
    }
    expect(placeOf(8)).toEqual({ column: 2, row: 2 });
  });
});
