// The large area for a map. It keeps the old map until the new one is ready.

import { type ReactNode, useEffect, useMemo, useState } from 'react';
import type { Schemas } from '../../api/client';
import { compose, type Room, type SceneInput } from '../../city/scene';
import { layoutInput, type TeamMap, teamScene } from '../../city/team';
import { measure } from '../../city/view/measure';
import { type LabelLook, Picture } from '../../city/view/Picture';
import { paint } from '../../city/view/paint';
import { useRoom } from '../../city/view/useRoom';
import { technologyIcon, typeIcon } from '../../icons';
import { keyOf, useLayout } from '../../layout/useLayout';
import { Icon } from '../../ui/Icon';
import { Empty, Loading, ui } from '../../ui/parts';
import { and, count, inside, number, since, stamp } from '../../ui/words';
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
  /** How close this map is: 1 for the whole city, 2 for a team, 3 for a part of one. */
  readonly depth?: number;
  /** The buildings rise one after the other. */
  readonly rise?: boolean;
  /** What the map says in one line. With it, people can copy the map as a picture. */
  readonly caption?: string | undefined;
  /** The corner for the button that copies. A map of routes always ends in the right one. */
  readonly corner?: 'left' | 'right';
  readonly children?: ReactNode;
}

/** Puts the map on the clipboard, to paste it into a chat. A browser that cannot do that saves it as a file. */
const CopyPicture = ({ corner, paintIt }: { corner: 'left' | 'right'; paintIt: () => Promise<Blob> }) => {
  const [said, setSaid] = useState('');
  useEffect(() => {
    if (!said) return;
    const timer = setTimeout(() => setSaid(''), 2500);
    return () => clearTimeout(timer);
  }, [said]);
  const copy = async () => {
    try {
      if ('ClipboardItem' in window) {
        // The picture is still being painted here. Safari only allows it this way round.
        await navigator.clipboard.write([new ClipboardItem({ 'image/png': paintIt() })]);
        setSaid('Copied');
        return;
      }
      const url = URL.createObjectURL(await paintIt());
      const link = document.createElement('a');
      link.href = url;
      link.download = 'petak.png';
      link.click();
      setTimeout(() => URL.revokeObjectURL(url), 1000);
      setSaid('Saved');
    } catch {
      setSaid('Could not copy');
    }
  };
  return (
    <button type="button" className={`${ui.text} ${styles.copy}`} data-corner={corner} onClick={copy}>
      <Icon name="picture" />
      <span aria-live="polite">{said || 'Copy as picture'}</span>
    </button>
  );
};

/** Shows a scene as large as the room allows. */
export const SceneStage = (props: SceneProps) => {
  const { scene, labels, title, onPick, onPickGround, most, depth, rise, caption, corner = 'right', children } = props;
  const [element, room] = useRoom<HTMLDivElement>();
  const composed = useMemo(() => {
    if (!room || room.width < 50) return undefined;
    const space: Room = most === undefined ? room : { ...room, most };
    return compose(scene, space, measure);
  }, [scene, room, most]);
  return (
    <div className={styles.stage}>
      <div className={styles.scroll} ref={element}>
        {composed && (
          <Picture
            scene={composed}
            labels={labels}
            title={title}
            onPick={onPick}
            onPickGround={onPickGround}
            {...(depth === undefined ? {} : { depth })}
            rise={rise ?? false}
          />
        )}
      </div>
      {composed && caption && (
        <CopyPicture corner={corner} paintIt={() => paint(composed, labels, caption, `petak, ${stamp(new Date())}`)} />
      )}
      {children}
    </div>
  );
};

type Building = Schemas['ViewBuilding'];

/** "payment in Staging, 96 pods with their Kubernetes service, owned by Payment" */
export const spoken = (building: Building, districts: readonly Schemas['ViewDistrict'][]): string => {
  const team = districts.find((district) => district.id === building.district)?.team;
  const size = building.combined
    ? count(building.assets, 'asset')
    : building.assets > 1
      ? count(building.assets, building.unit.one, building.unit.many)
      : building.typeName;
  const others =
    building.with.length > 0 ? ` with ${building.assets > 1 ? 'their' : 'its'} ${and(building.with.map(inside))}` : '';
  const state = building.state === 'affected' ? ', affected' : building.state === 'selected' ? ', selected' : '';
  const missing = building.missingSince ? `, not seen since ${since(building.missingSince)}` : '';
  const place = building.within ? ` in ${building.within}` : '';
  return `${building.name}${place}, ${size}${others}, ${team ? `owned by ${team.name}` : 'no owner'}${missing}${state}`;
};

interface TeamStageProps {
  readonly map: Omit<TeamMap, 'buildings' | 'districts'> & {
    readonly buildings: readonly Building[];
    readonly districts: readonly Schemas['ViewDistrict'][];
  };
  readonly title: string;
  readonly depth: number;
  readonly caption?: string | undefined;
  readonly corner?: 'left' | 'right';
  readonly onPick: (building: Building) => void;
}

export const TeamStage = ({ map, title, depth, caption, corner, onPick }: TeamStageProps) => {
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
              step: building.state === 'affected' ? (building.distance ?? undefined) : undefined,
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
  if (!scene || !current) return <Loading what="Arranging the map" />;
  return (
    <SceneStage
      // Other buildings mean another map. It appears as a whole, instead of its buildings jumping around.
      key={current.key}
      scene={scene}
      labels={labels}
      title={title}
      depth={depth}
      caption={caption ?? title}
      {...(corner && { corner })}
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
  <fieldset className={styles.choice} data-second={list || undefined} aria-label="Show as">
    <button type="button" aria-pressed={!list} onClick={() => onChange(false)}>
      Map
    </button>
    <button type="button" aria-pressed={list} onClick={() => onChange(true)}>
      List
    </button>
  </fieldset>
);
