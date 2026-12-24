import { expect, it } from 'vitest';
import { forget, lately, remember, type Visited } from './visited';

const asset = (id: string, team = 't'): Visited => ({ id, name: id, type: 'service', sub: '', team });

it('keeps the last ones, each one once, the newest first', () => {
  for (const id of ['a', 'b', 'c', 'a', 'd', 'e', 'f', 'g']) remember(asset(id));
  expect(lately().map(({ id }) => id)).toEqual(['g', 'f', 'e', 'd', 'a', 'c']);
  remember(asset('a', 'another view'));
  expect(lately()[0]?.team).toBe('another view');
  forget();
  expect(lately()).toEqual([]);
});
