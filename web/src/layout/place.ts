// Puts every building in a cell of a grid.
//
// Three rules always hold: who calls stands left of what it calls (except in a loop), every district is one
// rectangle, and no two districts overlap. Within these rules, a search with a fixed number of steps makes the
// map small and the lines short. It uses no real randomness, so the same input always gives the same map.

import { backwards } from './order';
import type { Cell, LayoutInput } from './types';

const COLUMN = 150;
const ROW = 125;
/** The name on the ground needs this much room below the last row of a district. */
const NAME = 45;

const WEIGHT = {
  size: 2.5,
  crowd: 0.07,
  ground: 48,
  down: 1.3,
  turn: 45,
  crossing: 70,
  blocked: 110,
  backwards: 260,
} as const;

export interface Placement {
  readonly cells: ReadonlyMap<string, Cell>;
  /** Which lines run backwards, in the order of the input. */
  readonly backwards: readonly boolean[];
}

/** Numbers that look random and are the same every time. */
const dice = (seed: number) => {
  let state = seed >>> 0;
  return () => {
    state = (state + 0x6d2b79f5) >>> 0;
    let mixed = Math.imul(state ^ (state >>> 15), 1 | state);
    mixed = (mixed + Math.imul(mixed ^ (mixed >>> 7), 61 | mixed)) ^ mixed;
    return ((mixed ^ (mixed >>> 14)) >>> 0) / 4294967296;
  };
};

/** The grid that buildings can stand on. It is far larger than any map gets, and starts left of and above zero. */
const GRID = { columns: 256, rows: 512, left: 96, top: 192 } as const;
const key = (column: number, row: number): number => (column + GRID.left) * GRID.rows + row + GRID.top;
const onGrid = (column: number, row: number): boolean =>
  column >= -GRID.left && column < GRID.columns - GRID.left && row >= -GRID.top && row < GRID.rows - GRID.top;

interface Move {
  readonly node: number;
  readonly column: number;
  readonly row: number;
}

class Search {
  readonly size: number;
  readonly from: number[];
  readonly to: number[];
  readonly back: boolean[];
  readonly home: Int32Array;
  readonly members: number[][];
  /** The edges at every building. */
  readonly edges: number[][];
  private readonly everyEdge: readonly number[];
  column: Int32Array;
  row: Int32Array;
  /** First column, last column, first row, and last row of every district. */
  readonly bounds: Int32Array;
  /** The building in every cell of the grid, plus one. Zero is a free cell. */
  private readonly grid = new Int32Array(GRID.columns * GRID.rows);
  /**
   * How every line runs: along its own row from its start to its turn, and then up or down between its low and its
   * high row. Columns count double, because a line turns half a column before its target.
   */
  private readonly near: Int32Array;
  private readonly far: Int32Array;
  private readonly turn: Int32Array;
  private readonly along: Int32Array;
  private readonly low: Int32Array;
  private readonly high: Int32Array;
  /** Marks what was seen in the current count, so that nothing has to be cleared. */
  private readonly seenNode: Int32Array;
  private readonly seenEdge: Int32Array;
  private readonly seenRow = new Int32Array(GRID.rows);
  private round = 0;
  /** The more buildings, the more it matters that the map stays small. */
  private readonly sizeWeight: number;
  private readonly random: () => number;

  constructor(input: LayoutInput, back: boolean[], from: number[], to: number[], seed: number) {
    this.size = input.buildings.length;
    this.random = dice(seed);
    this.sizeWeight = WEIGHT.size + WEIGHT.crowd * this.size;
    this.from = from;
    this.to = to;
    this.back = back;
    const districts = new Map<string, number>();
    for (const { id } of input.districts) districts.set(id, districts.size);
    for (const { district } of input.buildings) if (!districts.has(district)) districts.set(district, districts.size);
    this.home = Int32Array.from(input.buildings, (building) => districts.get(building.district) ?? 0);
    this.members = Array.from({ length: districts.size }, () => []);
    this.home.forEach((district, node) => {
      this.members[district]?.push(node);
    });
    this.everyEdge = from.map((_, i) => i);
    this.edges = Array.from({ length: this.size }, () => []);
    from.forEach((a, i) => {
      this.edges[a]?.push(i);
      this.edges[to[i] ?? a]?.push(i);
    });
    this.near = new Int32Array(from.length);
    this.far = new Int32Array(from.length);
    this.turn = new Int32Array(from.length);
    this.along = new Int32Array(from.length);
    this.low = new Int32Array(from.length);
    this.high = new Int32Array(from.length);
    this.seenNode = new Int32Array(this.size);
    this.seenEdge = new Int32Array(from.length);
    this.column = new Int32Array(this.size);
    this.row = new Int32Array(this.size);
    this.bounds = new Int32Array(districts.size * 4);
    this.start();
  }

