import { place } from './place';
import { route } from './route';
import type { Layout, LayoutInput } from './types';

/** Roughly how wide a name is, for a text of size 1. Wide enough for the boldest weight of the font. */
export const nameWidth = (name: string): number => Math.max(1, [...name].length) * 0.6;

/** The room for a map on a usual screen, in pixels. It only decides how large names are written. */
const USUAL_WIDTH = 960;

/** Finds a place for every building and a way for every line. The same input always gives the same map. */
export const layout = (input: LayoutInput): Layout => {
  // The order of the input must not matter, so it is sorted first.
  const sorted: LayoutInput = {
    districts: [...input.districts].sort((a, b) => (a.name < b.name ? -1 : a.name > b.name ? 1 : a.id < b.id ? -1 : 1)),
    buildings: [...input.buildings].sort((a, b) => (a.id < b.id ? -1 : 1)),
    lines: [...input.lines].sort((a, b) => (a.from + a.to < b.from + b.to ? -1 : 1)),
  };
  const { cells, backwards } = place(sorted);
  const first = route(sorted, cells, backwards, nameWidth, 0);
  // A large map is shown small, so the names on its ground have to be larger to stay readable.
  const width = Math.max(0, ...first.grounds.map((ground) => ground.x + ground.width));
  const depth = Math.max(0, ...first.grounds.map((ground) => ground.y + ground.depth));
  const scale = Math.min(1.35, USUAL_WIDTH / (0.866 * (width + depth)));
  return route(sorted, cells, backwards, nameWidth, Math.min(27, 12.5 / scale));
};

export type { Cell, Ground, InputBuilding, InputLine, Lane, Layout, LayoutInput } from './types';
export { SIZE } from './types';
