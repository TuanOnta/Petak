// Messy maps that nobody arranged by hand, to find out how the layout copes.

import type { LayoutInput } from './types';

const WORDS = [
  'api',
  'batch',
  'cache',
  'db',
  'events',
  'gateway',
  'jobs',
  'ledger',
  'mail',
  'orders',
  'price',
  'queue',
  'search',
  'stock',
  'users',
  'web',
];
const TEAMS = [
  'Billing',
  'Catalog',
  'Data',
  'Growth',
  'Identity',
  'Internal tools',
  'Mobile',
  'No owner',
  'Payments',
  'Platform',
  'Search',
];

const dice = (seed: number) => {
  let state = seed;
  return (end: number) => {
    state = (Math.imul(state, 1103515245) + 12345) & 0x7fffffff;
    return Math.floor((state / 0x80000000) * end);
  };
};

/** Between 2 and 40 buildings in up to 9 teams. Some have hubs, some have loops, and some are nearly empty. */
export const messy = (seed: number): LayoutInput => {
  const roll = dice(seed * 7919 + 17);
  const size = 2 + roll(39);
  const teams = 1 + roll(9);
  const main = roll(teams);
  const districts = Array.from({ length: teams }, (_, i) => ({
    id: `t${i}`,
    name: TEAMS[(i + seed) % TEAMS.length] ?? 'Team',
  }));
  const buildings = Array.from({ length: size }, (_, i) => {
    const long = roll(12) === 0 ? '-with-a-very-long-name-that-fits-nowhere' : '';
    const name = `${WORDS[roll(WORDS.length)]}-${WORDS[roll(WORDS.length)]}${long}-${i}`;
    // Half of them belong to the team that the view is about.
    return { id: name, district: `t${roll(2) === 0 ? main : roll(teams)}` };
  });
  const lines = new Map<string, LayoutInput['lines'][number]>();
  const hub = roll(size);
  const count = Math.floor(size * (0.6 + roll(12) / 10));
  for (let i = 0; i < count; i++) {
    let [a, b] = [roll(size), roll(size)];
    if (roll(4) === 0) b = hub;
    // Mostly from earlier to later. Now and then the other way, which can close a loop.
    if (a > b && roll(12) !== 0) [a, b] = [b, a];
    const [from, to] = [buildings[a]?.id, buildings[b]?.id];
    if (!from || !to || a === b) continue;
    const lanes = roll(3) === 0 ? ['checkout', 'refund'].slice(0, 1 + roll(2)) : [''];
    lines.set(`${from} ${to}`, { from, to, lanes });
  }
  return {
    districts: districts.filter(({ id }) => buildings.some((one) => one.district === id)),
    buildings,
    lines: [...lines.values()],
  };
};

/** As much as a map can ever hold: 40 buildings of 21 teams, where nearly everything calls nearly everything. */
export const crowded = (seed: number): LayoutInput => {
  const roll = dice(seed * 6007 + 5);
  const buildings = Array.from({ length: 40 }, (_, i) => ({
    id: `${WORDS[roll(WORDS.length)]}-${i}`,
    district: `t${i < 20 ? 0 : i - 19}`,
  }));
  const lines = new Map<string, LayoutInput['lines'][number]>();
  while (lines.size < 380) {
    const [a, b] = [roll(40), roll(40)];
    const [from, to] = [buildings[Math.min(a, b)]?.id, buildings[Math.max(a, b)]?.id];
    if (from && to && a !== b) lines.set(`${from} ${to}`, { from, to, lanes: [''] });
  }
  return {
    districts: Array.from({ length: 21 }, (_, i) => ({ id: `t${i}`, name: `Team ${i}` })),
    buildings,
    lines: [...lines.values()],
  };
};
