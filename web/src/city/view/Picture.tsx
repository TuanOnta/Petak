// Shows a scene. It only draws what the engine worked out.

import { type FocusEvent, memo, type PointerEvent, useEffect, useLayoutEffect, useRef, useState } from 'react';
import { recentClick } from '../../ui/motion';
import { FADED } from '../palette';
import type { Scene } from '../scene';
import styles from './Picture.module.css';

export interface LabelLook {
  /** What a screen reader says. */
  readonly spoken: string;
  readonly look: 'plain' | 'affected' | 'selected' | 'nobody' | 'missing' | 'paper';
  /** The `d` of the icon, on a grid of 24 x 24. */
  readonly icon: string;
  readonly pressed?: boolean;
  /** When it gets its colour, together with its building. */
  readonly step?: number | undefined;
}

interface Props {
  readonly scene: Scene;
  readonly labels?: ReadonlyMap<string, LabelLook>;
  readonly onPick?: ((id: string) => void) | undefined;
  readonly onPickGround?: ((id: string) => void) | undefined;
  /** What the whole picture shows. */
  readonly title: string;
  /** How close this map is: 1 for the whole city, 2 for a team, 3 for a part of one. */
  readonly depth?: number;
  /** The buildings rise one after the other, instead of being there at once. */
  readonly rise?: boolean;
}

const classes = (...names: readonly (string | false | undefined)[]): string | undefined =>
  names.filter(Boolean).join(' ') || undefined;

type Line = Scene['lines'][number];

const Wire = ({ line }: { readonly line: Line }) => {
  const [from, to] = line.ends ?? [];
  const spreads = line.running && line.step !== undefined;
  return (
    <g data-from={from} data-to={to} data-on={line.running || undefined} style={{ '--step': line.step }}>
      {spreads && <path d={line.d} stroke={line.colour} strokeWidth={line.width} opacity={FADED} />}
      <path
        d={line.d}
        stroke={line.colour}
        strokeWidth={line.width}
        opacity={line.opacity}
        pathLength={spreads ? 1 : undefined}
        className={classes(styles.line, spreads && styles.spread)}
        data-against={line.against || undefined}
      />
      {/* Shown under a hand: who calls whom. */}
      {from && !line.running && !line.both && <path d={line.d} className={`${styles.run} ${styles.hint}`} />}
    </g>
  );
};

const Drawing = memo(({ scene, onPick, onPickGround }: Pick<Props, 'scene' | 'onPick' | 'onPickGround'>) => (
  // The labels next to it say everything, so screen readers skip the drawing.
  <svg aria-hidden="true" className={styles.drawing} width={scene.width} height={scene.height} viewBox={scene.viewBox}>
    {scene.grounds.map((ground, turn) => (
      // biome-ignore lint/a11y/noStaticElementInteractions: every ground also has a label that is a real button
      <g
        key={ground.id}
        data-id={ground.id}
        opacity={ground.opacity}
        className={classes(styles.ground, onPickGround && styles.pick)}
        style={{ '--turn': turn }}
        onClick={onPickGround && (() => onPickGround(ground.id))}
      >
        {ground.parts.map((part) => (
          <path key={part.d} d={part.d} fill={part.fill} stroke={part.stroke} strokeWidth={part.width} />
        ))}
        {ground.name.map(({ line, transform }) => (
          <text key={transform} transform={transform} fontSize={ground.text} className={styles.name}>
            {line}
          </text>
        ))}
      </g>
    ))}
    <g className={styles.lines}>
      {scene.lines.map((line) => (
        <Wire key={line.id} line={line} />
      ))}
      {scene.lines
        .filter((line) => line.running)
        .map((line) => (
          <path
            key={line.id}
            d={line.d}
            className={styles.run}
            data-against={line.against || undefined}
            style={{ '--step': line.step }}
          />
        ))}
    </g>
    {scene.buildings.map((building, turn) => (
      // biome-ignore lint/a11y/noStaticElementInteractions: every building also has a label that is a real button
      <g
        key={building.id}
        data-id={building.id}
        className={classes(
          styles.building,
          onPick && styles.pick,
          building.step !== undefined && styles.hit,
          building.hop !== undefined && styles.hop,
        )}
        style={{ '--turn': turn, '--step': building.step ?? building.hop }}
        onClick={onPick && (() => onPick(building.id))}
      >
        {building.parts.map((part, i) => (
          <path
            // biome-ignore lint/suspicious/noArrayIndexKey: the parts of a building never change places
            key={i}
            d={part.d}
            fill={part.fill}
            stroke={part.stroke}
            strokeWidth={part.width}
            className={part.fill === 'none' ? styles.ink : undefined}
            style={part.was && { '--fill': part.was.fill, '--stroke': part.was.stroke }}
          />
        ))}
        {building.icon && (
          <path
            d={building.icon.d}
            transform={building.icon.transform}
            stroke={building.icon.ink}
            className={classes(styles.icon, styles.ink)}
            style={building.icon.was ? { '--stroke': building.icon.was } : undefined}
          />
        )}
      </g>
    ))}
  </svg>
));
Drawing.displayName = 'Drawing';

