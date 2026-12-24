// Puts grounds, lines, buildings, and labels together into one picture. The same input always gives the same picture.

import { drawBuilding, roofOf, type Shape } from './building';
import { box, flat, type Part, type Point, path, project, SLAB, solid, type Tone } from './iso';
import { type Box, type Label, type LabelStyle, labelStyle, type Measure, placeLabels } from './labels';
import { DISTRICT, type Ground as GroundTone } from './palette';

export interface GroundItem {
  readonly id: string;
  readonly x: number;
  readonly y: number;
  readonly width: number;
  readonly depth: number;
  readonly tone?: GroundTone;
  /** The name on the ground, in one or two lines. */
  readonly name?: readonly string[];
  readonly text?: number;
  readonly opacity?: number;
}

export interface LineItem {
  readonly id: string;
  readonly points: readonly Point[];
  readonly colour: string;
  readonly width?: number;
  readonly opacity?: number;
  /** Dashes move along it. */
  readonly running?: boolean;
  /** They move from its end to its start, because a failure travels from what fails to whoever calls it. */
  readonly against?: boolean;
  /** When it lights up: after so many steps. */
  readonly step?: number | undefined;
  /** The buildings or districts at both ends. */
  readonly ends?: readonly [string, string];
  /** Both ends call each other, so it has no direction. */
  readonly both?: boolean;
}

export interface BuildingItem {
  readonly id: string;
  readonly shape: Shape;
  readonly x: number;
  readonly y: number;
  readonly size: number;
  readonly height: number;
  readonly tone: Tone;
  /** The icon for its type, as the `d` of a path. */
  readonly icon: string;
  /** When its colour changes from `was` to `tone`: after so many steps. */
  readonly step?: number | undefined;
  readonly was?: Tone | undefined;
  /** It hops once, after so many others. */
  readonly hop?: number | undefined;
}

/** A label on a roof. It moves out of the way of other labels. */
export interface RoofLabel {
  readonly building: string;
  readonly name: string;
  readonly short?: string | undefined;
  readonly place?: string | undefined;
  readonly count: string;
}

/** A label at a fixed place on the ground, such as the name of a district in the city. */
export interface GroundLabel {
  readonly id: string;
  readonly x: number;
  readonly y: number;
  readonly name: string;
  readonly count: string;
}

export interface SceneInput {
  readonly grounds: readonly GroundItem[];
  readonly lines: readonly LineItem[];
  readonly buildings: readonly BuildingItem[];
  readonly roofLabels?: readonly RoofLabel[];
  readonly groundLabels?: readonly GroundLabel[];
}

export interface Room {
  readonly width: number;
  readonly height: number;
  /** The largest scale. A map with two buildings must not fill the screen. */
  readonly most?: number;
  readonly least?: number;
}

export interface Scene {
  /** Pixels on the screen. */
  readonly width: number;
  readonly height: number;
  readonly viewBox: string;
  readonly zoom: number;
  readonly grounds: readonly {
    readonly id: string;
    readonly parts: readonly Part[];
    readonly opacity: number;
    /** The lines of the name, each with its own place. */
    readonly name: readonly { readonly line: string; readonly transform: string }[];
    readonly text: number;
  }[];
  readonly lines: readonly {
    readonly id: string;
    readonly d: string;
    readonly colour: string;
    readonly width: number;
    readonly opacity: number;
    readonly running: boolean;
    readonly against: boolean;
    readonly step: number | undefined;
    readonly ends: readonly [string, string] | undefined;
    readonly both: boolean;
  }[];
  readonly buildings: readonly {
    readonly id: string;
    readonly parts: readonly Part[];
    readonly icon: {
      readonly d: string;
      readonly transform: string;
      readonly ink: string;
      readonly was: string | undefined;
    } | null;
    readonly step: number | undefined;
    readonly hop: number | undefined;
  }[];
  readonly labels: readonly Label[];
  readonly style: LabelStyle;
  /** How long one step takes, in milliseconds. */
  readonly beat: number;
}

const PAD = 14;
/** One step is at most this long, and all of them together must not keep anyone waiting. */
const LONGEST_BEAT = 80;
const ALL_BEATS = 420;

