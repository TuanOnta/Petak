import { describe, expect, it } from 'vitest';
import { layout } from '../layout';
import { messy } from '../layout/samples';
import { estimate, labelStyle, placeLabels, shorten } from './labels';
import { compose } from './scene';
import { layoutInput, type TeamMap, teamScene } from './team';

const mapOf = (seed: number, selected = false): TeamMap => {
  const input = messy(seed);
  return {
    districts: input.districts,
    flows: [
      { id: 'checkout', color: 0 },
      { id: 'refund', color: 2 },
    ],
    buildings: input.buildings.map(({ id, district }, i) => ({
      id,
      district,
      name: id,
      type: 'service',
      assets: (i * 37) % 2000,
      affectedGroups: (i * 5) % 17,
      state: !selected ? 'normal' : i === 0 ? 'selected' : i % 2 ? 'affected' : 'normal',
    })),
    lines: input.lines.map(({ from, to, lanes }) => ({
      from,
      to,
      lanes: lanes.map((lane) => ({ flowId: lane || null, affected: selected })),
    })),
  };
};

const sceneOf = (map: TeamMap, width = 980, height = 872) =>
  compose(
    teamScene(map, layout(layoutInput(map)), () => ({ shape: 'svc', path: 'M0 0' }), String),
    { width, height },
    estimate,
  );

describe('labels', () => {
  it.each([0, 3, 4, 7, 10, 11, 14, 18])('never cover each other, and stay inside the picture (sample %i)', (seed) => {
    const map = mapOf(seed);
    for (const [width, height] of [
      [980, 872],
      [820, 772],
    ] as const) {
      const scene = sceneOf(map, width, height);
      expect(scene.labels).toHaveLength(map.buildings.length);
      scene.labels.forEach((a, i) => {
        expect(a.x).toBeGreaterThanOrEqual(0);
        expect(a.x + a.width).toBeLessThanOrEqual(scene.width);
        expect(a.y).toBeGreaterThanOrEqual(0);
        for (const b of scene.labels.slice(i + 1)) {
          const apart = a.x + a.width <= b.x || b.x + b.width <= a.x || a.y + a.height <= b.y || b.y + b.height <= a.y;
          expect(apart, `${a.id} and ${b.id}`).toBe(true);
        }
      });
      expect(scene.style.font).toBeGreaterThanOrEqual(12);
      expect(scene.width).toBeLessThanOrEqual(width + 1);
    }
  });

  it('do not move when something is selected', () => {
    const before = sceneOf(mapOf(2));
    const after = sceneOf(mapOf(2, true));
    expect(after.labels).toEqual(before.labels);
    expect(after.viewBox).toBe(before.viewBox);
    expect(after.buildings.map((one) => one.parts.map((part) => part.d))).toEqual(
      before.buildings.map((one) => one.parts.map((part) => part.d)),
    );
    const selected = mapOf(2, true).buildings[0]?.id;
    const fill = (scene: typeof after) => scene.buildings.find((one) => one.id === selected)?.parts[0]?.fill;
    expect(fill(after)).not.toBe(fill(before));
  });

  it('never cut a short name, however little room there is', () => {
    const crowd = Array.from({ length: 30 }, (_, i) => ({
      id: `${i}`,
      x: 100 + (i % 6) * 25,
      y: 100 + Math.floor(i / 6) * 9,
      name: `worker-${String(i).padStart(3, '0')}`,
      count: `×${i}00`,
    }));
    const labels = placeLabels(crowd, labelStyle(0.5), estimate);
    expect(labels.map((label) => label.name).sort()).toEqual(crowd.map((one) => one.name).sort());
  });

  it('use the short name of a combined building instead of cutting the long one', () => {
    const one = { id: 'a', x: 0, y: 0, count: '×2,252' };
    const named = { ...one, name: '136 deployments in Accounts', short: '136 in Accounts' };
    const [small] = placeLabels([named], labelStyle(0.5), estimate);
    const [large] = placeLabels([named], labelStyle(1), estimate);
    expect(small).toMatchObject({ name: '136 in Accounts', count: '×2,252' });
    expect(large).toMatchObject({ name: '136 deployments in Accounts', count: '×2,252' });
  });

  it('always say where it is when another one has the same name', () => {
    const crowd = Array.from({ length: 24 }, (_, i) => ({
      id: `${i}`,
      x: 100 + (i % 6) * 25,
      y: 100 + Math.floor(i / 6) * 9,
      name: 'checkout-postgresql',
      place: i % 2 ? 'Staging' : 'shop, Production EU West',
      count: `×${i}00`,
    }));
    const labels = placeLabels(crowd, labelStyle(0.5), estimate);
    expect([...new Set(labels.map((label) => label.place))].sort()).toEqual(['Staging', 'shop, Pro…U West']);
    const plain = placeLabels(
      [{ ...crowd[0], id: 'a', x: 0, y: 0, name: 'a', place: undefined, count: '' }],
      labelStyle(1),
      estimate,
    );
    expect(plain[0]?.place).toBe('');
  });

  it('keep the start and the end of a long name', () => {
    expect(shorten('payment', 10)).toBe('payment');
    expect(shorten('payments-order-price-api', 12)).toBe('payment…-api');
    expect([...shorten('payments-order-price-api', 12)]).toHaveLength(12);
  });
});

describe('scene', () => {
  it('draws from back to front', () => {
    const map = mapOf(2);
    const arranged = layout(layoutInput(map));
    const depth = (id: string) => {
      const place = arranged.places.get(id);
      return (place?.x ?? 0) + (place?.y ?? 0);
    };
    const order = sceneOf(map).buildings.map((building) => depth(building.id));
    expect(order).toEqual([...order].sort((a, b) => a - b));
  });
});
