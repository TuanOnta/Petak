// The message for the teams that have to know about a maintenance.

import type { Schemas } from '../../api/client';
import { and, count, few, fullName } from '../../ui/words';

type Together = Schemas['Together'];

export const messageFor = (plan: Together, only?: string): string => {
  const names = plan.assets.map(fullName);
  const away = names.length === 1 ? 'it is' : 'they are';
  const start = `We plan to take down ${and(names)}.`;
  if (plan.groupCount === 0) return `${start}\nNothing else is affected while ${away} away.`;
  const teams = plan.teams.filter((one) => one.team).length;
  const where = (teams > 0 ? ` in ${count(teams, 'team')}` : '') + (only ? `, counting only ${only},` : '');
  const lines = plan.teams.map((one) => {
    const list = few(
      one.groups.map((group) => group.name),
      12,
      one.groupCount,
    );
    if (!one.team) return `No owner: ${list}`;
    return `${one.team.name}${one.team.channel ? ` (${one.team.channel})` : ''}: ${list}`;
  });
  const affected = `${count(plan.assetCount, 'asset')}${where} ${plan.assetCount === 1 ? 'is' : 'are'} affected`;
  return [start, `${affected} while ${away} away:`, ...lines].join('\n');
};
