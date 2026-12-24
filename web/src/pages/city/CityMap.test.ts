import { describe, expect, it } from 'vitest';
import { neighbours, placeOf } from './CityMap';

describe('the neighbours of a district', () => {
  it('counts a line in both directions twice', () => {
    const lines = [
      { from: 'shop', to: 'data', both: false },
      { from: 'tools', to: 'shop', both: true },
      { from: 'data', to: 'tools', both: false },
    ];
    expect(neighbours(lines, 'shop')).toEqual({ usedBy: ['tools'], needs: ['data', 'tools'] });
    expect(neighbours(lines, 'data')).toEqual({ usedBy: ['shop'], needs: ['tools'] });
  });
});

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
