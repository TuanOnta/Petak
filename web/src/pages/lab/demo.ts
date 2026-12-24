// The demo company from the fixtures as team maps. Only for the test page: the real pages ask the server.

import world from '../../../../fixtures/demo/world.json';
import type { TeamMap } from '../../city/team';
import { NOBODY } from '../../city/team';

const flows = ['Checkout', 'Payment', 'Refund', 'Search'].map((name, color) => ({ id: name, color }));

const affected = (start: string): Set<string> => {
  const found = new Set<string>();
  const open = [start];
  for (let name = open.pop(); name !== undefined; name = open.pop()) {
    for (const { from, to } of world.edges) {
      if (to === name && !found.has(from) && from !== start) {
        found.add(from);
        open.push(from);
      }
    }
  }
  return found;
};

export const demoTeams = [
  ...world.teams.map((team) => ({ id: team.id, name: team.name })),
  { id: NOBODY, name: 'No owner' },
];

export const demoMap = (team: string, selected?: string): TeamMap => {
  const home = new Map(world.groups.map((group) => [group.name, group.team ?? NOBODY]));
  const shown = new Set<string>();
  for (const [name, owner] of home) if (owner === team) shown.add(name);
  for (const { from, to } of world.edges) {
    if (home.get(from) === team) shown.add(to);
    if (home.get(to) === team) shown.add(from);
  }
  const hit = selected ? affected(selected) : new Set<string>();
  return {
    flows,
    districts: demoTeams.filter(({ id }) => [...shown].some((name) => home.get(name) === id)),
    buildings: world.groups
      .filter((group) => shown.has(group.name))
      .map((group) => ({
        id: group.name,
        name: group.name,
        type: group.type,
        district: group.team ?? NOBODY,
        assets: group.members,
        affectedGroups: affected(group.name).size,
        state: group.name === selected ? 'selected' : hit.has(group.name) ? 'affected' : 'normal',
      })),
    lines: world.edges
      .filter(({ from, to }) => shown.has(from) && shown.has(to))
      .map(({ from, to, flows: names }) => {
        const known = names.filter((name) => flows.some((flow) => flow.id === name));
        const lanes: (string | null)[] = known.length > 0 ? known : [null];
        const on = hit.has(from) && (hit.has(to) || to === selected);
        return { from, to, lanes: lanes.map((flowId) => ({ flowId, affected: on })) };
      }),
  };
};
