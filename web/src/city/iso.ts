// The isometric projection. World units go in, picture units come out.
// x runs down to the right, y runs down to the left, and z goes up.

export interface Point {
  readonly x: number;
  readonly y: number;
}

/** A filled shape in the picture. */
export interface Part {
  readonly d: string;
  readonly fill: string;
  readonly stroke?: string;
  readonly width?: number;
  /** The colours it had before the failure reached it. */
  readonly was?: { readonly fill: string; readonly stroke: string };
}

/** Colours of a solid: the top, the left side, the right side, and the ink on top. */
export interface Tone {
  readonly top: string;
  readonly left: string;
  readonly right: string;
  readonly ink: string;
}

const ACROSS = 0.866;
const DOWN = 0.5;

/** Districts are this high, and everything else stands on them. */
export const SLAB = 14;

export const project = (x: number, y: number, z = 0): Point => ({ x: (x - y) * ACROSS, y: (x + y) * DOWN - z });

const text = (p: Point): string => `${p.x.toFixed(1)} ${p.y.toFixed(1)}`;

export const path = (points: readonly Point[], z: number, close = false): string =>
  `M${points.map((p) => text(project(p.x, p.y, z))).join('L')}${close ? 'Z' : ''}`;

/** Places something flat on the ground or on a roof. The text or icon starts at the given point. */
export const flat = (x: number, y: number, z: number, scale = 1, sideways = 1): string => {
  const at = project(x, y, z);
  const a = ACROSS * scale;
  const b = DOWN * scale;
  return `matrix(${a} ${b} ${-a * sideways} ${b * sideways} ${at.x.toFixed(1)} ${at.y.toFixed(1)})`;
};

export const mix = (from: string, to: string, share: number): string => {
  const part = (colour: string, at: number) => Number.parseInt(colour.slice(at, at + 2), 16);
  const channel = (at: number) =>
    Math.round(part(from, at) * (1 - share) + part(to, at) * share)
      .toString(16)
      .padStart(2, '0');
  return `#${channel(1)}${channel(3)}${channel(5)}`;
};

export const box = (x: number, y: number, width: number, depth: number): Point[] => [
  { x, y },
  { x: x + width, y },
  { x: x + width, y: y + depth },
  { x, y: y + depth },
];

export const ring = (x: number, y: number, radius: number, corners: number, turn = 0): Point[] =>
  Array.from({ length: corners }, (_, i) => {
    const angle = turn + (i * 2 * Math.PI) / corners;
    return { x: x + radius * Math.cos(angle), y: y + radius * Math.sin(angle) };
  });

/** A solid with straight sides. Only the sides that face the viewer are drawn. */
export const solid = (outline: readonly Point[], z: number, height: number, tone: Omit<Tone, 'ink'>): Part[] => {
  const middle = {
    x: outline.reduce((sum, p) => sum + p.x, 0) / outline.length,
    y: outline.reduce((sum, p) => sum + p.y, 0) / outline.length,
  };
  const parts: Part[] = [];
  outline.forEach((a, i) => {
    const b = outline[(i + 1) % outline.length] ?? a;
    const nx = (a.x + b.x) / 2 - middle.x;
    const ny = (a.y + b.y) / 2 - middle.y;
    const length = Math.hypot(nx, ny);
    if ((nx + ny) / length <= 0.02) return;
    const share = Math.min(1, Math.max(0, (nx - ny) / length / 1.42 / 2 + 0.5));
    const fill = mix(tone.left, tone.right, share);
    const corners = [
      project(a.x, a.y, z + height),
      project(b.x, b.y, z + height),
      project(b.x, b.y, z),
      project(a.x, a.y, z),
    ];
    // A thin line in its own colour closes the gap that browsers leave between two sides.
    parts.push({ d: `M${corners.map(text).join('L')}Z`, fill, stroke: fill, width: 0.6 });
  });
  parts.push({ d: path(outline, z + height, true), fill: tone.top });
  return parts;
};