  /** Everything as far left as it can be, and one district below the other. */
  private start() {
    for (let changed = true; changed; ) {
      changed = false;
      this.from.forEach((a, i) => {
        const b = this.to[i] ?? a;
        const least = (this.column[a] ?? 0) + 1;
        if (!this.back[i] && (this.column[b] ?? 0) < least) {
          this.column[b] = least;
          changed = true;
        }
      });
    }
    // A caller stands right next to what it calls. When many stand there already, it goes one column further out,
    // so a group with forty callers gets a square in front of it and not a queue.
    const order = Array.from(this.column.keys()).sort((a, b) => (this.column[b] ?? 0) - (this.column[a] ?? 0) || a - b);
    const standing = new Map<string, number>();
    for (const node of order) {
      const home = this.home[node] ?? 0;
      const most = Math.ceil(Math.sqrt(this.members[home]?.length ?? 1)) + 1;
      const targets = (this.edges[node] ?? []).filter((i) => this.from[i] === node && !this.back[i]);
      const left = targets.length > 0;
      let column = left
        ? Math.min(...targets.map((i) => this.column[this.to[i] ?? 0] ?? 0)) - 1
        : (this.column[node] ?? 0);
      const spot = () => `${home} ${column}`;
      while ((standing.get(spot()) ?? 0) >= most) column += left ? -1 : 1;
      standing.set(spot(), (standing.get(spot()) ?? 0) + 1);
      this.column[node] = column;
    }
    let top = 0;
    this.members.forEach((nodes, district) => {
      const used = new Map<number, number>();
      for (const node of nodes) {
        const column = this.column[node] ?? 0;
        const row = used.get(column) ?? 0;
        used.set(column, row + 1);
        this.row[node] = top + row;
        this.grid[key(column, top + row)] = node + 1;
      }
      top += Math.max(0, ...used.values());
      this.measure(district);
    });
    this.trace(this.everyEdge);
  }

  /** Notes how these lines run, after one of their ends has moved. */
  private trace(edges: readonly number[]) {
    for (const i of edges) {
      const a = this.from[i] ?? 0;
      const b = this.to[i] ?? 0;
      const start = 2 * (this.column[a] ?? 0);
      const turn = 2 * (this.column[b] ?? 0) - 1;
      const row = this.row[a] ?? 0;
      const end = this.row[b] ?? 0;
      this.near[i] = Math.min(start, turn);
      this.far[i] = Math.max(start, turn);
      this.turn[i] = turn;
      this.along[i] = row;
      this.low[i] = Math.min(row, end);
      this.high[i] = Math.max(row, end);
    }
  }

  private free(column: number, row: number): boolean {
    return this.grid[key(column, row)] === 0;
  }

  private measure(district: number) {
    let [left, right, first, last] = [1e6, -1e6, 1e6, -1e6];
    for (const node of this.members[district] ?? []) {
      const column = this.column[node] ?? 0;
      const row = this.row[node] ?? 0;
      left = Math.min(left, column);
      right = Math.max(right, column);
      first = Math.min(first, row);
      last = Math.max(last, row);
    }
    this.bounds.set([left, right, first, last], district * 4);
  }

  private bound(district: number, side: 0 | 1 | 2 | 3): number {
    return this.bounds[district * 4 + side] ?? 0;
  }

  private overlaps(district: number): boolean {
    for (let other = 0; other < this.members.length; other++) {
      if (other === district || this.members[other]?.length === 0) continue;
      const beside =
        this.bound(district, 1) < this.bound(other, 0) ||
        this.bound(other, 1) < this.bound(district, 0) ||
        this.bound(district, 3) < this.bound(other, 2) ||
        this.bound(other, 3) < this.bound(district, 2);
      if (!beside) return true;
    }
    return false;
  }

