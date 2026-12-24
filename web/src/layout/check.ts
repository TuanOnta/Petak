// Looks for everything that would make a map hard to read. Tests and the test page use it.

import type { Point } from '../city/iso';
import { type Layout, type LayoutInput, SIZE } from './types';

const between = (a: number, b: number, low: number, high: number) => Math.min(a, b) < high && Math.max(a, b) > low;

/** Whether a straight piece of a line touches the ground of a building. */
const touches = (a: Point, b: Point, corner: Point, slack = 1): boolean =>
  between(a.x, b.x, corner.x + slack, corner.x + SIZE - slack) &&
  between(a.y, b.y, corner.y + slack, corner.y + SIZE - slack);

/** What is wrong with this map, in words. An empty list means that it is fine. */
export const problems = (input: LayoutInput, layout: Layout): string[] => {
  const found: string[] = [];
  const home = new Map(input.buildings.map((building) => [building.id, building.district]));
  if (layout.places.size !== input.buildings.length) found.push('not every building has a place');
  const cells = new Set([...layout.cells.values()].map((cell) => `${cell.column} ${cell.row}`));
  if (cells.size !== layout.cells.size) found.push('two buildings share a cell');

  layout.grounds.forEach((a, i) => {
    for (const b of layout.grounds.slice(i + 1)) {
      const apart = a.x + a.width <= b.x || b.x + b.width <= a.x || a.y + a.depth <= b.y || b.y + b.depth <= a.y;
      if (!apart) found.push(`the districts ${a.id} and ${b.id} overlap`);
    }
  });
  for (const [id, corner] of layout.places) {
    for (const ground of layout.grounds) {
      const inside =
        corner.x >= ground.x &&
        corner.y >= ground.y &&
        corner.x + SIZE <= ground.x + ground.width &&
        corner.y + SIZE <= ground.y + ground.depth;
      if (inside !== (home.get(id) === ground.id)) found.push(`${id} stands in the wrong district`);
    }
  }

  // Which groups can reach each other: only a line inside such a loop may run backwards.
  const next = new Map<string, Set<string>>();
  for (const { from, to } of input.lines) next.set(from, (next.get(from) ?? new Set()).add(to));
  const reaches = (start: string, end: string) => {
    const seen = new Set([start]);
    const open = [start];
    for (let node = open.pop(); node !== undefined; node = open.pop()) {
      if (node === end) return true;
      for (const other of next.get(node) ?? []) {
        if (!seen.has(other)) {
          seen.add(other);
          open.push(other);
        }
      }
    }
    return false;
  };
  for (const { from, to } of input.lines) {
    const [a, b] = [layout.cells.get(from), layout.cells.get(to)];
    if (a && b && from !== to && a.column >= b.column && !reaches(to, from)) found.push(`${from} is not left of ${to}`);
  }

  for (const lane of layout.lanes) {
    lane.points.forEach((point, i) => {
      const before = lane.points[i - 1];
      if (!before) return;
      if (Math.abs(before.x - point.x) > 0.01 && Math.abs(before.y - point.y) > 0.01)
        found.push('a line is not straight');
      for (const [id, corner] of layout.places) {
        if (id !== lane.from && id !== lane.to && touches(before, point, corner)) {
          found.push(`the line from ${lane.from} to ${lane.to} crosses ${id}`);
        }
      }
    });
  }

  // Two lines on top of each other look like one. That is fine only when they start or end together.
  const pieces = layout.lanes.flatMap((lane) =>
    lane.points.slice(1).map((b, i) => ({ lane, a: lane.points[i] ?? b, b })),
  );
  pieces.forEach((one, i) => {
    for (const two of pieces.slice(i + 1)) {
      if (one.lane === two.lane) continue;
      const together = one.lane.from === two.lane.from || one.lane.to === two.lane.to;
      if (together && one.lane.lane === two.lane.lane) continue;
      const flat = one.a.y === one.b.y && two.a.y === two.b.y;
      const steep = one.a.x === one.b.x && two.a.x === two.b.x;
      const over = (p: 'x' | 'y', q: 'x' | 'y') =>
        Math.abs(one.a[p] - two.a[p]) < 5 &&
        between(one.a[q], one.b[q], Math.min(two.a[q], two.b[q]) + 1, Math.max(two.a[q], two.b[q]) - 1);
      if ((flat && over('y', 'x')) || (steep && over('x', 'y'))) {
        found.push(
          `the lines ${one.lane.from} to ${one.lane.to} and ${two.lane.from} to ${two.lane.to} lie on each other`,
        );
      }
    }
  });
  return [...new Set(found)];
};
