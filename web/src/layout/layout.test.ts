import { describe, expect, it } from 'vitest';
import { problems } from './check';
import { layout } from './index';
import { crowded, messy } from './samples';
import type { LayoutInput } from './types';

describe('layout', () => {
  it.each(Array.from({ length: 48 }, (_, seed) => seed))('makes a readable map out of messy sample %i', (seed) => {
    const input = messy(seed);
    expect(problems(input, layout(input))).toEqual([]);
  });

  it('gives the same map for the same input, in any order', () => {
    const input = messy(5);
    const mixed: LayoutInput = {
      districts: [...input.districts].reverse(),
      buildings: [...input.buildings].reverse(),
      lines: [...input.lines].reverse(),
    };
    expect(layout(mixed).lanes).toEqual(layout(input).lanes);
    expect([...layout(mixed).places].sort()).toEqual([...layout(input).places].sort());
  });

  it('gives the same map for the same names, whatever their IDs are', () => {
    const input = messy(5);
    const named = (turn: (id: string) => string): LayoutInput => ({
      districts: input.districts.map(({ id, name }) => ({ id: turn(id), name })),
      buildings: input.buildings.map(({ id, district }) => ({ id: turn(id), district: turn(district), name: id })),
      lines: input.lines.map(({ from, to, lanes }) => ({ from: turn(from), to: turn(to), lanes })),
    });
    const backwards = (id: string) => [...id].reverse().join('');
    const [one, other] = [layout(named((id) => id)), layout(named(backwards))];
    for (const { id } of input.buildings) expect(other.places.get(backwards(id))).toEqual(one.places.get(id));
  });

  it('puts buildings without a line in the order of their names', () => {
    const names = ['g', 'b', 'e', 'a', 'f', 'd', 'c'];
    const input: LayoutInput = {
      districts: [{ id: 't', name: 'Team' }],
      buildings: names.map((name, i) => ({ id: `${i}`, district: 't', name })),
      lines: [{ from: '0', to: '1', lanes: [''] }],
    };
    const map = layout(input);
    expect(problems(input, map)).toEqual([]);
    const lonely = names
      .slice(2)
      .map((name, i) => ({ name, cell: map.cells.get(`${i + 2}`) ?? { row: 0, column: 0 } }));
    lonely.sort((a, b) => a.cell.row - b.cell.row || a.cell.column - b.cell.column);
    expect(lonely.map(({ name }) => name).join('')).toBe('acdef');
  });

  it('copes with nothing, with one building, and with a loop', () => {
    expect(layout({ districts: [], buildings: [], lines: [] }).places.size).toBe(0);
    const one = { districts: [{ id: 't', name: 'Team' }], buildings: [{ id: 'a', district: 't' }], lines: [] };
    expect(problems(one, layout(one))).toEqual([]);
    const loop: LayoutInput = {
      districts: [{ id: 't', name: 'Team' }],
      buildings: ['a', 'b', 'c'].map((id) => ({ id, district: 't' })),
      lines: [
        { from: 'a', to: 'b', lanes: [''] },
        { from: 'b', to: 'c', lanes: [''] },
        { from: 'c', to: 'a', lanes: [''] },
      ],
    };
    const map = layout(loop);
    expect(problems(loop, map)).toEqual([]);
    expect(
      loop.lines.filter((line) => (map.cells.get(line.from)?.column ?? 0) >= (map.cells.get(line.to)?.column ?? 0)),
    ).toHaveLength(1);
  });

  it('is ready soon, even for a map with 380 lines', () => {
    const input = crowded(1);
    layout(crowded(2));
    const start = performance.now();
    const map = layout(input);
    // It takes a third of a second. The limit leaves room for a slow computer, and still catches a slow search.
    expect(performance.now() - start).toBeLessThan(2_500);
    expect(problems(input, map)).toEqual([]);
  });

  it('copes with one group that everything calls', () => {
    const callers = Array.from({ length: 39 }, (_, i) => `caller-${String(i).padStart(2, '0')}`);
    const star: LayoutInput = {
      districts: [{ id: 't', name: 'Team' }],
      buildings: [...callers, 'hub'].map((id) => ({ id, district: 't' })),
      lines: callers.map((from) => ({ from, to: 'hub', lanes: [''] })),
    };
    const map = layout(star);
    expect(problems(star, map)).toEqual([]);
    expect(Math.max(...[...map.cells.values()].map((cell) => cell.row))).toBeLessThan(20);
  });
});
