// The rows of the page, and the picture next to them: software on islands. Each one that is described gets its line.

import { useEffect, useState } from 'react';
import type { Schemas } from '../../api/client';
import type { Point } from '../../city/iso';
import { DISTRICT, DISTRICT_ON, flowColour, MISSING, NORMAL } from '../../city/palette';
import type { SceneInput } from '../../city/scene';
import { typeIcon } from '../../icons';

/** What somebody has said about one asset since the page was opened. */
export interface Said {
  /** With the ID of each connection, so that it can be taken back. */
  readonly calls: readonly { readonly edge: string; readonly id: string; readonly name: string }[];
  readonly nothing: boolean;
}

export const isDescribed = (said: Said | undefined): boolean =>
  said !== undefined && (said.nothing || said.calls.length > 0);

type Clue = Schemas['CallClue'];

/** Clues with the same reason, which is said only once: "Network policy allow-shop allows it, TCP 8080". */
export const byReason = (clues: readonly Clue[]): readonly (readonly [string, readonly Clue[]])[] => {
  const groups = new Map<string, Clue[]>();
  for (const clue of clues) {
    const why = clue.over ? `${clue.reason}, ${clue.over}` : clue.reason;
    groups.set(why, [...(groups.get(why) ?? []), clue]);
  }
  return [...groups];
};

/** The rows stay as they were when the list was opened. A refresh must not take away what someone works on. */
export const useRows = <T>(key: string, fresh: readonly T[] | undefined): readonly T[] => {
  const [rows, setRows] = useState<{ key: string; items: readonly T[] }>({ key: '', items: [] });
  useEffect(() => {
    if (fresh) setRows((old) => (old.key === key && old.items.length > 0 ? old : { key, items: fresh }));
  }, [fresh, key]);
  return rows.key === key ? rows.items : [];
};

const STEP = 146;
const SIZE = 104;
/** Around the middle: the four next to it, and then the corners. */
const PLACES = [
  [1, 0],
  [0, 1],
  [2, 1],
  [1, 2],
  [0, 0],
  [2, 0],
  [0, 2],
  [2, 2],
] as const;

/** The four houses of the town, with an aisle between them for the lines. */
const HOUSES = [
  [10, 10],
  [60, 10],
  [10, 60],
  [60, 60],
] as const;

const middle = ({ x, y }: Point): Point => ({ x: x + SIZE / 2, y: y + SIZE / 2 });

export const islands = (
  items: readonly Pick<Schemas['UnknownCallsItem'], 'group' | 'holdsAssets'>[],
  said: ReadonlyMap<string, Said>,
  /** How much of all software is described, from 0 to 1. The town grows with it. */
  share: number,
): SceneInput => {
  const top = items.slice(0, PLACES.length).map((item, i) => {
    const [column, row] = PLACES[i] ?? [0, 0];
    return { item, place: { x: column * STEP, y: row * STEP }, known: isDescribed(said.get(item.group.id)) };
  });
  const town = { x: STEP, y: STEP };
  return {
    grounds: [
      { id: 'town', ...town, width: SIZE, depth: SIZE, tone: DISTRICT_ON },
      ...top.map(({ item, place }) => ({ id: item.group.id, ...place, width: SIZE, depth: SIZE, tone: DISTRICT })),
    ],
    lines: top
      .filter(({ known }) => known)
      .map(({ item, place }) => {
        const [from, to] = [middle(place), middle(town)];
        const corner = from.x === to.x || from.y === to.y ? [] : [{ x: to.x, y: from.y }];
        return {
          id: item.group.id,
          points: [from, ...corner, to],
          colour: flowColour(0),
          width: 6,
          running: true,
          step: 0,
        };
      }),
    buildings: [
      ...HOUSES.slice(0, Math.ceil(share * HOUSES.length)).map(([x, y], i) => ({
        id: `house ${i}`,
        shape: typeIcon('workload').shape,
        icon: '',
        x: town.x + x,
        y: town.y + y,
        size: 34,
        height: 18 + i * 5,
        tone: NORMAL,
      })),
      ...top.map(({ item, place, known }) => {
        const { shape, path } = typeIcon(item.group.type);
        return {
          id: item.group.id,
          shape,
          icon: path,
          x: place.x + 18,
          y: place.y + 18,
          size: 68,
          height: 26 + Math.min(80, Math.sqrt(item.holdsAssets) * 3),
          tone: known ? NORMAL : MISSING,
          ...(known ? { hop: 0 } : {}),
        };
      }),
    ],
  };
};
