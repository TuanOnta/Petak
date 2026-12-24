import { describe, expect, it } from 'vitest';
import type { Schemas } from '../../api/client';
import { byReason, isDescribed, islands } from './rows';

const asset = (name: string): Schemas['GroupRef'] => ({
  id: name,
  name,
  type: 'deployment',
  typeName: 'Deployment',
  assets: 2,
  unit: { one: 'pod', many: 'pods' },
});
const clue = (name: string, reason: string, over?: string): Schemas['CallClue'] => ({
  asset: asset(name),
  reason,
  over: over ?? null,
  allowed: true,
});

describe('what software calls', () => {
  it('says a reason once for everything it is about', () => {
    const groups = byReason([
      clue('cart', 'Policy a allows it', 'TCP 80'),
      clue('redis', 'The only Redis in shop'),
      clue('catalog', 'Policy a allows it', 'TCP 80'),
      clue('kafka', 'Policy a allows it', 'TCP 9092'),
    ]);
    expect(groups.map(([why, clues]) => [why, clues.map((one) => one.asset.name)])).toEqual([
      ['Policy a allows it, TCP 80', ['cart', 'catalog']],
      ['The only Redis in shop', ['redis']],
      ['Policy a allows it, TCP 9092', ['kafka']],
    ]);
  });

  it('connects an island once somebody has described it', () => {
    const items = Array.from({ length: 12 }, (_, i) => ({ group: asset(`app-${i}`), holdsAssets: i }));
    const said = new Map([
      ['app-0', { calls: [], nothing: true }],
      ['app-1', { calls: [{ edge: 'e', id: 'kafka', name: 'kafka' }], nothing: false }],
      // Everything that was said about it was taken back.
      ['app-2', { calls: [], nothing: false }],
    ]);
    const scene = islands(items, said, 0.3);
    // Eight islands around the town, which has two of its four houses so far.
    expect(scene.buildings).toHaveLength(8 + 2);
    expect([0, 0.01, 1].map((share) => islands([], new Map(), share).buildings.length)).toEqual([0, 1, 4]);
    expect(scene.lines.map((line) => line.id)).toEqual(['app-0', 'app-1']);
    expect(new Set(scene.grounds.map(({ x, y }) => `${x} ${y}`)).size).toBe(9);
    expect([said.get('app-0'), said.get('app-2'), undefined].map(isDescribed)).toEqual([true, false, false]);
  });
});