  /** Whether every caller of this building is on its left, and everything it calls on its right. */
  private ordered(node: number): boolean {
    for (const i of this.edges[node] ?? []) {
      if (!this.back[i] && (this.column[this.from[i] ?? 0] ?? 0) >= (this.column[this.to[i] ?? 0] ?? 0)) return false;
    }
    return true;
  }

  /** What the size of the map costs. A wide or deep map is shown smaller, and empty ground tells nothing. */
  private extent(): number {
    let [left, right, first, last] = [1e6, -1e6, 1e6, -1e6];
    const round = ++this.round;
    let ends = 0;
    let ground = 0;
    this.members.forEach((nodes, district) => {
      if (nodes.length === 0) return;
      left = Math.min(left, this.bound(district, 0));
      right = Math.max(right, this.bound(district, 1));
      first = Math.min(first, this.bound(district, 2));
      last = Math.max(last, this.bound(district, 3));
      const end = this.bound(district, 3) + GRID.top;
      if (this.seenRow[end] !== round) ends++;
      this.seenRow[end] = round;
      ground +=
        (this.bound(district, 1) - this.bound(district, 0) + 1) *
        (this.bound(district, 3) - this.bound(district, 2) + 1);
    });
    const size = (right - left + 1) * COLUMN + (last - first + 1) * ROW + ends * NAME;
    return size * this.sizeWeight + ground * WEIGHT.ground;
  }

  private length(i: number): number {
    const a = this.from[i] ?? 0;
    const b = this.to[i] ?? 0;
    const start = this.column[a] ?? 0;
    const end = this.column[b] ?? 0;
    const row = this.row[a] ?? 0;
    const down = Math.abs((this.row[b] ?? 0) - row);
    let cost = Math.abs(end - start) * COLUMN + down * ROW * WEIGHT.down + (down > 0 ? WEIGHT.turn : 0);
    if (end <= start) return cost + WEIGHT.backwards;
    // A building in the way means a detour.
    for (let column = start + 1; column < end; column++) {
      if (!this.free(column, row) && !this.free(column, this.row[b] ?? 0)) return cost + WEIGHT.blocked;
    }
    if (end > start + 1) cost += WEIGHT.turn;
    return cost;
  }

  /** How many other lines this line crosses. Lines with the same start or the same target never count. */
  private crossings(i: number, skipped: number): number {
    // Nearly all the time of a search is spent in this loop.
    const { from, to, seenEdge, near, far, turn, along, low, high } = this;
    const [myNear, myFar, myTurn] = [near[i] ?? 0, far[i] ?? 0, turn[i] ?? 0];
    const [myAlong, myLow, myHigh] = [along[i] ?? 0, low[i] ?? 0, high[i] ?? 0];
    let count = 0;
    for (let j = 0; j < turn.length; j++) {
      const itsTurn = turn[j] ?? 0;
      const itsLow = low[j] ?? 0;
      const itsHigh = high[j] ?? 0;
      const itsAlong = along[j] ?? 0;
      const met =
        (myAlong > itsLow && myAlong < itsHigh && itsTurn > myNear && itsTurn < myFar) ||
        (itsAlong > myLow && itsAlong < myHigh && myTurn > (near[j] ?? 0) && myTurn < (far[j] ?? 0)) ||
        (myTurn === itsTurn && myLow < itsHigh && itsLow < myHigh && myAlong > itsAlong !== myHigh > itsHigh);
      if (!met || (seenEdge[j] === skipped && j <= i)) continue;
      if (from[i] !== from[j] && to[i] !== to[j] && from[i] !== to[j] && to[i] !== from[j]) count++;
    }
    return count;
  }

  /** The cost of these edges, with every crossing they are part of. Stops counting when it is more than `most`. */
  private cost(edges: readonly number[], most = Number.POSITIVE_INFINITY): number {
    const round = ++this.round;
    let sum = 0;
    for (const i of edges) {
      this.seenEdge[i] = round;
      sum += this.length(i);
    }
    for (const i of edges) {
      if (sum > most) break;
      sum += this.crossings(i, round) * WEIGHT.crossing;
    }
    return sum;
  }