/** Where a thin line from a label meets it: right above the roof, or at the end that is nearest to that. */
export const stemOf = ({ x, y, width, height, roof }: Scene['labels'][number]) => {
  if (!roof) return undefined;
  const edge = Math.min(14, width / 2);
  return { x1: Math.max(x + edge, Math.min(x + width - edge, roof.x)), y1: y + height, x2: roof.x, y2: roof.y };
};

/** The lines that lead from labels without room next to their building to its roof. */
const Stems = memo(({ scene }: Pick<Props, 'scene'>) => (
  <svg aria-hidden="true" className={styles.stems} width={scene.width} height={scene.height}>
    {scene.labels.map((label) => {
      const stem = stemOf(label);
      return (
        stem && (
          <g key={label.id} data-id={label.id} className={styles.stem}>
            <line {...stem} />
            <circle cx={stem.x2} cy={stem.y2} r={3.5} />
          </g>
        )
      );
    })}
  </svg>
));
Stems.displayName = 'Stems';

const Glyph = ({ d, size }: { readonly d: string; readonly size: number }) => (
  <svg aria-hidden="true" className={styles.glyph} width={size} height={size} viewBox="0 0 24 24">
    <path d={d} />
  </svg>
);

interface InsideProps {
  readonly label: Scene['labels'][number];
  readonly style: Scene['style'];
  readonly icon: string | undefined;
  readonly hidden: boolean;
}

/** The name may be shortened here. Screen readers get all of it from the label of the button, so this is hidden. */
const Inside = ({ label, style, icon, hidden }: InsideProps) => (
  <span className={styles.inside} aria-hidden={hidden || undefined} style={{ gap: style.gap }}>
    {style.icon > 0 && icon && <Glyph d={icon} size={style.font + 3} />}
    <span>{label.name}</span> {label.place && <span className={styles.count}>{label.place}</span>}{' '}
    {label.count && <span className={styles.count}>{label.count}</span>}
  </span>
);

interface TagProps {
  readonly label: Scene['labels'][number];
  readonly style: Scene['style'];
  readonly look: LabelLook | undefined;
  readonly turn: number;
  readonly onPick: ((id: string) => void) | undefined;
}

/** One label. It is a button wherever there is something to pick. */
const Tag = ({ label, style, look, turn, onPick }: TagProps) => {
  const inside = <Inside label={label} style={style} icon={look?.icon} hidden={Boolean(onPick)} />;
  const shared = {
    className: classes(styles.label, look?.step !== undefined && styles.told),
    'data-id': label.id,
    'data-look': look?.look ?? 'plain',
    style: {
      left: label.x,
      top: label.y,
      width: label.width,
      height: label.height,
      fontSize: style.font,
      '--step': look?.step,
      '--turn': turn,
    },
  };
  if (!onPick) return <span {...shared}>{inside}</span>;
  return (
    <button
      type="button"
      {...shared}
      aria-label={look?.spoken}
      aria-pressed={look?.pressed ?? false}
      title={look?.spoken}
      onClick={() => onPick(label.id)}
    >
      {inside}
    </button>
  );
};

/** How close the last map was. A closer one grows out of the place that was clicked, and one further away shrinks. */
let lastDepth = 0;
/** A new map is seen first, and only then the failure spreads on it. */
const SEEN = 200;

