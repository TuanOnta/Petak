// When it changed: a small city with one tower for every day. The most recent week stands in front.

import { useQuery } from '@tanstack/react-query';
import { type KeyboardEvent, useEffect, useMemo, useState } from 'react';
import { queries } from '../../api/queries';
import { box, flat, project, SLAB, solid, type Tone } from '../../city/iso';
import { AFFECTED, DISTRICT, NORMAL } from '../../city/palette';
import { ui } from '../../ui/parts';
import { count, dayName } from '../../ui/words';
import styles from './Skyline.module.css';
import { type Day, daysUntil, HIGHEST, heightsOf, startOf, WEEKS } from './weeks';

const STEP = 31;
const SIDE = 22;
const EDGE = 9;
const NAMES = 20;
const WIDTH = 7 * STEP + 2 * EDGE - (STEP - SIDE);
const DEPTH = WEEKS * STEP + 2 * EDGE - (STEP - SIDE) + NAMES;
const ALOFT = 26;

const QUIET: Omit<Tone, 'ink'> = { top: '#7d67f8', left: '#7d67f8', right: '#7d67f8' };
const LETTERS = ['M', 'T', 'W', 'T', 'F', 'S', 'S'];

/** A tower that is as high as it gets. It sinks into the ground until it has its height, and the ground hides the rest. */
const towerOf = (tone: Tone) => solid(box(0, 0, SIDE, SIDE), 0, HIGHEST, tone);
const TOWER = towerOf(NORMAL);
const CHOSEN = towerOf(AFFECTED);
const FLOOR = solid(box(0, 0, SIDE, SIDE), 0, 0.5, QUIET);

/** Everything above the front edges of the place where a tower stands. */
const ABOVE = (() => {
  const [left, front, right] = [project(0, SIDE), project(SIDE, SIDE), project(SIDE, 0)];
  const top = -HIGHEST - 40;
  return `M${left.x} ${top}L${left.x} ${left.y}L${front.x} ${front.y}L${right.x} ${right.y}L${right.x} ${top}Z`;
})();

const placeOf = ({ column, row }: Day) => project(EDGE + column * STEP, EDGE + row * STEP, SLAB);

export const said = ({ day, changes }: Day): string => {
  const start = startOf(day);
  return `${start ? dayName(start.toISOString()) : day}: ${changes === 0 ? 'nothing' : count(changes, 'change')}`;
};

interface Props {
  readonly q: string;
  readonly team: string;
  /** Only this day is shown in the list. */
  readonly chosen: string | undefined;
  readonly onChoose: (day: string | undefined) => void;
}

/** The towers grow once in a visit. After that, nobody has to wait for them again. */
let grown = false;
const GROWING = 1000;

export const Skyline = ({ q, team, chosen, onChoose }: Props) => {
  const answer = useQuery(queries.changeDays({ q, ...(team ? { team } : {}) })).data;
  const days = useMemo(
    () => daysUntil(new Date(), new Map(answer?.items.map((one) => [one.day, one.changes]))),
    [answer],
  );
  const heights = heightsOf(days);
  const [isNew, setIsNew] = useState(!grown);
  const isThere = answer !== undefined;
  useEffect(() => {
    if (!isThere) return;
    grown = true;
    // From now on, a change of the height does not wait for its turn.
    const timer = setTimeout(() => setIsNew(false), GROWING);
    return () => clearTimeout(timer);
  }, [isThere]);
  const [hand, setHand] = useState<string>();
  const last = days.length - 1;
  const at = days.findIndex((day) => day.day === (hand ?? chosen));
  const shown = days[at];
  if (!answer) return null;

  const [back, left, right] = [project(0, 0, SLAB + ALOFT), project(0, DEPTH), project(WIDTH, 0)];
  const front = project(WIDTH, DEPTH);
  const move = (event: KeyboardEvent) => {
    const from = at < 0 ? last : at;
    const to = {
      ArrowLeft: from - 1,
      ArrowRight: from + 1,
      ArrowUp: from - 7,
      ArrowDown: from + 7,
      Home: 0,
      End: last,
    }[event.key];
    if (to !== undefined) {
      event.preventDefault();
      setHand(days[Math.max(0, Math.min(last, to))]?.day);
    } else if (event.key === 'Enter' || event.key === ' ') {
      event.preventDefault();
      const day = (shown ?? days[last])?.day;
      onChoose(day === chosen ? undefined : day);
    } else if (event.key === 'Escape' && chosen) onChoose(undefined);
  };
  return (
    <section className={styles.skyline} aria-label="When it changed">
      {/* One stop for the Tab key, and the arrows walk from day to day. */}
      <div
        role="slider"
        tabIndex={0}
        aria-label="Day"
        aria-valuemin={1}
        aria-valuemax={days.length}
        aria-valuenow={(at < 0 ? last : at) + 1}
        aria-valuetext={said(shown ?? days[last] ?? { day: '', changes: 0, column: 0, row: 0 })}
        className={styles.city}
        data-new={isNew || undefined}
        onKeyDown={move}
        onBlur={() => setHand(undefined)}
        onPointerLeave={() => setHand(undefined)}
      >
        <svg
          aria-hidden="true"
          viewBox={[left.x - 2, back.y - 2, right.x - left.x + 4, front.y - back.y + 4]
            .map((n) => n.toFixed(1))
            .join(' ')}
        >
          <clipPath id="above-the-ground">
            <path d={ABOVE} />
          </clipPath>
          {solid(box(0, 0, WIDTH, DEPTH), 0, SLAB, DISTRICT).map((part) => (
            <path key={part.d} d={part.d} fill={part.fill} stroke={part.stroke} strokeWidth={part.width} />
          ))}
          {LETTERS.map((letter, column) => (
            <text
              // biome-ignore lint/suspicious/noArrayIndexKey: the days of a week never change places
              key={column}
              className={styles.letter}
              transform={flat(EDGE + column * STEP + SIDE / 2, DEPTH - 8, SLAB)}
            >
              {letter}
            </text>
          ))}
          {days.map((day, turn) => {
            const { x, y } = placeOf(day);
            const height = heights[turn] ?? 0;
            const on = day.day === chosen;
            return (
              // biome-ignore lint/a11y/noStaticElementInteractions: the arrows and Enter do the same
              <g
                key={day.day}
                transform={`translate(${x.toFixed(1)} ${y.toFixed(1)})`}
                className={styles.day}
                data-hot={day === shown || undefined}
                data-on={on || undefined}
                onPointerEnter={() => setHand(day.day)}
                onClick={() => onChoose(on ? undefined : day.day)}
              >
                {FLOOR.map((part) => (
                  <path key={part.d} d={part.d} fill={on && height === 0 ? AFFECTED.top : part.fill} />
                ))}
                <g clipPath="url(#above-the-ground)">
                  <g
                    className={styles.tower}
                    style={{ '--down': `${(HIGHEST - height).toFixed(1)}px`, '--turn': turn }}
                  >
                    {height > 0 &&
                      (on ? CHOSEN : TOWER).map((part) => (
                        <path key={part.d} d={part.d} fill={part.fill} stroke={part.stroke} strokeWidth={part.width} />
                      ))}
                  </g>
                </g>
                {/* The whole place can be clicked, not only the tower on it. */}
                <path d={ABOVE} className={styles.area} />
              </g>
            );
          })}
        </svg>
      </div>
      <p className={ui.sub} aria-hidden="true">
        {shown ? said(shown) : 'The last five weeks. Click a day to see only that.'}
      </p>
    </section>
  );
};
