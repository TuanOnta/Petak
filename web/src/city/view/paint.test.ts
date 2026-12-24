import { expect, it } from 'vitest';
import { flat } from '../iso';
import { steps } from './paint';

it('reads the transforms that the engine writes', () => {
  expect(steps(`${flat(0, 0, 14, 2)} translate(-12 -12)`)).toEqual([
    { name: 'matrix', numbers: [1.732, 1, -1.732, 1, 0, -14] },
    { name: 'translate', numbers: [-12, -12] },
  ]);
});
