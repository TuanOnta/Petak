// The eight building shapes.

import { box, flat, type Part, path, project, ring, SLAB, solid, type Tone } from './iso';

export const SHAPES = ['net', 'gate', 'svc', 'work', 'db', 'cache', 'queue', 'vm'] as const;
export type Shape = (typeof SHAPES)[number];

export interface DrawnBuilding {
  readonly parts: readonly Part[];
  /** The highest point of the roof, above the ground. */
  readonly top: number;
  /** Where the icon lies on the roof. Some shapes have no flat roof, so they have none. */
  readonly icon: string | null;
}

/** One building. `x` and `y` are its back corner, and `size` is the length of a side. */
export const drawBuilding = (
  shape: Shape,
  x: number,
  y: number,
  size: number,
  height: number,
  tone: Tone,
): DrawnBuilding => {
  const cx = x + size / 2;
  const cy = y + size / 2;
  const dark = { top: tone.right, left: tone.right, right: tone.right };
  const parts: Part[] = [];
  let top = height;
  let roof = true;
  switch (shape) {
    case 'gate': {
      const inset = size * 0.14;
      parts.push(...solid(box(x, y, size, size), SLAB, height * 0.55, tone));
      parts.push(
        ...solid(
          box(x + inset, y + inset, size - 2 * inset, size - 2 * inset),
          SLAB + height * 0.55,
          height * 0.45,
          tone,
        ),
      );
      break;
    }
    case 'svc':
      parts.push(...solid(ring(cx, cy, size * 0.56, 6, Math.PI / 12), SLAB, height, tone));
      break;
    case 'work': {
      const side = size * 0.43;
      const far = size * 0.57;
      const towers = [
        [0, 0, 0.72],
        [far, 0, 1],
        [0, far, 0.86],
        [far, far, 0.6],
      ] as const;
      for (const [dx, dy, share] of towers)
        parts.push(...solid(box(x + dx, y + dy, side, side), SLAB, height * share, tone));
      roof = false;
      break;
    }
    case 'db':
    case 'cache': {
      const layers = 3;
      const each = height / layers;
      const round = shape === 'db';
      const wide = round ? ring(cx, cy, size * 0.52, 28) : box(x, y, size, size);
      const thin = round ? ring(cx, cy, size * 0.45, 28) : box(x + 5, y + 5, size - 10, size - 10);
      for (let i = 0; i < layers; i++) {
        if (i > 0) parts.push(...solid(thin, SLAB + i * each - 5, 5, dark));
        parts.push(...solid(wide, SLAB + i * each, each - 5, tone));
      }
      top = height - 5;
      break;
    }
    case 'queue':
      [0, 0.38, 0.76].forEach((share, i) => {
        parts.push(...solid(box(x + size * share, y, size * 0.24, size), SLAB, height * (1 - i * 0.12), tone));
      });
      roof = false;
      break;
    case 'net':
    case 'vm':
      parts.push(...solid(box(x, y, size, size), SLAB, height, tone));
      if (shape === 'vm') {
        for (let z = SLAB + 10; z < SLAB + height - 5; z += 11) {
          const front = path(
            [
              { x: x + 6, y: y + size },
              { x: x + size - 6, y: y + size },
            ],
            z,
          );
          const side = path(
            [
              { x: x + size, y: y + size - 6 },
              { x: x + size, y: y + 6 },
            ],
            z,
          );
          parts.push({ d: front + side, fill: 'none', stroke: tone.ink, width: 3 });
        }
      }
      break;
  }
  const scale = (size * 0.62) / 24;
  return {
    parts,
    top: SLAB + top,
    icon: roof ? `${flat(cx, cy, SLAB + top, scale)} translate(-12 -12)` : null,
  };
};

/** `24 + min(46, 3 × affected groups)`. A taller building holds up more. */
export const heightOf = (affectedGroups: number): number => 24 + Math.min(46, 3 * affectedGroups);

/** The middle of the roof in the picture. */
export const roofOf = (x: number, y: number, size: number, top: number) => project(x + size / 2, y + size / 2, top);
