import { expect, it } from 'vitest';
import { freeName } from './names';

it('never offers a name that another source has', () => {
  expect(freeName('servers', [])).toBe('servers');
  expect(freeName('servers', ['servers'])).toBe('servers (2)');
  expect(freeName('servers', ['servers', 'servers (2)', 'servers (4)'])).toBe('servers (3)');
  expect(freeName('  ', [])).toBe('Servers');
  expect(freeName('x'.repeat(200), ['x'.repeat(74)])).toHaveLength(78);
});
