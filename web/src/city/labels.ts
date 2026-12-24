// Finds a place for every label, so that no label covers another one.
//
// All sizes are pixels on the screen. The places do not depend on what is selected, so selecting never moves a label.

export interface LabelInput {
  readonly id: string;
  /** The middle of the roof. */
  readonly x: number;
  readonly y: number;
  readonly name: string;
  /** The same name in fewer letters. Without it, a name that is too long loses its middle. */
  readonly short?: string | undefined;
  /** Where it is, when another one on the map has the same name. Such a label always says it. */
  readonly place?: string | undefined;
  readonly count: string;
}

export interface Label {
  readonly id: string;
  /** The left upper corner. */
  readonly x: number;
  readonly y: number;
  readonly width: number;
  readonly height: number;
  /** The name, shortened in the middle when there is no room for all of it. */
  readonly name: string;
  readonly place: string;
  readonly count: string;
  /** The middle of the roof, when there was no room for the label near it. A thin line leads there. */
  readonly roof?: { readonly x: number; readonly y: number };
}

export interface LabelStyle {
  readonly font: number;
  readonly height: number;
  readonly padding: number;
  /** The width of the icon and the gap after it. Zero without an icon. */
  readonly icon: number;
  readonly gap: number;
  /** The most letters of a name. */
  readonly letters: number;
  /** Combined buildings always use their short name, so that they all look the same. */
  readonly brief: boolean;
}

/** How wide a text is, in pixels. */
export type Measure = (text: string, size: number, bold: boolean) => number;

const APART = 3;
/** A name never gets shorter than this many letters, so "worker-001" is always complete. */
const SHORTEST = 12;
/** The most letters of a place. It stands next to a name, so there is less room for it. */
const PLACE = 16;
/** Where a label can go: so many times its height above its place, and so many times its width beside it. */
const FARTHEST = 30;
const UP = [0, 0.4, -0.4, 0.8, 1.2, -0.8, 1.7, 2.3, 3, 4, 5.5, 7, 9, 12, 16, 22, FARTHEST];
const ASIDE = [0, -0.2, 0.2, -0.42, 0.42];
/** So many times its height above the usual place, a label looks as if it belonged to another building. */
const AWAY = 1.2;

export const labelStyle = (zoom: number): LabelStyle => {
  const font = Math.max(12, Math.min(16, 14 * zoom));
  // On a small map, the shape and the icon on the roof already say what it is.
  const small = zoom < 0.74;
  return {
    font,
    height: Math.round(font * (small ? 1.75 : 2.2)),
    padding: small ? 8 : 10,
    icon: small ? 0 : font + 9,
    gap: 6,
    letters: small ? 22 : 30,
    brief: small,
  };
};

/** Keeps the start and the end of a name, because the end is often what tells two names apart. */
export const shorten = (name: string, letters: number): string => {
  const all = [...name];
  if (all.length <= letters) return name;
  const end = Math.floor((letters - 1) * 0.4);
  return `${all.slice(0, letters - 1 - end).join('')}…${end > 0 ? all.slice(-end).join('') : ''}`;
};

/** A name in shorter and shorter forms, with what each one loses. */
const cuts = (name: string, most: number): { name: string; lost: number }[] => {
  const first = Math.min([...name].length, most);
  // Losing two or three letters makes a name worse and hardly any shorter.
  const shares = first > SHORTEST + 3 ? [1, 0.8, 0.64, 0.5, 0.38] : [1];
  const letters = shares.map((share) => Math.max(Math.min(first, SHORTEST), Math.ceil(first * share)));
  return [...new Set(letters)].map((some) => ({ name: shorten(name, some), lost: (first - some) * 2.4 }));
};

export interface Box {
  readonly x: number;
  readonly y: number;
  readonly width: number;
  readonly height: number;
}

const overlap = (a: Box, b: Box, apart: number): boolean =>
  a.x < b.x + b.width + apart &&
  b.x < a.x + a.width + apart &&
  a.y < b.y + b.height + apart &&
  b.y < a.y + a.height + apart;

/** Labels stay between these two edges of the picture. */
export interface Bounds {
  readonly left: number;
  readonly right: number;
}

