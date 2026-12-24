// A small city to play with, before anyone has signed in. Everything in it is made up.

import { useEffect, useMemo, useState } from 'react';
import type { SceneInput } from '../../city/scene';
import { type Drawable, type TeamMap, teamScene } from '../../city/team';
import type { LabelLook } from '../../city/view/Picture';
import { typeIcon } from '../../icons';
import { SceneStage } from '../shared/Stage';
import styles from './SignIn.module.css';

type Id = (typeof BUILDINGS)[number][0];

const BUILDINGS = [
  ['lb-public', 'load-balancer', 'Platform', 0, 82, 2],
  ['ing-checkout', 'ingress', 'Platform', 150, 82, 3],
  ['payment-api', 'service', 'Payment', 300, 0, 4],
  ['refund-api', 'service', 'Payment', 300, 165, 3],
  ['payment', 'workload', 'Payment', 450, 0, 6],
  ['refund', 'workload', 'Payment', 450, 165, 5],
  ['pg-transactions', 'database', 'Data', 612, 0, 14],
  ['legacy-fraud-vm', 'server', 'nobody', 612, 206, 9],
] as const;

const GROUNDS = [
  ['Platform', 'Platform', -24, 58, 262, 150],
  ['Payment', 'Payment', 276, -24, 262, 315],
  ['Data', 'Data', 588, -24, 112, 150],
  ['nobody', 'No owner', 588, 182, 112, 150],
] as const;

const LINES = [
  ['lb-public', 'ing-checkout', 1],
  ['ing-checkout', 'payment-api', 1],
  ['ing-checkout', 'refund-api', 2],
  ['payment-api', 'payment', 1],
  ['refund-api', 'refund', 2],
  ['payment', 'pg-transactions', 1],
  ['refund', 'pg-transactions', 2],
  ['refund', 'legacy-fraud-vm', 2],
] as const;

/** Who is affected, the nearest first. The real app never works this out in the browser, and this one has a list. */
const AFFECTED: Record<Id, readonly (readonly Id[])[]> = {
  'lb-public': [],
  'ing-checkout': [['lb-public']],
  'payment-api': [['ing-checkout'], ['lb-public']],
  'refund-api': [['ing-checkout'], ['lb-public']],
  payment: [['payment-api'], ['ing-checkout'], ['lb-public']],
  refund: [['refund-api'], ['ing-checkout'], ['lb-public']],
  'pg-transactions': [['payment', 'refund'], ['payment-api', 'refund-api'], ['ing-checkout'], ['lb-public']],
  'legacy-fraud-vm': [['refund'], ['refund-api'], ['ing-checkout'], ['lb-public']],
};

const HALF = 32;
const LAYOUT: Drawable = {
  places: new Map(BUILDINGS.map(([id, , , x, y]) => [id, { x, y }])),
  grounds: GROUNDS.map(([id, name, x, y, width, depth]) => ({ id, name: [name], text: 24, x, y, width, depth })),
  lanes: LINES.map(([from, to, lane]) => {
    const at = (id: Id) => {
      const found = BUILDINGS.find(([one]) => one === id);
      return { x: (found?.[3] ?? 0) + HALF, y: (found?.[4] ?? 0) + HALF };
    };
    const [a, b] = [at(from), at(to)];
    const turn = a.x + 75;
    return { from, to, lane: String(lane), points: [a, { x: turn, y: a.y }, { x: turn, y: b.y }, b] };
  }),
};

const mapOf = (failing: Id | undefined): TeamMap => {
  const steps = new Map<string, number>(
    failing ? AFFECTED[failing].flatMap((ids, i) => ids.map((id) => [id, i + 1] as const)) : [],
  );
  const reached = (id: string) => id === failing || steps.has(id);
  return {
    districts: [],
    flows: [
      { id: '1', color: 1 },
      { id: '2', color: 2 },
    ],
    buildings: BUILDINGS.map(([id, type, district, , , affectedGroups]) => ({
      id,
      name: id,
      type,
      district,
      assets: 1,
      affectedGroups,
      state: id === failing ? 'selected' : steps.has(id) ? 'affected' : 'normal',
      distance: steps.get(id) ?? null,
    })),
    lines: LINES.map(([from, to, flow]) => ({
      from,
      to,
      lanes: [{ flowId: String(flow), affected: steps.has(from) && reached(to) }],
    })),
  };
};

/** The first failure starts by itself, so that everyone sees what this is about. */
const FIRST: Id = 'legacy-fraud-vm';
const BUILT = 1700;

export const Toy = () => {
  const [failing, setFailing] = useState<Id>();
  const [touched, setTouched] = useState(false);
  useEffect(() => {
    if (touched) return;
    const timer = setTimeout(() => setFailing(FIRST), BUILT);
    return () => clearTimeout(timer);
  }, [touched]);
  const map = useMemo(() => mapOf(failing), [failing]);
  const scene: SceneInput = useMemo(() => teamScene(map, LAYOUT, typeIcon, String), [map]);
  const labels = useMemo(
    () =>
      new Map<string, LabelLook>(
        map.buildings.map(({ id, type, state, distance }) => [
          id,
          {
            spoken: `What happens when ${id} fails?`,
            look: state === 'normal' ? 'plain' : state,
            icon: typeIcon(type).path,
            pressed: state === 'selected',
            step: state === 'affected' ? (distance ?? undefined) : undefined,
          },
        ]),
      ),
    [map],
  );
  const count = failing ? AFFECTED[failing].flat().length : 0;
  return (
    <div className={styles.toy}>
      <div className={styles.city}>
        <SceneStage
          scene={scene}
          labels={labels}
          title="A small example of a city"
          rise
          onPick={(id) => {
            setTouched(true);
            setFailing((old) => BUILDINGS.map(([one]) => one).find((one) => one === id && one !== old));
          }}
        />
      </div>
      <p className={styles.say} aria-live="polite">
        {failing ? (
          <>
            If <strong>{failing}</strong> fails,{' '}
            {count === 0
              ? 'nothing else is affected.'
              : `${count === 1 ? 'one more is' : `${count} more are`} affected.`}
          </>
        ) : (
          'Click a building to see what happens when it fails.'
        )}
      </p>
    </div>
  );
};
