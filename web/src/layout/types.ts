// What goes into the automatic layout, and what comes out.

import type { Point } from '../city/iso';

export interface InputBuilding {
  readonly id: string;
  readonly district: string;
  /** It decides the order, so that the same company gives the same map everywhere. IDs are different in every database. */
  readonly name?: string;
}

export interface InputLine {
  /** `from` needs `to`, so `from` stands on the left. */
  readonly from: string;
  readonly to: string;
  /** One entry for every coloured line. A line without a flow has the empty text. */
  readonly lanes: readonly string[];
}

export interface LayoutInput {
  readonly buildings: readonly InputBuilding[];
  readonly lines: readonly InputLine[];
  /** Districts in the order they should prefer, such as by name. */
  readonly districts: readonly { readonly id: string; readonly name: string }[];
}

export interface Cell {
  readonly column: number;
  readonly row: number;
}

export interface Ground {
  readonly id: string;
  readonly x: number;
  readonly y: number;
  readonly width: number;
  readonly depth: number;
  /** The size of the name on the ground, and the name in one or two lines. */
  readonly text: number;
  readonly name: readonly string[];
}

export interface Lane {
  readonly from: string;
  readonly to: string;
  readonly lane: string;
  readonly points: readonly Point[];
}

export interface Layout {
  /** The back corner of every building, in world units. */
  readonly places: ReadonlyMap<string, Point>;
  readonly cells: ReadonlyMap<string, Cell>;
  readonly grounds: readonly Ground[];
  readonly lanes: readonly Lane[];
}

/** The length of a side of a building. */
export const SIZE = 64;