  total(): number {
    return this.extent() + this.cost(this.everyEdge);
  }

  /** Whether every new cell is on the grid, and free or left by one of the others. */
  private vacant(moves: readonly Move[]): boolean {
    const round = ++this.round;
    for (const { node } of moves) this.seenNode[node] = round;
    return moves.every(({ column, row }) => {
      if (!onGrid(column, row)) return false;
      const there = this.grid[key(column, row)] ?? 0;
      return there === 0 || this.seenNode[there - 1] === round;
    });
  }

  private put(moves: readonly Move[], districts: readonly number[]) {
    for (const { node } of moves) this.grid[key(this.column[node] ?? 0, this.row[node] ?? 0)] = 0;
    for (const { node, column, row } of moves) {
      this.column[node] = column;
      this.row[node] = row;
      this.grid[key(column, row)] = node + 1;
    }
    for (const district of districts) this.measure(district);
  }

  /** Moves some buildings, and keeps the move when it is allowed and good enough. */
  private attempt(moves: readonly Move[], heat: number): boolean {
    if (!this.vacant(moves)) return false;
    const old = moves.map(({ node }) => ({ node, column: this.column[node] ?? 0, row: this.row[node] ?? 0 }));
    const districts = [...new Set(moves.map(({ node }) => this.home[node] ?? 0))];
    this.put(moves, districts);
    const allowed =
      moves.every(({ node }) => this.ordered(node)) && !districts.some((district) => this.overlaps(district));
    this.put(old, districts);
    if (!allowed) return false;
    const edges = [...new Set(moves.flatMap(({ node }) => this.edges[node] ?? []))];
    // The hotter it is, the more a move may cost. The limit is known first, so a bad move is found out early.
    // Lines that pass by can also be blocked, but that is only noticed when they are looked at again.
    const most = this.extent() + this.cost(edges) - heat * Math.log(this.random());
    this.put(moves, districts);
    this.trace(edges);
    const extent = this.extent();
    if (extent + this.cost(edges, most - extent) <= most) return true;
    this.put(old, districts);
    this.trace(edges);
    return false;
  }

  private below(end: number): number {
    return Math.floor(this.random() * end);
  }

  private moveOne(heat: number): boolean {
    const node = this.below(this.size);
    const near = this.edges[node] ?? [];
    let column = (this.column[node] ?? 0) + this.below(5) - 2;
    let row = (this.row[node] ?? 0) + this.below(5) - 2;
    const pick = near[this.below(near.length)];
    if (pick === undefined || this.random() < 0.08) {
      // Anywhere in its district. A building without connections would never find a hole otherwise.
      const home = this.home[node] ?? 0;
      column = this.bound(home, 0) + this.below(this.bound(home, 1) - this.bound(home, 0) + 1);
      row = this.bound(home, 2) + this.below(this.bound(home, 3) - this.bound(home, 2) + 1);
    } else if (this.random() < 0.6) {
      // Next to something it is connected to, in the same row.
      const other = this.from[pick] === node ? (this.to[pick] ?? 0) : (this.from[pick] ?? 0);
      row = (this.row[other] ?? 0) + (this.random() < 0.7 ? 0 : this.below(3) - 1);
      column = (this.column[other] ?? 0) + (this.from[pick] === node ? -1 : 1);
    }
    if (!onGrid(column, row)) return false;
    const there = (this.grid[key(column, row)] ?? 0) - 1;
    if (there === node) return false;
    const move = { node, column, row };
    if (there < 0) return this.attempt([move], heat);
    if (this.home[there] !== this.home[node]) return false;
    return this.attempt([move, { node: there, column: this.column[node] ?? 0, row: this.row[node] ?? 0 }], heat);
  }

  private shift(district: number, columns: number, rows: number): Move[] {
    return (this.members[district] ?? []).map((node) => ({
      node,
      column: (this.column[node] ?? 0) + columns,
      row: (this.row[node] ?? 0) + rows,
    }));
  }

