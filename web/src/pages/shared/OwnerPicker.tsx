// Chooses a team.

import { useQuery } from '@tanstack/react-query';
import { useState } from 'react';
import { queries } from '../../api/queries';
import { type Option, Picker } from '../../ui/Picker';
import { ui } from '../../ui/parts';

interface Props {
  readonly label: string;
  /** Comes first in the list. */
  readonly suggested?: string | undefined;
  /** One more choice at the end, such as letting the rules decide. */
  readonly extra?: Option | undefined;
  readonly onPick: (team: Option) => void;
  readonly onClose: () => void;
}

export const OwnerPicker = ({ label, suggested, extra, onPick, onClose }: Props) => {
  const teams = useQuery(queries.teams());
  const [text, setText] = useState('');
  const words = text
    .toLowerCase()
    .split(/[\s-]+/)
    .filter(Boolean);
  const options: Option[] = (teams.data?.items ?? [])
    .filter((team) => words.every((word) => team.name.toLowerCase().includes(word)))
    .sort((a, b) => Number(b.id === suggested) - Number(a.id === suggested))
    .slice(0, 6)
    .map((team) => ({
      id: team.id,
      name: team.name,
      end: team.id === suggested ? <span className={ui.sub}>Suggested</span> : undefined,
    }));
  return (
    <div style={{ display: 'flex', flexDirection: 'column', gap: 6 }}>
      <Picker
        label={label}
        placeholder="Find a team"
        text={text}
        onText={setText}
        options={extra && words.length === 0 ? [...options, extra] : options}
        open
        onPick={onPick}
        onClose={onClose}
        autoFocus
        note={teams.isSuccess && options.length === 0 && <p className={ui.sub}>No team by that name.</p>}
      />
    </div>
  );
};
