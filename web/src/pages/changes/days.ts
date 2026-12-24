// Puts changes into days.

import type { Schemas } from '../../api/client';
import { dayName } from '../../ui/words';

type Change = Schemas['Change'];

/** Something is gone. Everything else is only new. */
export const isLoss = ({ kind }: Pick<Change, 'kind'>): boolean =>
  kind === 'asset_missing' || kind === 'members_missing';

/** Changes of the same day together, in the order in which they came. */
export const byDay = (changes: readonly Change[], now = new Date()): { day: string; changes: Change[] }[] => {
  const days: { day: string; changes: Change[] }[] = [];
  for (const change of changes) {
    const day = dayName(change.at, now);
    const last = days.at(-1);
    if (last?.day === day) last.changes.push(change);
    else days.push({ day, changes: [change] });
  }
  return days;
};
