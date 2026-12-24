// Five weeks of changes as a small city: one row for every week, and one tower for every day.

export interface Day {
  /** Such as `2026-12-24`, on the clock of the reader. */
  readonly day: string;
  readonly changes: number;
  /** Monday is 0. */
  readonly column: number;
  /** The oldest week is 0. */
  readonly row: number;
}

export const WEEKS = 5;
/** Days with this many changes or more are as high as a tower gets, unless another day has even more. */
const MANY = 9;
export const HIGHEST = 54;
const LOWEST = 9;

const two = (n: number): string => String(n).padStart(2, '0');
/** The day of a moment, on the clock of the reader. */
export const dayOf = (time: Date): string => `${time.getFullYear()}-${two(time.getMonth() + 1)}-${two(time.getDate())}`;

/** When a day starts, and so many days after it. */
export const startOf = (day: string, later = 0): Date | undefined => {
  const [, year, month, date] = /^(\d{4})-(\d{2})-(\d{2})$/.exec(day) ?? [];
  if (!year || !month || !date) return undefined;
  const start = new Date(Number(year), Number(month) - 1, Number(date) + later);
  return later > 0 || dayOf(start) === day ? start : undefined;
};

/** Every day from the Monday four weeks ago until today. */
export const daysUntil = (now: Date, counts: ReadonlyMap<string, number>): Day[] => {
  const today = (now.getDay() + 6) % 7;
  return Array.from({ length: (WEEKS - 1) * 7 + today + 1 }, (_, i) => {
    const back = (WEEKS - 1) * 7 + today - i;
    const day = dayOf(new Date(now.getFullYear(), now.getMonth(), now.getDate() - back));
    return { day, changes: counts.get(day) ?? 0, column: i % 7, row: Math.floor(i / 7) };
  });
};

/** One change more matters on a quiet day, and not on a busy one. */
export const heightsOf = (days: readonly Day[]): number[] => {
  const most = Math.max(MANY, ...days.map((day) => day.changes));
  return days.map(({ changes }) => (changes === 0 ? 0 : LOWEST + (HIGHEST - LOWEST) * Math.sqrt(changes / most)));
};
