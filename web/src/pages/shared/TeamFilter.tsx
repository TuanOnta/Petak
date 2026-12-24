// Chooses whose assets a list shows.

import { useQuery } from '@tanstack/react-query';
import { queries } from '../../api/queries';
import { NOBODY } from '../../city/team';
import { ui } from '../../ui/parts';

export const TeamFilter = ({ team, onPick }: { team: string; onPick: (team: string) => void }) => {
  const teams = useQuery(queries.teams()).data?.items ?? [];
  return (
    <select
      className={ui.input}
      style={{ flex: '0 0 200px', width: 200 }}
      aria-label="Whose assets"
      value={team}
      onChange={(event) => onPick(event.target.value)}
    >
      <option value="">All teams</option>
      {teams.map((one) => (
        <option key={one.id} value={one.id}>
          {one.name}
        </option>
      ))}
      <option value={NOBODY}>No owner</option>
    </select>
  );
};
