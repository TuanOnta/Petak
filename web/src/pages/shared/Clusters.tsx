// One cluster or all of them. This only shows up when there are several.

import { useQuery } from '@tanstack/react-query';
import { useOnly } from '../../api/only';
import { queries, showOnly } from '../../api/queries';
import { Icon } from '../../ui/Icon';
import styles from './Shell.module.css';

const useClusters = () => {
  const all = (useQuery(queries.sources()).data?.items ?? []).filter((source) => source.kind === 'kubernetes');
  const only = useOnly();
  return { all, chosen: all.length > 1 ? all.find((source) => source.id === only) : undefined };
};

/** The name of the only cluster that is shown. */
export const useOnlyName = (): string | undefined => useClusters().chosen?.name;

/** In the menu, so that it is in view on every page. */
export const Clusters = () => {
  const { all, chosen } = useClusters();
  if (all.length < 2) return null;
  return (
    <label className={`${styles.item} ${styles.clusters}`} data-on={chosen ? 'yes' : undefined}>
      <Icon name="layers" size={24} weight={1.9} />
      <span className={styles.which}>{chosen?.name ?? 'All clusters'}</span>
      <select
        aria-label="Show only one cluster"
        value={chosen?.id ?? ''}
        onChange={(event) => void showOnly(event.target.value)}
      >
        <option value="">All clusters</option>
        {all.map((source) => (
          <option key={source.id} value={source.id}>
            {source.name}
          </option>
        ))}
      </select>
    </label>
  );
};

/** Says next to the numbers that they are not about everything. */
export const OnlyHere = () => {
  const name = useOnlyName();
  if (!name) return null;
  return (
    <p className={styles.only}>
      <span>
        Only <strong>{name}</strong>
      </span>
      <button type="button" onClick={() => void showOnly('')}>
        See all clusters
      </button>
    </p>
  );
};
