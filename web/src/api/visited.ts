// What someone looked at lately, to go back to it quickly. It is only in memory: names of assets must not stay on a
// computer after the person has left.

export interface Visited {
  readonly id: string;
  readonly name: string;
  readonly type: string;
  readonly sub: string;
  /** The view it was looked at in. */
  readonly team: string;
}

const MOST = 6;
let visited: readonly Visited[] = [];

export const lately = (): readonly Visited[] => visited;

export const remember = (one: Visited): void => {
  visited = [one, ...visited.filter(({ id }) => id !== one.id)].slice(0, MOST);
};

export const forget = (): void => {
  visited = [];
};