const useEntrance = (depth: number | undefined) => {
  const figure = useRef<HTMLElement>(null);
  const [way] = useState(() =>
    depth === undefined || depth === lastDepth ? 'same' : depth > lastDepth ? 'in' : 'out',
  );
  useLayoutEffect(() => {
    const node = figure.current;
    if (!node) return;
    node.style.setProperty('--wait', `${SEEN}ms`);
    const timer = setTimeout(() => node.style.removeProperty('--wait'), 1200);
    return () => clearTimeout(timer);
  }, []);
  useLayoutEffect(() => {
    const [node, click] = [figure.current, recentClick()];
    const room = node?.offsetParent;
    if (!node || !room || !click) return;
    const { left, top } = room.getBoundingClientRect();
    const inside = (at: number, size: number) => Math.max(0, Math.min(size, at));
    const x = inside(click.x - left + room.scrollLeft - node.offsetLeft, node.offsetWidth);
    const y = inside(click.y - top + room.scrollTop - node.offsetTop, node.offsetHeight);
    node.style.transformOrigin = `${x}px ${y}px`;
  }, []);
  useEffect(() => {
    if (depth !== undefined) lastDepth = depth;
  }, [depth]);
  return { figure, way };
};

/** The ID that is under the pointer. A building of the city stands for its district. */
const under = (target: EventTarget, grounds: boolean): string | undefined => {
  const id = target instanceof Element ? target.closest('[data-id]')?.getAttribute('data-id') : undefined;
  return grounds ? id?.split(' ')[0] : (id ?? undefined);
};

/**
 * Lifts what is under the pointer, and dims every line that has nothing to do with it. This happens on every move of a
 * hand, so it changes the elements themselves and does not draw the picture again.
 */
const point = (figure: HTMLElement, id: string | undefined, grounds: boolean) => {
  if (figure.dataset.at === (id ?? '')) return;
  figure.dataset.at = id ?? '';
  for (const node of figure.querySelectorAll<HTMLElement | SVGElement>('[data-id]')) {
    const own = grounds ? node.dataset.id?.split(' ')[0] : node.dataset.id;
    node.toggleAttribute('data-hot', id !== undefined && own === id);
  }
  let any = false;
  for (const wire of figure.querySelectorAll<SVGElement>('[data-from]')) {
    const hot = id !== undefined && (wire.dataset.from === id || wire.dataset.to === id);
    wire.toggleAttribute('data-hot', hot);
    any ||= hot;
  }
  figure.toggleAttribute('data-pointed', any);
};

export const Picture = ({ scene, labels, onPick, onPickGround, title, depth, rise = false }: Props) => {
  const { figure, way } = useEntrance(depth);
  // People read from the top left to the bottom right, and so does the Tab key.
  const ordered = [...scene.labels].sort((a, b) => Math.round(a.y / 48) - Math.round(b.y / 48) || a.x - b.x);
  const turns = new Map(scene.buildings.map((building, turn) => [building.id, turn]));
  const grounds = Boolean(onPickGround);
  const hover = onPick
    ? {
        onPointerOver: ({ target, currentTarget, pointerType }: PointerEvent<HTMLElement>) =>
          pointerType !== 'touch' && point(currentTarget, under(target, grounds), grounds),
        onPointerLeave: ({ currentTarget }: PointerEvent<HTMLElement>) => point(currentTarget, undefined, grounds),
        // Whoever walks through the labels with the Tab key sees the same.
        onFocus: ({ target, currentTarget }: FocusEvent<HTMLElement>) =>
          target.matches(':focus-visible') && point(currentTarget, under(target, grounds), grounds),
        onBlur: ({ currentTarget }: FocusEvent<HTMLElement>) => point(currentTarget, undefined, grounds),
      }
    : {};
  return (
    <figure
      ref={figure}
      className={classes(styles.picture, rise && styles.rise)}
      data-way={way}
      style={{
        width: scene.width,
        height: scene.height,
        '--beat': `${Math.round(scene.beat)}ms`,
        '--gap': `${Math.min(45, Math.round(520 / Math.max(1, scene.buildings.length)))}ms`,
        '--all': scene.buildings.length,
      }}
      aria-label={title}
      {...hover}
    >
      <Drawing scene={scene} onPick={onPick} onPickGround={onPickGround} />
      <Stems scene={scene} />
      {ordered.map((label, i) => (
        <Tag
          key={label.id}
          label={label}
          style={scene.style}
          look={labels?.get(label.id)}
          turn={turns.get(label.id) ?? i}
          onPick={onPick ?? onPickGround}
        />
      ))}
    </figure>
  );
};
