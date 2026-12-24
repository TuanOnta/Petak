import { describe, expect, it } from 'vitest';
import { cityScene } from './CityMap';
import { crossingOn, spreadOf } from './spread';

const asset = (type: string, team: string) => ({
  id: type,
  name: type,
  type,
  typeName: type,
  assets: 1,
  unit: { one: type, many: `${type}s` },
  team: { id: team, name: team },
});
const plan = {
  assets: [asset('database', 'data')],
  districts: [
    { id: 'small', distance: 3, assets: 2, types: ['pod'] },
    { id: 'pay', distance: 1, assets: 5, types: ['service'] },
    { id: 'tiny', distance: 2, assets: 1, types: ['ingress'] },
  ],
  crossings: [
    { from: 'data', to: 'pay', distance: 0, flows: ['checkout'] },
    { from: 'pay', to: 'tiny', distance: 1, flows: [] },
    { from: 'tiny', to: 'small', distance: 2, flows: [] },
  ],
};
const district = (id: string, slot: number) => ({
  id,
  slot,
  kind: 'team' as const,
  name: id,
  assets: 10,
  groups: 1,
  teams: 1,
  buildings: [{ type: 'service', typeName: 'Service', assets: 10 }],
});
const city = {
  districts: [district('data', 0), district('pay', 1), district('others', 2)],
  lines: [
    { from: 'pay', to: 'data', both: false, flowId: 'checkout', edges: 1 },
    { from: 'pay', to: 'data', both: false, flowId: 'refund', edges: 1 },
    { from: 'pay', to: 'others', both: true, flowId: null, edges: 1 },
  ],
};

describe('a failure in the city', () => {
  const spread = spreadOf(plan, city.districts);

  it('counts teams without a district of their own as other teams', () => {
    const others = spread.hits.get('others');
    expect([others?.step, others?.assets, [...(others?.types ?? [])]]).toEqual([2, 3, ['pod', 'ingress']]);
    expect([...(spread.hits.get('data')?.failing ?? [])]).toEqual(['database']);
    // From one small team to another it stays in the same district.
    expect(spread.crossings.map(({ from, to }) => `${from} ${to}`)).toEqual(['data pay', 'pay others']);
  });

  it('follows only the lines that carry it', () => {
    const on = city.lines.map((line) => crossingOn(line, spread.crossings)?.distance);
    expect(on).toEqual([0, undefined, 1]);
    const lines = cityScene(city, undefined, spread).lines.map(({ id, running, against, step }) => [
      id,
      running,
      against,
      step,
    ]);
    // Payment needs the data, so the failure runs back to Payment. After that it goes on with the direction of the line.
    expect(lines).toContainEqual(['pay data checkout', true, true, 0]);
    expect(lines).toContainEqual(['pay others 2', true, false, 1]);
    expect(lines).toContainEqual(['pay data refund', false, false, undefined]);
  });

  it('leaves the lines of a calm city alone', () => {
    expect(cityScene(city).lines.every((line) => line.opacity === 1 && !line.running)).toBe(true);
    // Both of these call each other. It is bright, but no dashes claim a direction.
    const chosen = cityScene(city, 'others').lines.map(({ id, opacity, running }) => [id, opacity === 1, running]);
    expect(chosen).toContainEqual(['pay others 2', true, false]);
    expect(chosen).toContainEqual(['pay data checkout', false, false]);
  });
});
