// Shows many maps at once, to see how well the layout copes. It is not part of the built app.

import { useMemo } from 'react';
import { compose } from '../../city/scene';
import { layoutInput, type TeamMap, teamScene } from '../../city/team';
import { measure } from '../../city/view/measure';
import { type LabelLook, Picture } from '../../city/view/Picture';
import { typeIcon } from '../../icons';
import { problems } from '../../layout/check';
import { messy } from '../../layout/samples';
import { keyOf, useLayout } from '../../layout/useLayout';
import { number } from '../../ui/words';
import { demoMap, demoTeams } from './demo';

const TYPES = ['service', 'database', 'cache', 'queue', 'ingress', 'load-balancer', 'workload', 'server'];

const messyMap = (seed: number): TeamMap => {
  const input = messy(seed);
  return {
    districts: input.districts.map(({ id, name }) => ({ id: name === 'No owner' ? 'nobody' : id, name })),
    flows: [
      { id: 'checkout', color: 0 },
      { id: 'refund', color: 2 },
    ],
    buildings: input.buildings.map(({ id, district }, i) => ({
      id,
      name: id,
      type: TYPES[(i * 7 + seed) % TYPES.length] ?? 'service',
      district: input.districts.find((one) => one.id === district)?.name === 'No owner' ? 'nobody' : district,
      assets: (i * 37) % 200,
      affectedGroups: (i * 5) % 17,
      state: 'normal',
    })),
    lines: input.lines.map(({ from, to, lanes }) => ({
      from,
      to,
      lanes: lanes.map((lane) => ({ flowId: lane || null, affected: false })),
    })),
  };
};

const Sample = ({ name, map, width, height }: { name: string; map: TeamMap; width: number; height: number }) => {
  const input = useMemo(() => layoutInput(map), [map]);
  const layout = useLayout(keyOf(input)).ready?.layout;
  const scene = useMemo(
    () =>
      layout &&
      compose(
        teamScene(map, layout, (type) => typeIcon(type), number),
        { width, height },
        measure,
      ),
    [layout, map, width, height],
  );
  const labels = useMemo(
    () =>
      new Map<string, LabelLook>(
        map.buildings.map((one) => [
          one.id,
          { spoken: one.name, icon: typeIcon(one.type).path, look: one.state === 'normal' ? 'plain' : one.state },
        ]),
      ),
    [map],
  );
  const wrong = layout ? problems(input, layout) : [];
  return (
    <section data-ready={scene ? 'yes' : 'no'} style={{ padding: 12, borderBottom: '1px solid var(--slab)' }}>
      <h2 style={{ fontSize: 16 }}>
        {name}: {map.buildings.length} buildings, scale {scene?.zoom.toFixed(2)},{' '}
        {wrong.length === 0 ? 'fine' : wrong.join('; ')}
      </h2>
      <div style={{ width, minHeight: height, display: 'flex' }}>
        {scene && <Picture scene={scene} labels={labels} title={name} onPick={() => undefined} />}
      </div>
    </section>
  );
};

export const Lab = () => {
  const query = new URLSearchParams(window.location.search);
  const [width, height] = [Number(query.get('width') ?? 980), Number(query.get('height') ?? 872)];
  const only = query.get('only');
  const samples = useMemo(
    () => [
      ...demoTeams.map((team) => ({ name: team.name, map: demoMap(team.id) })),
      { name: 'Payment, legacy-fraud-vm', map: demoMap('pay', 'legacy-fraud-vm') },
      ...Array.from({ length: 20 }, (_, seed) => ({ name: `Sample ${seed}`, map: messyMap(seed) })),
    ],
    [],
  );
  return (
    <main style={{ width: width + 24 }}>
      {samples
        .filter((sample) => !only || sample.name === only)
        .map((sample) => (
          <Sample key={sample.name} {...sample} width={width} height={height} />
        ))}
    </main>
  );
};
