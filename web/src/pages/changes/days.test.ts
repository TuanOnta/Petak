import { describe, expect, it } from 'vitest';
import type { Schemas } from '../../api/client';
import { byDay, isLoss } from './days';

const now = new Date(2026, 11, 24, 12, 0);
const change = (id: number, at: Date): Schemas['Change'] => ({
  id,
  at: at.toISOString(),
  kind: 'asset_added',
  text: `change ${id}`,
  assetId: String(id),
  type: 'service',
  team: null,
  view: { teamId: null, name: 'No owner' },
});

describe('changes', () => {
  it('puts the ones of a day together, and keeps their order', () => {
    const days = byDay(
      [
        change(5, new Date(2026, 11, 24, 9, 0)),
        change(4, new Date(2026, 11, 24, 0, 5)),
        change(3, new Date(2026, 11, 23, 23, 59)),
        change(2, new Date(2026, 11, 19, 8, 0)),
        change(1, new Date(2026, 10, 2, 8, 0)),
      ],
      now,
    );
    expect(days.map(({ day }) => day)).toEqual(['Today', 'Yesterday', 'Saturday, 19 December', 'Monday, 2 November']);
    expect(days[0]?.changes.map(({ id }) => id)).toEqual([5, 4]);
  });

  it('marks only what is gone', () => {
    expect(isLoss({ kind: 'members_missing' })).toBe(true);
    expect(isLoss({ kind: 'edge_added' })).toBe(false);
  });
});