export const placeLabels = (
  inputs: readonly LabelInput[],
  style: LabelStyle,
  measure: Measure,
  bounds: Bounds = { left: Number.NEGATIVE_INFINITY, right: Number.POSITIVE_INFINITY },
  /** Letters on the ground. A label covers them only when every other place is worse. */
  ground: readonly Box[] = [],
): Label[] => {
  const widthOf = (name: string, ...more: string[]) =>
    Math.ceil(
      2 * style.padding +
        style.icon +
        measure(name, style.font, true) +
        more.reduce((sum, text) => sum + (text ? style.gap + measure(text, style.font, false) : 0), 0) +
        2,
    );
  const roofs = inputs.map((input) => ({ id: input.id, x: input.x - 9, y: input.y - 6, width: 18, height: 12 }));

  /** The same label in shorter and shorter forms, with what each one loses. */
  const forms = new Map(
    inputs.map((input) => {
      // Beyond this many letters, a name costs more room than it is worth. The full one is one click or one Tab away.
      const names =
        input.short === undefined
          ? cuts(input.name, style.letters)
          : [
              ...(!style.brief && [...input.name].length <= style.letters ? [{ name: input.name, lost: 0 }] : []),
              ...cuts(input.short, style.letters).map(({ name, lost }) => ({ name, lost: lost + 5 })),
            ];
      const place = shorten(input.place ?? '', PLACE);
      const all = names.flatMap(({ name, lost }) => {
        const plain = { name, place, count: input.count, width: widthOf(name, place, input.count), lost };
        return input.count ? [plain, { ...plain, count: '', width: widthOf(name, place), lost: lost + 9 }] : [plain];
      });
      return [input.id, all.sort((a, b) => a.lost - b.lost)] as const;
    }),
  );

  const boxAt = (input: LabelInput, width: number, up: number, aside: number): Box => {
    const x = Math.round(input.x - width / 2 + aside * width);
    return {
      x: Math.max(bounds.left, Math.min(bounds.right - width, x)),
      y: Math.round(input.y - style.height - 8 - up * style.height),
      width,
      height: style.height,
    };
  };

  const stem = ({ x, y }: LabelInput, up: number) => (up >= AWAY ? { roof: { x, y } } : {});

  const attempt = (order: readonly LabelInput[]) => {
    const done = new Map<string, Label & { cost: number }>();
    const placed: Box[] = [];
    let total = 0;
    for (const input of order) {
      let best: (Label & { cost: number }) | undefined;
      for (const { name, place, count, width, lost } of forms.get(input.id) ?? []) {
        if (best && lost >= best.cost) break;
        for (const up of UP) {
          const away = lost + Math.abs(up) * 17 + (up < 0 ? 4 : 0);
          if (best && away >= best.cost) continue;
          for (const aside of ASIDE) {
            const cost = away + Math.abs(aside) * 22;
            if (best && cost >= best.cost) continue;
            const box = boxAt(input, width, up, aside);
            if (placed.some((other) => overlap(box, other, APART))) continue;
            let hidden = 0;
            for (const roof of roofs) if (roof.id !== input.id && overlap(box, roof, 0)) hidden += 8;
            for (const letters of ground) if (overlap(box, letters, 0)) hidden += 5;
            if (best && cost + hidden >= best.cost) continue;
            best = { ...box, ...stem(input, up), id: input.id, name, place, count, cost: cost + hidden };
          }
        }
      }
      // In a very tight crowd no place is left nearby. Further up there always is one.
      const last = forms.get(input.id)?.at(-1);
      for (let up = FARTHEST; !best && last; up++) {
        const box = boxAt(input, last.width, up, 0);
        if (placed.some((other) => overlap(box, other, APART))) continue;
        const { name, place, count, lost } = last;
        best = { ...box, ...stem(input, up), id: input.id, name, place, count, cost: lost + up * 17 };
      }
      if (best) {
        done.set(input.id, best);
        placed.push(best);
        total += best.cost;
      }
    }
    return { done, total };
  };

  // Labels that got a bad place go first in the next round.
  let order = [...inputs].sort((a, b) => b.y - a.y || a.x - b.x || (a.id < b.id ? -1 : 1));
  let best = attempt(order);
  for (let round = 0; round < 8 && best.total > 0; round++) {
    const costs = best.done;
    order = [...order].sort((a, b) => (costs.get(b.id)?.cost ?? 0) - (costs.get(a.id)?.cost ?? 0));
    const next = attempt(order);
    if (next.total < best.total) best = next;
    else break;
  }
  return inputs.flatMap(({ id }) => {
    const label = best.done.get(id);
    if (!label) return [];
    const { cost: _, ...rest } = label;
    return [rest];
  });
};

/** Good enough where there is no browser: the widths of the letters of the font, for size 1. */
export const estimate: Measure = (text, size, bold) => {
  let sum = 0;
  for (const letter of text) {
    if ("iljt.,:;|!'’".includes(letter)) sum += 0.3;
    else if ('mwMW…%'.includes(letter)) sum += 0.9;
    else if (letter === '-' || letter === ' ' || letter === 'r' || letter === 'f') sum += 0.4;
    else if (letter >= 'A' && letter <= 'Z') sum += 0.7;
    else sum += 0.6;
  }
  return sum * size * (bold ? 1 : 0.94);
};
