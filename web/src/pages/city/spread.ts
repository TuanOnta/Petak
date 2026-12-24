// How a failure spreads over the city: which districts it reaches, and along which lines.

import type { Schemas } from '../../api/client';
import { NOBODY } from '../../city/team';

/** How a failure reaches a district. */
export interface Hit {
  /** After so many steps. Infinite when something only fails there, and nothing else is affected. */
  step: number;
  /** How many of its assets are affected. */
  assets: number;
  /** The types of what is affected, and of what fails itself. */
  readonly types: Set<string>;
  readonly failing: Set<string>;
}

type Crossing = Schemas['Crossing'];

export interface Spread {
  /** By the ID of the district. */
  readonly hits: ReadonlyMap<string, Hit>;
  /** From district to district, nearest first. */
  readonly crossings: readonly Crossing[];
}

/** A team without a district of its own is in "Other teams". */
export const spreadOf = (
  plan: Pick<Schemas['Together'], 'assets' | 'districts' | 'crossings'>,
  districts: readonly Pick<Schemas['CityDistrict'], 'id'>[],
): Spread => {
  const known = new Set(districts.map((district) => district.id));
  const home = (id: string) => (known.has(id) ? id : 'others');
  const hits = new Map<string, Hit>();
  const at = (id: string): Hit => {
    const hit = hits.get(home(id)) ?? {
      step: Number.POSITIVE_INFINITY,
      assets: 0,
      types: new Set(),
      failing: new Set(),
    };
    hits.set(home(id), hit);
    return hit;
  };
  for (const { id, distance, assets, types } of plan.districts) {
    const hit = at(id);
    hit.step = Math.min(hit.step, distance);
    hit.assets += assets;
    for (const type of types) hit.types.add(type);
  }
  for (const { team, type } of plan.assets) at(team?.id ?? NOBODY).failing.add(type);
  const crossings = plan.crossings
    .map((one) => ({ ...one, from: home(one.from), to: home(one.to) }))
    .filter(({ from, to }) => from !== to);
  return { hits, crossings };
};

/** The nearest crossing that a line of the city shows: between the same two districts, and on the same flow. */
export const crossingOn = (
  { from, to, flowId }: Pick<Schemas['CityLine'], 'from' | 'to' | 'flowId'>,
  crossings: readonly Crossing[],
): Crossing | undefined =>
  crossings.find(
    (one) =>
      ((one.from === to && one.to === from) || (one.from === from && one.to === to)) &&
      (!flowId || one.flows.includes(flowId)),
  );
