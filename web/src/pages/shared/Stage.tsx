// The large area for a map. It keeps the old map until the new one is ready.

import { type ReactNode, useMemo } from 'react';
import type { Schemas } from '../../api/client';
import { compose, type Room, type SceneInput } from '../../city/scene';
import { layoutInput, type TeamMap, teamScene } from '../../city/team';
import { measure } from '../../city/view/measure';
import { type LabelLook, Picture } from '../../city/view/Picture';
import { useRoom } from '../../city/view/useRoom';
import { technologyIcon, typeIcon } from '../../icons';
import { keyOf, useLayout } from '../../layout/useLayout';
import { Empty, Loading } from '../../ui/parts';
import { count, number, since } from '../../ui/words';
import styles from './Stage.module.css';

/** The most buildings the server ever sends. */
const LIMIT = 40;

interface SceneProps {
  readonly scene: SceneInput;
  readonly labels: ReadonlyMap<string, LabelLook>;
  readonly title: string;
  readonly onPick?: (id: string) => void;
  readonly onPickGround?: (id: string) => void;
  readonly most?: number;
  readonly children?: ReactNode;
}

/** Shows a scene as large as the room allows. */
export const SceneStage = ({ scene, labels, title, onPick, onPickGround, most, children }: SceneProps) => {
  const [element, room] = useRoom<HTMLDivElement>();
  const composed = useMemo(() => {
    if (!room || room.width < 50) return undefined;
    const space: Room = most === undefined ? room : { ...room, most };
    return compose(scene, space, measure);
  }, [scene, room, most]);
  return (
    <div className={styles.stage} ref={element}>
      {composed && (
        <Picture scene={composed} labels={labels} title={title} onPick={onPick} onPickGround={onPickGround} />
      )}
      {children}
    </div>
  );
};

type Building = Schemas['ViewBuilding'];

/** "payment, 96 pods, owned by Payment" */
export const spoken = (building: Building, districts: readonly Schemas['ViewDistrict'][]): string => {
  const team = districts.find((district) => district.id === building.district)?.team;
  const size = building.combined
    ? count(building.assets, 'asset')
    : building.assets > 1
      ? count(building.assets, building.unit.one, building.unit.many)
      : building.typeName;
  const state = building.state === 'affected' ? ', affected' : building.state === 'selected' ? ', selected' : '';
  const missing = building.missingSince ? `, not seen since ${since(building.missingSince)}` : '';
  return `${building.name}, ${size}, ${team ? `owned by ${team.name}` : 'no owner'}${missing}${state}`;
};

interface TeamStageProps {
  readonly map: Omit<TeamMap, 'buildings' | 'districts'> & {
    readonly buildings: readonly Building[];
    readonly districts: readonly Schemas['ViewDistrict'][];
  };
  readonly title: string;
  readonly onPick: (building: Building) => void;
}

export const TeamStage = ({ map, title, onPick }: TeamStageProps) => {
  const tooMany = map.buildings.length > LIMIT;
  const key = useMemo(() => (tooMany ? undefined : keyOf(layoutInput(map))), [map, tooMany]);
  const { ready, slow, failed } = useLayout(key);
  // Colours change at once. Buildings only move when their new places are known.
  const current = ready && ready.key === key ? ready : undefined;
  const scene = useMemo(() => {
    if (!current) return undefined;
    const input = teamScene(map, current.layout, typeIcon, number);
    return {
      ...input,
      roofLabels:
        input.roofLabels?.map((label) => {
          const missing = map.buildings.find((building) => building.id === label.building)?.missingSince;
          return missing ? { ...label, count: `not seen since ${since(missing)}` } : label;
        }) ?? [],
    };
  }, [map, current]);
  const labels = useMemo(
    () =>
      new Map<string, LabelLook>(
        map.buildings.map((building) => {
          const look =
            building.missingSince && building.state === 'normal'
              ? 'missing'
              : building.state === 'normal'
                ? 'plain'
                : building.state;
          const badge = building.technology ? technologyIcon(building.technology)?.path : undefined;
          return [
            building.id,
            {
              spoken: spoken(building, map.districts),
              look,
              icon: badge ?? typeIcon(building.type).path,
              pressed: building.state === 'selected',
            },
          ];
        }),
      ),
    [map],
  );
  if (tooMany) {
    return (
      <Empty title="Too much for one map">
        <p>petak draws at most {LIMIT} buildings, and more arrived. Load the page again.</p>
      </Empty>
    );
  }
  if (failed) {
    return (
      <Empty title="This map could not be arranged">
        <p>Use the list instead, or load the page again.</p>
      </Empty>
    );
  }
  if (!scene) return <Loading what="Arranging the map" />;
  return (
    <SceneStage
      scene={scene}
      labels={labels}
      title={title}
      onPick={(id) => {
        const building = map.buildings.find((one) => one.id === id);
        if (building) onPick(building);
      }}
    >
      {slow && (
        <p className={styles.busy} role="status">
          Arranging the map
        </p>
      )}
    </SceneStage>
  );
};

/** The map, or the same thing as a list. */
export const AsMapOrList = ({ list, onChange }: { list: boolean; onChange: (list: boolean) => void }) => (
  <fieldset className={styles.choice} aria-label="Show as">
    <button type="button" aria-pressed={!list} onClick={() => onChange(false)}>
      Map
    </button>
    <button type="button" aria-pressed={list} onClick={() => onChange(true)}>
      List
    </button>
  </fieldset>
);
