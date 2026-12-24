import { describe, expect, it } from 'vitest';
import { looking, lookOf } from './looks';

describe('what a rule looks at', () => {
  it('tells the label of a namespace from the label of an asset', () => {
    for (const [look, label, rule] of [
      ['place', 'team', { field: 'label', labelKey: 'namespace/team' }],
      ['label', 'team', { field: 'label', labelKey: 'team' }],
      ['place', '', { field: 'label', labelKey: 'namespace/' }],
      ['label', 'app.kubernetes.io/name', { field: 'label', labelKey: 'app.kubernetes.io/name' }],
    ] as const) {
      expect(lookOf(rule)).toEqual({ look, label });
      expect(looking(look, label)).toEqual(rule);
    }
    expect(lookOf({ field: 'type', labelKey: null })).toEqual({ look: 'type', label: '' });
    // The label is forgotten when a rule looks at something else.
    expect(looking('type', 'team')).toEqual({ field: 'type', labelKey: null });
  });
});
