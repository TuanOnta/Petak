// Says that the map is old, because a collector has stopped. A cluster that fails takes its collector with it, so this
// shows up exactly when people look at the map.

import { useQuery } from '@tanstack/react-query';
import { Link } from '@tanstack/react-router';
import { queries } from '../../api/queries';
import { Icon } from '../../ui/Icon';
import { count, span } from '../../ui/words';
import styles from './Quiet.module.css';

/** About one source, or about all of them. */
export const Quiet = ({ source }: { source?: string }) => {
  const quiet = (useQuery(queries.sources()).data?.items ?? []).filter(
    (one) => one.quietSince && (source === undefined || one.id === source),
  );
  const [first] = quiet;
  if (!first?.quietSince) return null;
  const who = quiet.length === 1 ? first.name : count(quiet.length, 'source');
  // The one that has been quiet for the longest time.
  const since = quiet.map((one) => one.quietSince ?? '').sort()[0] ?? first.quietSince;
  return (
    <p className={styles.quiet} role="status">
      <Icon name="clock" />
      <span>
        {who} {quiet.length === 1 ? 'has' : 'have'} sent nothing for {span(since)}. This is how it looked before.{' '}
        <Link to="/manage/sources">See sources</Link>
      </span>
    </p>
  );
};
