// The city as a scene: one district for every team.

import type { Schemas } from '../../api/client';
import type { Point } from '../../city/iso';
import {
  DISTRICT,
  DISTRICT_NOBODY,
  DISTRICT_ON,
  FADED,
  FAILED,
  flowColour,
  NORMAL,
  PLAIN_LINE,
} from '../../city/palette';
import type { LineItem, SceneInput } from '../../city/scene';
import type { LabelLook } from '../../city/view/Picture';
import { typeIcon } from '../../icons';
import { count, number } from '../../ui/words';

type District = Schemas['CityDistrict'];

const SIZE = 160;
const STEP = 230;
const BUILDING = 50;
const CORNERS = [
  [12, 12],
  [98, 12],
  [12, 98],
  [98, 98],
] as const;
/** Lines run through the middle of a district, between its buildings. So many fit next to each other. */
const AISLE = [0, 8, -8, 15, -15] as const;
const TEAM = 'M12 3l9 5l-9 5l-9-5zM3 8v6l9 5l9-5V8';

/**
 * The place of a slot. The first nine slots fill a square of three by three, the next seven a square of four by
 * four, and so on. So no district ever moves because another one was added.
 */
export const placeOf = (slot: number): { column: number; row: number } => {
  if (slot < 9) return { column: slot % 3, row: Math.floor(slot / 3) };
  const side = Math.floor(Math.sqrt(slot));
  const rest = slot - side * side;
  return rest <= side ? { column: side, row: rest } : { column: rest - side - 1, row: side };
};

/** Taller means more assets of this type. The largest group of the city decides the scale. */
const heightOf = (assets: number, most: number): number => 16 + 68 * Math.sqrt(assets / Math.max(1, most));

const middle = (district: District): Point => {
  const { column, row } = placeOf(district.slot);
  return { x: column * STEP + SIZE / 2, y: row * STEP + SIZE / 2 };
};

export interface CityData {
  readonly districts: readonly District[];
  readonly lines: readonly Schemas['CityLine'][];
  readonly flows?: readonly Schemas['FlowRef'][];
}

export const cityScene = (city: CityData, selected?: string): SceneInput => {
  const most = Math.max(
    1,
    ...city.districts.flatMap((district) => district.buildings.map((building) => building.assets)),
  );
  const byId = new Map(city.districts.map((district) => [district.id, district]));
  const flows = [...new Set(city.lines.map((line) => line.flowId ?? ''))].sort();
  const colours = new Map((city.flows ?? []).map((flow) => [flow.id, flowColour(flow.color)]));

  // Lines without a flow have no colour that tells them apart, so each one gets the next free lane.
  const lanes = new Map<string, number>();
  const lines: LineItem[] = city.lines.flatMap((line, i) => {
    const [from, to] = [byId.get(line.from), byId.get(line.to)];
    if (!from || !to) return [];
    const [a, b] = [middle(from), middle(to)];
    const street = `${a.y} ${b.x}`;
    const used = lanes.get(street) ?? 0;
    lanes.set(street, used + 1);
    const lane = AISLE[(line.flowId ? flows.indexOf(line.flowId) : used) % AISLE.length] ?? 0;
    const on = !selected || line.from === selected || line.to === selected;
    const points = [
      { x: a.x + lane, y: a.y + lane },
      { x: b.x + lane, y: a.y + lane },
      { x: b.x + lane, y: b.y + lane },
    ].filter((point, at, all) => at === 0 || point.x !== all[at - 1]?.x || point.y !== all[at - 1]?.y);
    return [
      {
        id: `${line.from} ${line.to} ${line.flowId ?? i}`,
        points,
        colour: line.flowId ? (colours.get(line.flowId) ?? PLAIN_LINE) : PLAIN_LINE,
        width: 5,
        opacity: on ? 1 : FADED,
        running: Boolean(selected) && on,
      },
    ];
  });

  return {
    grounds: city.districts.map((district) => {
      const { column, row } = placeOf(district.slot);
      const tone = district.id === selected ? DISTRICT_ON : district.kind === 'nobody' ? DISTRICT_NOBODY : DISTRICT;
      return { id: district.id, x: column * STEP, y: row * STEP, width: SIZE, depth: SIZE, tone };
    }),
    lines: lines.sort((a, b) => Number(a.running) - Number(b.running)),
    buildings: city.districts.flatMap((district) => {
      const { column, row } = placeOf(district.slot);
      return district.buildings.slice(0, 4).map((building, i) => {
        const { shape, path } = typeIcon(building.type);
        const [dx, dy] = CORNERS[i] ?? [12, 12];
        return {
          // A click on a building means its district.
          id: `${district.id} ${building.type} ${i}`,
          shape,
          icon: path,
          x: column * STEP + dx,
          y: row * STEP + dy,
          size: BUILDING,
          height: heightOf(building.assets, most),
          tone: district.kind === 'nobody' ? FAILED : NORMAL,
        };
      });
    }),
    groundLabels: city.districts.map((district) => {
      const { column, row } = placeOf(district.slot);
      return {
        id: district.id,
        x: column * STEP + SIZE,
        y: row * STEP + SIZE,
        name: district.name,
        count: number(district.assets),
      };
    }),
  };
};

export const cityLabels = (city: CityData, selected?: string): Map<string, LabelLook> =>
  new Map(
    city.districts.map((district) => {
      const on = district.id === selected;
      return [
        district.id,
        {
          spoken: `${district.name} ${count(district.assets, 'asset')}`,
          look: on ? 'affected' : district.kind === 'nobody' ? 'nobody' : 'plain',
          icon: TEAM,
          pressed: on,
        },
      ];
    }),
  );