/** The parts of a building, each with the colours it would have in another tone. */
const withPast = (item: BuildingItem, parts: readonly Part[]): readonly Part[] => {
  const { was, step, shape, x, y, size, height } = item;
  if (!was || step === undefined) return parts;
  const past = drawBuilding(shape, x, y, size, height, was).parts;
  return parts.map((part, i) => {
    const before = past[i];
    return before ? { ...part, was: { fill: before.fill, stroke: before.stroke ?? 'none' } } : part;
  });
};

interface Extent {
  left: number;
  right: number;
  top: number;
  bottom: number;
}

const extentOf = (input: SceneInput): Extent => {
  const all: Extent = { left: 1e9, right: -1e9, top: 1e9, bottom: -1e9 };
  const see = (p: Point) => {
    all.left = Math.min(all.left, p.x);
    all.right = Math.max(all.right, p.x);
    all.top = Math.min(all.top, p.y);
    all.bottom = Math.max(all.bottom, p.y);
  };
  for (const ground of input.grounds) {
    for (const corner of box(ground.x, ground.y, ground.width, ground.depth)) {
      see(project(corner.x, corner.y, SLAB));
      see(project(corner.x, corner.y, 0));
    }
  }
  for (const { x, y, size, height } of input.buildings) {
    see(project(x, y, SLAB + height));
    see(project(x + size, y, SLAB + height));
    see(project(x, y + size, SLAB + height));
  }
  for (const line of input.lines) for (const p of line.points) see(project(p.x, p.y, SLAB));
  return all.left > all.right ? { left: 0, right: 1, top: 0, bottom: 1 } : all;
};

/** Where the lines of a name start on the ground of a district. */
const nameAt = (ground: GroundItem): { line: string; x: number; y: number }[] => {
  const text = ground.text ?? 18;
  return (ground.name ?? []).map((line, i, all) => ({
    line,
    x: ground.x + 14,
    y: ground.y + ground.depth - 11 - (all.length - 1 - i) * text * 1.05,
  }));
};

/** The room that the names on the ground take on the screen, in pieces of about one letter, because they run aslant. */
const lettersOf = (input: SceneInput, zoom: number, measure: Measure): Box[] =>
  input.grounds.flatMap((ground) => {
    const text = ground.text ?? 18;
    return nameAt(ground).flatMap(({ line, x, y }) => {
      const width = measure(line, text, true);
      const pieces = Math.max(1, Math.round(width / text));
      return Array.from({ length: pieces }, (_, i) => {
        const start = x + (width * i) / pieces;
        const corners = box(start, y - text * 0.7, width / pieces, text * 0.7).map((one) =>
          project(one.x, one.y, SLAB),
        );
        const [left, top] = [Math.min(...corners.map((one) => one.x)), Math.min(...corners.map((one) => one.y))];
        const [right, bottom] = [Math.max(...corners.map((one) => one.x)), Math.max(...corners.map((one) => one.y))];
        return { x: left * zoom, y: top * zoom, width: (right - left) * zoom, height: (bottom - top) * zoom };
      });
    });
  });

