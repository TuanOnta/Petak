// Turns a team view from the server into something to draw.

import type { Ground, Layout, LayoutInput } from '../layout';
import { SIZE } from '../layout';
import { heightOf, type Shape } from './building';
import type { Tone } from './iso';
import { AFFECTED, DISTRICT, DISTRICT_NOBODY, FADED, FAILED, flowColour, MISSING, NORMAL, PLAIN_LINE } from './palette';
import type { SceneInput } from './scene';

export interface TeamBuilding {
  readonly id: string;
  readonly name: string;
  /** Where it is, when another building here has the same name. */
  readonly within?: string | null;
  readonly type: string;
  readonly district: string;
  readonly assets: number;
  readonly affectedGroups: number;
  readonly state: 'normal' | 'affected' | 'selected';
  /** Steps from the selected asset, or from the start of a route. */
  readonly distance?: number | null;
  readonly missingSince?: string | null;
  /** Set when it stands for several groups. The label is its name in fewer letters. */
  readonly combined?: { readonly label: string } | null;
}

export interface TeamLine {
  readonly from: string;
  readonly to: string;
  readonly lanes: readonly { readonly flowId?: string | null; readonly affected: boolean }[];
  /** False when a crowded map leaves this line out. */
  readonly drawn?: boolean;
}

export interface TeamMap {
  readonly buildings: readonly TeamBuilding[];
  readonly lines: readonly TeamLine[];
  readonly districts: readonly { readonly id: string; readonly name: string }[];
  readonly flows: readonly { readonly id: string; readonly color: number }[];
  /** A route runs along its lines. A failure runs against them, from what fails to whoever calls it. */
  readonly along?: boolean;
}

export interface Icon {
  readonly shape: Shape;
  readonly path: string;
}

/** The district for everything without an owner. */
export const NOBODY = 'nobody';

/** Only what decides where things stand. While this stays the same, nothing on the map moves. */
export const layoutInput = (map: TeamMap): LayoutInput => ({
  districts: map.districts.map(({ id, name }) => ({ id, name })),
  // The name of a combined building counts what is inside, so it changes all the time. Its ID does not. Buildings at the
  // same place stand together, so that two clusters do not mix.
  buildings: map.buildings.map(({ id, district, name, within, combined }) => ({
    id,
    district,
    name: combined ? id : [within, name].filter(Boolean).join(' '),
  })),
  lines: map.lines
    .filter((line) => line.drawn !== false)
    .map(({ from, to, lanes }) => ({ from, to, lanes: lanes.map((lane) => lane.flowId ?? '') })),
});

const toneOf = (building: TeamBuilding): Tone => {
  if (building.state === 'selected') return FAILED;
  if (building.missingSince) return MISSING;
  return building.state === 'affected' ? AFFECTED : NORMAL;
};

/** Where everything stands. */
export type Drawable = Pick<Layout, 'places' | 'grounds' | 'lanes'>;

export const teamScene = (
  map: TeamMap,
  layout: Drawable,
  iconOf: (type: string) => Icon,
  number: (n: number) => string,
): SceneInput => {
  const colour = new Map(map.flows.map((flow) => [flow.id, flowColour(flow.color)]));
  const chosen = map.buildings.some((building) => building.state !== 'normal');
  const steps = new Map(
    map.buildings.flatMap(({ id, state, distance }) => {
      const step = state === 'selected' ? 0 : state === 'affected' ? distance : undefined;
      return typeof step === 'number' ? [[id, step] as const] : [];
    }),
  );
  const lanes = new Map<string, boolean>(
    map.lines.flatMap((line) =>
      line.lanes.map((lane) => [`${line.from} ${line.to} ${lane.flowId ?? ''}`, lane.affected] as const),
    ),
  );
  return {
    grounds: layout.grounds.map((ground: Ground) => ({
      ...ground,
      tone: ground.id === NOBODY ? DISTRICT_NOBODY : DISTRICT,
    })),
    // Lines that carry the failure are drawn last, so nothing covers them.
    lines: layout.lanes
      .map((lane) => {
        const id = `${lane.from} ${lane.to} ${lane.lane}`;
        const affected = lanes.get(id) ?? false;
        return {
          id,
          points: lane.points,
          colour: colour.get(lane.lane) ?? PLAIN_LINE,
          opacity: chosen && !affected ? FADED : 1,
          running: affected,
          against: !map.along,
          // It lights up when the end is reached that the failure, or the route, comes from.
          step: affected ? steps.get(map.along ? lane.from : lane.to) : undefined,
          ends: [lane.from, lane.to] as const,
        };
      })
      .sort((a, b) => Number(a.running) - Number(b.running)),
    buildings: map.buildings.flatMap((building) => {
      const at = layout.places.get(building.id);
      if (!at) return [];
      const icon = iconOf(building.type);
      return [
        {
          id: building.id,
          shape: icon.shape,
          icon: icon.path,
          x: at.x,
          y: at.y,
          size: SIZE,
          height: heightOf(building.affectedGroups),
          tone: toneOf(building),
          ...(building.state === 'affected' ? { step: steps.get(building.id), was: NORMAL } : {}),
        },
      ];
    }),
    roofLabels: map.buildings.map((building) => ({
      building: building.id,
      name: building.name,
      short: building.combined?.label,
      place: building.within ?? undefined,
      count: building.assets > 1 ? `×${number(building.assets)}` : '',
    })),
  };
};
