import { describe, expect, it } from 'vitest';
import { readOnly } from './only';

describe('the only cluster that somebody wants to see', () => {
  it('is found between other cookies', () => {
    expect(readOnly('')).toBe('');
    expect(readOnly('theme=dark; petak_only=0191-ab; other=1')).toBe('0191-ab');
    expect(readOnly('petak_only=')).toBe('');
    expect(readOnly('not_petak_only=1')).toBe('');
  });
});
