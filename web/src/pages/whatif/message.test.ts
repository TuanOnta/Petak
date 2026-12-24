import { describe, expect, it } from 'vitest';
import type { Schemas } from '../../api/client';
import { messageFor } from './message';

const ref = (name: string): Schemas['GroupRef'] => ({
  id: name,
  name,
  type: 'server',
  typeName: 'Server',
  technology: null,
  team: null,
  assets: 1,
  unit: { one: 'server', many: 'servers' },
  missingSince: null,
});
const plan: Schemas['Together'] = {
  assets: [ref('node-03'), ref('node-05')],
  assetCount: 1200,
  groupCount: 3,
  groups: [],
  districts: [],
  crossings: [],
  partlyHosted: [],
  graphVersion: 1,
  syncedAt: null,
  teams: [
    {
      team: { id: 'p', name: 'Payment', channel: '#team-payment' },
      distance: 1,
      assetCount: 1199,
      groupCount: 2,
      groups: [
        { id: 'a', name: 'payment' },
        { id: 'b', name: 'payment-api' },
      ],
    },
    { team: null, distance: 2, assetCount: 1, groupCount: 1, groups: [{ id: 'c', name: 'old-vm' }] },
  ],
};

describe('the message about a maintenance', () => {
  it('says what goes away, and who is affected', () => {
    expect(messageFor(plan)).toBe(
      [
        'We plan to take down node-03 and node-05.',
        '1,200 assets in 1 team are affected while they are away:',
        'Payment (#team-payment): payment, payment-api',
        'No owner: old-vm',
      ].join('\n'),
    );
  });

  it('says so when nobody has to know', () => {
    const quiet = { ...plan, assets: [ref('node-03')], assetCount: 0, groupCount: 0, teams: [] };
    expect(messageFor(quiet)).toBe('We plan to take down node-03.\nNothing else is affected while it is away.');
  });
});
