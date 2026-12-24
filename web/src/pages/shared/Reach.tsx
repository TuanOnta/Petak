// Where to reach a team. One click leads there, when somebody has said where that is.

import type { Schemas } from '../../api/client';
import styles from './Reach.module.css';

type Team = Pick<Schemas['TeamRef'], 'channel' | 'link'>;

export const isReachable = (team: Team | null | undefined): team is Team => Boolean(team?.channel || team?.link);

/** Opens in a tab of its own, and does not tell the other site where people come from. */
export const Reach = ({ team: { channel, link } }: { team: Team }) =>
  link ? (
    <a href={link} target="_blank" rel="noopener noreferrer" className={styles.reach}>
      {channel ?? link.replace(/^https?:\/\//, '')}
    </a>
  ) : (
    channel
  );
