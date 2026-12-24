// Draws the lines through the streets between the buildings.
//
// A line leaves a building on its right and arrives on its left. In between it only uses the space between two
// columns, the space between two rows, or cells with nothing in them. So it can never cross a building.

import type { Point } from '../city/iso';
import { type Cell, type Ground, type Lane, type Layout, type LayoutInput, SIZE } from './types';

/** The space between two buildings, at least. */
const BESIDE = 86;
const BELOW = 61;
/** The space between two lines that run next to each other. */
const APART = 10;
const EDGE = 14;
/** How far the ground of a district reaches beyond its buildings. */
const MARGIN = 20;
const BETWEEN = 26;

/** A piece of line that runs up and down between two columns, or left and right between two rows. */
interface Net {
  low: number;
  high: number;
  /** Where lines arrive from the left (or from behind) and from the right (or from the front). */
  readonly before: Set<number>;
  readonly after: Set<number>;
  track: number;
}

class Bundle {
  readonly nets = new Map<string, Net>();
  tracks = 0;

  join(name: string, before: number, after: number) {
    const net = this.nets.get(name);
    if (net) {
      net.low = Math.min(net.low, before, after);
      net.high = Math.max(net.high, before, after);
      net.before.add(before);
      net.after.add(after);
    } else {
      const [low, high] = [Math.min(before, after), Math.max(before, after)];
      this.nets.set(name, { low, high, before: new Set([before]), after: new Set([after]), track: 0 });
    }
  }

  /** Gives every net a track, so that no two of them lie on each other and few of them cross. */
  arrange() {
    const nets = [...this.nets.values()];
    const inside = (at: Set<number>, net: Net) => [...at].filter((place) => place > net.low && place < net.high).length;
    // How often two nets cross when `one` runs in front of `two`.
    const crossings = (one: Net, two: Net) => inside(two.before, one) + inside(one.after, two);
    nets.sort((a, b) => a.low + a.high - (b.low + b.high));
    for (let round = 0, better = true; better && round < 12; round++) {
      better = false;
      for (let i = 0; i + 1 < nets.length; i++) {
        const [one, two] = [nets[i], nets[i + 1]];
        if (one && two && crossings(two, one) < crossings(one, two)) {
          nets[i] = two;
          nets[i + 1] = one;
          better = true;
        }
      }
    }
    nets.forEach((net, i) => {
      const before = nets.slice(0, i).filter((other) => other.low <= net.high && net.low <= other.high);
      net.track = Math.max(-1, ...before.map((other) => other.track)) + 1;
      this.tracks = Math.max(this.tracks, net.track + 1);
    });
  }

  track(name: string): number {
    return this.nets.get(name)?.track ?? 0;
  }
}

type Shape =
  | { readonly kind: 'straight' }
  /** Along the own row, and then down right before the target. */
  | { readonly kind: 'late' }
  /** Down right after the start, and then along the row of the target. */
  | { readonly kind: 'early' }
  /** Through the street below this row. */
  | { readonly kind: 'street'; readonly street: number };

// Rows and streets, and columns and channels, on one scale: row 0 is 1, the street below it is 2.
const line = (index: number) => 2 * index + 1;
const gap = (index: number) => 2 * index + 2;

/** Writes a name in one line, or in two when that makes it much larger. A name that still does not fit is cut. */
const write = (name: string, room: number, largest: number, smallest: number, nameWidth: (name: string) => number) => {
  const size = (lines: readonly string[]) => Math.min(largest, room / Math.max(...lines.map(nameWidth)));
  const words = name.split(' ');
  const options = [
    [name],
    ...words.slice(1).map((_, i) => [words.slice(0, i + 1).join(' '), words.slice(i + 1).join(' ')]),
  ];
  const one = size(options[0] ?? [name]);
  const best = options.reduce((a, b) => (size(b) > size(a) ? b : a));
  const lines = one >= largest * 0.7 ? [name] : best;
  const text = Math.max(size(lines), Math.min(smallest, largest));
  const cut = lines.map((line) => {
    const letters = [...line];
    while (letters.length > 2 && nameWidth(letters.join('')) * text > room + 6) letters.pop();
    return letters.length < [...line].length ? `${letters.slice(0, -1).join('').trimEnd()}…` : line;
  });
  return { text, lines: cut };
};

