// Looks up icons by the ID of a type or a technology.

import type { Shape } from '../city/building';
import assets from './assets.json';
import technologies from './technologies.json';

const files = import.meta.glob<string>(['./assets/**/*.svg', './technologies/**/*.svg'], {
  query: '?raw',
  import: 'default',
  eager: true,
});

export interface TypeIcon {
  readonly name: string;
  readonly shape: Shape;
  /** The `d` of its path, on a grid of 24 x 24. */
  readonly path: string;
}

const pathOf = (file: string): string => / d="([^"]+)"/.exec(files[`./${file}`] ?? '')?.[1] ?? '';

const types = new Map<string, TypeIcon>(
  assets.map((entry) => [entry.id, { name: entry.name, shape: entry.building as Shape, path: pathOf(entry.file) }]),
);
const badges = new Map(technologies.map((entry) => [entry.id, { name: entry.name, path: pathOf(entry.file) }]));

const UNKNOWN: TypeIcon = types.get('unknown') ?? { name: 'Unknown', shape: 'svc', path: '' };

/** A type that is not in the list gets the icon for unknown. It is never hidden. */
export const typeIcon = (id: string): TypeIcon => types.get(id) ?? UNKNOWN;

export const technologyIcon = (id: string): { readonly name: string; readonly path: string } | undefined =>
  badges.get(id);

export const allTypes = (): readonly { readonly id: string; readonly name: string }[] =>
  assets.filter((entry) => entry.id !== 'unknown').map(({ id, name }) => ({ id, name }));