  private moveDistrict(heat: number): boolean {
    const district = this.below(this.members.length);
    if (this.random() < 0.75) return this.attempt(this.shift(district, this.below(3) - 1, this.below(7) - 3), heat);
    // Two districts change places from top to bottom.
    const other = this.below(this.members.length);
    if (other === district) return false;
    const [one, two] = this.bound(district, 2) < this.bound(other, 2) ? [district, other] : [other, district];
    const down = this.bound(two, 3) - this.bound(one, 3);
    const up = this.bound(one, 2) - this.bound(two, 2);
    return this.attempt([...this.shift(one, 0, down), ...this.shift(two, 0, up)], heat);
  }

  run(steps: number) {
    let best = this.total();
    let now = { column: this.column.slice(), row: this.row.slice() };
    const districts = this.members.length > 1;
    for (let step = 0; step < steps; step++) {
      const heat = 420 * (1 - step / steps) ** 2 + 1;
      const kept = districts && this.random() > 0.72 ? this.moveDistrict(heat) : this.moveOne(heat);
      if (!kept || step % 4 !== 0) continue;
      const total = this.total();
      if (total < best) {
        best = total;
        now = { column: this.column.slice(), row: this.row.slice() };
      }
    }
    if (this.total() > best) {
      this.column = now.column;
      this.row = now.row;
    }
    return best;
  }
}

/**
 * How many moves a search tries. Every try compares the lines of a building with all other lines, so with very many
 * lines it tries fewer. Without this, the densest maps would take more than a second.
 */
const triesFor = (buildings: number, lines: number): number => {
  const work = lines ** 2 / Math.max(1, buildings);
  return Math.min(16_000, 400 * buildings + 1_500, Math.max(2_500, Math.round(9_600_000 / (work + 1))));
};

/** Leaves out columns and rows with nothing in them, and starts at zero. */
const tight = (values: Int32Array): number[] => {
  const used = [...new Set(values)].sort((a, b) => a - b);
  const place = new Map(used.map((value, i) => [value, i]));
  return Array.from(values, (value) => place.get(value) ?? 0);
};

/** Buildings without a line can stand anywhere. So that people find them, they stand in the order of their names. */
const sortLonely = (input: LayoutInput, lines: readonly number[], columns: number[], rows: number[]) => {
  const connected = new Set(lines);
  const homes = new Map<string, number[]>();
  input.buildings.forEach(({ district }, node) => {
    if (connected.has(node)) return;
    const others = homes.get(district);
    if (others) others.push(node);
    else homes.set(district, [node]);
  });
  for (const lonely of homes.values()) {
    const cells = lonely.map((node) => ({ column: columns[node] ?? 0, row: rows[node] ?? 0 }));
    cells.sort((a, b) => a.row - b.row || a.column - b.column);
    lonely.forEach((node, i) => {
      columns[node] = cells[i]?.column ?? 0;
      rows[node] = cells[i]?.row ?? 0;
    });
  }
};

export const place = (input: LayoutInput): Placement => {
  const index = new Map(input.buildings.map((building, i) => [building.id, i]));
  const known = input.lines.map((line) => [index.get(line.from), index.get(line.to)] as const);
  const from: number[] = [];
  const to: number[] = [];
  const at: number[] = [];
  const pairs = new Map<string, number>();
  known.forEach(([a, b], i) => {
    if (a === undefined || b === undefined || a === b) {
      at[i] = -1;
      return;
    }
    const pair = `${a} ${b}`;
    let place = pairs.get(pair);
    if (place === undefined) {
      place = from.push(a) - 1;
      to.push(b);
      pairs.set(pair, place);
    }
    at[i] = place;
  });
  const back = backwards(input.buildings.length, from, to);
  const steps = triesFor(input.buildings.length, from.length);
  let best: { cost: number; search: Search } | undefined;
  for (const seed of [11, 29, 47]) {
    const search = new Search(input, back, from, to, seed);
    const cost = input.buildings.length > 1 ? search.run(steps) : 0;
    if (!best || cost < best.cost) best = { cost, search };
  }
  const columns = tight(best?.search.column ?? new Int32Array());
  const rows = tight(best?.search.row ?? new Int32Array());
  sortLonely(input, [...from, ...to], columns, rows);
  return {
    cells: new Map(input.buildings.map((building, i) => [building.id, { column: columns[i] ?? 0, row: rows[i] ?? 0 }])),
    backwards: at.map((i) => i >= 0 && back[i] === true),
  };
};
