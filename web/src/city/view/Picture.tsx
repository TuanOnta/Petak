// Shows a scene. It only draws what the engine worked out.

import { memo } from 'react';
import type { Scene } from '../scene';
import styles from './Picture.module.css';

export interface LabelLook {
  /** What a screen reader says. */
  readonly spoken: string;
  readonly look: 'plain' | 'affected' | 'selected' | 'nobody' | 'missing' | 'paper';
  /** The `d` of the icon, on a grid of 24 x 24. */
  readonly icon: string;
  /** An extra mark after the name, such as the technology. */
  readonly badge?: string | undefined;
  readonly pressed?: boolean;
}

interface Props {
  readonly scene: Scene;
  readonly labels?: ReadonlyMap<string, LabelLook>;
  readonly onPick?: ((id: string) => void) | undefined;
  readonly onPickGround?: ((id: string) => void) | undefined;
  /** What the whole picture shows. */
  readonly title: string;
}

const Drawing = memo(({ scene, onPick, onPickGround }: Pick<Props, 'scene' | 'onPick' | 'onPickGround'>) => (
  // The labels next to it say everything, so screen readers skip the drawing.
  <svg aria-hidden="true" className={styles.drawing} width={scene.width} height={scene.height} viewBox={scene.viewBox}>
    {scene.grounds.map((ground) => (
      // biome-ignore lint/a11y/noStaticElementInteractions: every ground also has a label that is a real button
      <g
        key={ground.id}
        opacity={ground.opacity}
        className={onPickGround ? styles.pick : undefined}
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
    {scene.lines.map((line) => (
      <path
        key={line.id}
        d={line.d}
        stroke={line.colour}
        strokeWidth={line.width}
        opacity={line.opacity}
        className={styles.line}
      />
    ))}
    {scene.lines
      .filter((line) => line.running)
      .map((line) => (
        <path key={line.id} d={line.d} className={styles.run} />
      ))}
    {scene.buildings.map((building) => (
      // biome-ignore lint/a11y/noStaticElementInteractions: every building also has a label that is a real button
      <g key={building.id} className={onPick ? styles.pick : undefined} onClick={onPick && (() => onPick(building.id))}>
        {building.parts.map((part, i) => (
          // biome-ignore lint/suspicious/noArrayIndexKey: the parts of a building never change places
          <path key={i} d={part.d} fill={part.fill} stroke={part.stroke} strokeWidth={part.width} />
        ))}
        {building.icon && (
          <path
            d={building.icon.d}
            transform={building.icon.transform}
            stroke={building.icon.ink}
            className={styles.icon}
          />
        )}
      </g>
    ))}
  </svg>
));
Drawing.displayName = 'Drawing';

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
    <span>{label.name}</span> {label.count && <span className={styles.count}>{label.count}</span>}
  </span>
);

interface TagProps {
  readonly label: Scene['labels'][number];
  readonly style: Scene['style'];
  readonly look: LabelLook | undefined;
  readonly onPick: ((id: string) => void) | undefined;
}

/** One label. It is a button wherever there is something to pick. */
const Tag = ({ label, style, look, onPick }: TagProps) => {
  const inside = <Inside label={label} style={style} icon={look?.icon} hidden={Boolean(onPick)} />;
  const shared = {
    className: styles.label,
    'data-look': look?.look ?? 'plain',
    style: { left: label.x, top: label.y, width: label.width, height: label.height, fontSize: style.font },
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

export const Picture = ({ scene, labels, onPick, onPickGround, title }: Props) => {
  // People read from the top left to the bottom right, and so does the Tab key.
  const ordered = [...scene.labels].sort((a, b) => Math.round(a.y / 48) - Math.round(b.y / 48) || a.x - b.x);
  return (
    <figure className={styles.picture} style={{ width: scene.width, height: scene.height }} aria-label={title}>
      <Drawing scene={scene} onPick={onPick} onPickGround={onPickGround} />
      {ordered.map((label) => (
        <Tag
          key={label.id}
          label={label}
          style={scene.style}
          look={labels?.get(label.id)}
          onPick={onPick ?? onPickGround}
        />
      ))}
    </figure>
  );
};