const nameDepth = (area: { text: number; lines: readonly string[] }): number =>
  area.text * (1.05 * area.lines.length - 0.05) + 16;

export const route = (
  input: LayoutInput,
  cells: ReadonlyMap<string, Cell>,
  backwards: readonly boolean[],
  nameWidth: (name: string) => number,
  smallest: number,
): Layout => {
  const at = (id: string): Cell => cells.get(id) ?? { column: 0, row: 0 };
  const columns = Math.max(0, ...[...cells.values()].map((cell) => cell.column + 1));
  const rows = Math.max(0, ...[...cells.values()].map((cell) => cell.row + 1));
  const taken = new Set([...cells.values()].map((cell) => `${cell.column} ${cell.row}`));
  const free = (row: number, after: number, before: number) => {
    for (let column = after + 1; column < before; column++) if (taken.has(`${column} ${row}`)) return false;
    return true;
  };

  const lines = input.lines
    .map((one, i) => ({ ...one, a: at(one.from), b: at(one.to), back: backwards[i] === true }))
    .filter((one) => one.from !== one.to && cells.has(one.from) && cells.has(one.to));
  const calls = new Map<string, number>();
  for (const { from } of lines) calls.set(from, (calls.get(from) ?? 0) + 1);

  const used = new Map<number, number>();
  const shapes = lines.map(({ from, a, b, back }): Shape => {
    const ahead = !back && b.column > a.column;
    if (ahead && a.row === b.row && free(a.row, a.column, b.column)) return { kind: 'straight' };
    const early = ahead && free(b.row, a.column, b.column);
    const late = ahead && free(a.row, a.column, b.column);
    // Lines of the same group stay together for as long as possible.
    if (early && (!late || (calls.get(from) ?? 0) > 1 || b.column === a.column + 1)) return { kind: 'early' };
    if (late) return { kind: 'late' };
    let best = { street: a.row, cost: Number.POSITIVE_INFINITY };
    for (let street = -1; street < rows; street++) {
      const way = Math.abs(gap(street) - line(a.row)) + Math.abs(gap(street) - line(b.row));
      const cost = way * 10 + (used.get(street) ?? 0) * 4;
      if (cost < best.cost) best = { street, cost };
    }
    used.set(best.street, (used.get(best.street) ?? 0) + 1);
    return { kind: 'street', street: best.street };
  });

  const channels = Array.from({ length: columns + 1 }, () => new Bundle());
  const streets = Array.from({ length: rows + 1 }, () => new Bundle());
  // Place 0 is what lies before the first column or row.
  const channel = (index: number) => channels[index + 1] ?? new Bundle();
  const street = (index: number) => streets[index + 1] ?? new Bundle();
  lines.forEach(({ from, to, a, b, lanes }, i) => {
    const shape = shapes[i];
    for (const lane of lanes) {
      const out = `out ${from} ${lane}`;
      const inn = `in ${to} ${lane}`;
      if (shape?.kind === 'early') channel(a.column).join(out, line(a.row), line(b.row));
      if (shape?.kind === 'late') channel(b.column - 1).join(inn, line(a.row), line(b.row));
      if (shape?.kind === 'street') {
        channel(a.column).join(out, line(a.row), gap(shape.street));
        street(shape.street).join(out, gap(a.column), gap(b.column - 1));
        channel(b.column - 1).join(inn, gap(shape.street), line(b.row));
      }
    }
  });
  for (const bundle of [...channels, ...streets]) bundle.arrange();

  // The columns move apart when many lines run between them.
  const wide = (bundle: Bundle) => (bundle.tracks > 0 ? 2 * EDGE + (bundle.tracks - 1) * APART : 0);
  const x: number[] = [];
  let next = wide(channel(-1));
  for (let column = 0; column < columns; column++) {
    x.push(next);
    next += SIZE + Math.max(BESIDE, wide(channel(column)));
  }

  const areas = input.districts
    .map(({ id, name }) => {
      const own = input.buildings.filter((building) => building.district === id).map((building) => at(building.id));
      const [left, right] = [Math.min(...own.map((c) => c.column)), Math.max(...own.map((c) => c.column))];
      const [first, last] = [Math.min(...own.map((c) => c.row)), Math.max(...own.map((c) => c.row))];
      const width = (x[right] ?? 0) - (x[left] ?? 0) + SIZE + 2 * MARGIN;
      const written = write(name, width - 24, last > first ? 36 : Math.max(18, smallest), smallest, nameWidth);
      return { id, left, right, first, last, width, ...written, empty: own.length === 0 };
    })
    .filter((area) => !area.empty);

  const passing = (index: number) => {
    const { tracks } = street(index);
    return tracks > 0 ? EDGE + (tracks - 1) * APART + 8 : 0;
  };
  const y: number[] = [];
  next = passing(-1) > 0 ? passing(-1) + MARGIN : 0;
  for (let row = 0; row < rows; row++) {
    y.push(next);
    const names = areas.filter((area) => area.last === row).map(nameDepth);
    const needed = names.length > 0 ? passing(row) + Math.max(...names) + BETWEEN + MARGIN : passing(row) + MARGIN;
    next += SIZE + Math.max(BELOW, needed);
  }

  const grounds = areas.map((area): Ground => {
    const top = (y[area.first] ?? 0) - MARGIN;
    const depth = (y[area.last] ?? 0) + SIZE + passing(area.last) + nameDepth(area) - top;
    return {
      id: area.id,
      x: (x[area.left] ?? 0) - MARGIN,
      y: top,
      width: area.width,
      depth,
      text: area.text,
      name: area.lines,
    };
  });

  const trackX = (index: number, name: string) => {
    const bundle = channel(index);
    const start = index < 0 ? 0 : (x[index] ?? 0) + SIZE;
    const room = index < 0 ? wide(bundle) : Math.max(BESIDE, wide(bundle));
    return start + (room - (bundle.tracks - 1) * APART) / 2 + bundle.track(name) * APART;
  };
  const trackY = (index: number, name: string) => {
    const offset = street(index).track(name) * APART;
    return index < 0 ? EDGE + offset : (y[index] ?? 0) + SIZE + EDGE + offset;
  };

  // Lines of different flows leave and arrive next to each other. They leave behind the middle of the building and
  // arrive in front of it, so a line that leaves never lies on one that arrives.
  const sides = new Map<string, string[]>();
  for (const { from, to, lanes } of lines) {
    for (const lane of lanes) {
      for (const side of [`out ${from}`, `in ${to}`]) {
        const known = sides.get(side) ?? [];
        if (!known.includes(lane)) known.push(lane);
        sides.set(side, known);
      }
    }
  }
  for (const known of sides.values()) known.sort();
  const doorY = (side: 'out' | 'in', id: string, lane: string) => {
    const known = sides.get(`${side} ${id}`) ?? [];
    const step = Math.min(9, 24 / Math.max(1, known.length - 1));
    const offset = 4 + Math.max(0, known.indexOf(lane)) * step;
    return (y[at(id).row] ?? 0) + SIZE / 2 + (side === 'out' ? -offset : offset);
  };

  const drawn: Lane[] = [];
  lines.forEach(({ from, to, a, b, lanes }, i) => {
    const shape = shapes[i];
    for (const lane of lanes) {
      const out = `out ${from} ${lane}`;
      const inn = `in ${to} ${lane}`;
      const start = { x: (x[a.column] ?? 0) + SIZE - 10, y: doorY('out', from, lane) };
      const end = { x: (x[b.column] ?? 0) + 10, y: doorY('in', to, lane) };
      const points: Point[] = [start];
      const via = (at: number) => points.push({ x: at, y: points[points.length - 1]?.y ?? 0 }, { x: at, y: end.y });
      switch (shape?.kind) {
        case 'early':
          via(trackX(a.column, out));
          break;
        case 'late':
          via(trackX(b.column - 1, inn));
          break;
        case 'street': {
          const across = trackY(shape.street, out);
          const [left, right] = [trackX(a.column, out), trackX(b.column - 1, inn)];
          points.push({ x: left, y: start.y }, { x: left, y: across }, { x: right, y: across }, { x: right, y: end.y });
          break;
        }
        default:
          end.y = start.y;
      }
      points.push(end);
      drawn.push({ from, to, lane, points });
    }
  });

  return {
    cells,
    places: new Map([...cells].map(([id, cell]) => [id, { x: x[cell.column] ?? 0, y: y[cell.row] ?? 0 }])),
    grounds,
    lanes: drawn,
  };
};