export const compose = (input: SceneInput, room: Room, measure: Measure): Scene => {
  const extent = extentOf(input);
  const drawn = [...input.buildings]
    .sort((a, b) => a.x + a.y - b.x - b.y || (a.id < b.id ? -1 : 1))
    .map((item) => ({ item, building: drawBuilding(item.shape, item.x, item.y, item.size, item.height, item.tone) }));
  const roofs = new Map(
    drawn.map(({ item, building }) => [item.id, roofOf(item.x, item.y, item.size, building.top)] as const),
  );

  const labelsAt = (zoom: number) => {
    const style = labelStyle(zoom);
    // The picture may be wider than its ground, as long as it still fits into the room.
    const spare = Math.max(24, (room.width - (extent.right - extent.left) * zoom) / 2 - PAD);
    const bounds = { left: extent.left * zoom - spare, right: extent.right * zoom + spare };
    const onRoofs = (input.roofLabels ?? []).flatMap(({ building, ...words }) => {
      const roof = roofs.get(building);
      return roof ? [{ id: building, x: roof.x * zoom, y: roof.y * zoom, ...words }] : [];
    });
    const big: LabelStyle = {
      ...style,
      height: Math.round(style.font * 2.3),
      icon: style.font + 9,
      padding: 11,
      letters: 26,
    };
    const onGround = (input.groundLabels ?? []).map(({ id, x, y, name, count }) => {
      const at = project(x, y);
      // Below the front corner of a district there is always room, so these labels stay where they are.
      return { id, x: at.x * zoom, y: at.y * zoom + 8 + big.height + 8, name, count };
    });
    return {
      style: onRoofs.length > 0 ? style : big,
      labels: [
        ...placeLabels(onRoofs, style, measure, bounds, lettersOf(input, zoom, measure)),
        ...placeLabels(onGround, big, measure, bounds),
      ],
    };
  };

  const [most, least] = [room.most ?? 1.35, room.least ?? 0.34];
  // The widest a label reaches beyond the building it belongs to, on both sides together.
  const beside = (input.roofLabels ?? input.groundLabels ?? []).length > 0 ? 56 : 0;
  const wide = (room.width - 2 * PAD - beside) / (extent.right - extent.left);
  const high = (room.height - 2 * PAD) / (extent.bottom - extent.top);
  let zoom = Math.max(least, Math.min(most, wide, high));
  let result = labelsAt(zoom);
  const edges = () => ({
    left: Math.min(extent.left * zoom, ...result.labels.map((label) => label.x)) - PAD,
    right: Math.max(extent.right * zoom, ...result.labels.map((label) => label.x + label.width)) + PAD,
    top: Math.min(extent.top * zoom, ...result.labels.map((label) => label.y)) - PAD,
    bottom: Math.max(extent.bottom * zoom, ...result.labels.map((label) => label.y + label.height)) + PAD,
  });
  // Labels do not shrink with the map. When they reach out at the top or the bottom, a second try settles it.
  for (let round = 0; round < 3; round++) {
    const { top, bottom } = edges();
    const over = bottom - top - room.height;
    if (over <= 0 || zoom <= least) break;
    zoom = Math.max(least, zoom - over / (extent.bottom - extent.top) - 0.005);
    result = labelsAt(zoom);
  }
  const { left, right, top, bottom } = edges();

  return {
    width: Math.ceil(right - left),
    height: Math.ceil(bottom - top),
    viewBox: [left / zoom, top / zoom, (right - left) / zoom, (bottom - top) / zoom].map((n) => n.toFixed(2)).join(' '),
    zoom,
    grounds: input.grounds.map((ground) => ({
      id: ground.id,
      parts: solid(box(ground.x, ground.y, ground.width, ground.depth), 0, SLAB, ground.tone ?? DISTRICT),
      opacity: ground.opacity ?? 1,
      text: ground.text ?? 18,
      name: nameAt(ground).map(({ line, x, y }) => ({ line, transform: flat(x, y, SLAB) })),
    })),
    lines: input.lines.map((line) => ({
      id: line.id,
      d: path(line.points, SLAB),
      colour: line.colour,
      width: line.width ?? 7,
      opacity: line.opacity ?? 1,
      running: line.running ?? false,
      against: line.against ?? false,
      step: line.step,
      ends: line.ends,
      both: line.both ?? false,
    })),
    buildings: drawn.map(({ item, building }) => ({
      id: item.id,
      parts: withPast(item, building.parts),
      icon: building.icon ? { d: item.icon, transform: building.icon, ink: item.tone.ink, was: item.was?.ink } : null,
      step: item.step,
      hop: item.hop,
    })),
    beat: Math.min(LONGEST_BEAT, ALL_BEATS / Math.max(1, ...input.buildings.map((item) => item.step ?? 0))),
    labels: result.labels.map(({ roof, ...label }) => ({
      ...label,
      x: label.x - left,
      y: label.y - top,
      ...(roof ? { roof: { x: roof.x - left, y: roof.y - top } } : {}),
    })),
    style: result.style,
  };
};
