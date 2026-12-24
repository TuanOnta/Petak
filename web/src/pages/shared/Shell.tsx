// The menu on the left, and the page next to it.

import { useQuery } from '@tanstack/react-query';
import { Link, Outlet, useRouterState } from '@tanstack/react-router';
import { useEffect, useState } from 'react';
import { queries } from '../../api/queries';
import { Icon, type IconName } from '../../ui/Icon';
import { ago } from '../../ui/words';
import { Clusters } from './Clusters';
import { Jump } from './Jump';
import styles from './Shell.module.css';

const Item = ({
  to,
  icon,
  active,
  children,
  note,
}: {
  to: string;
  icon: IconName;
  active: boolean;
  children: string;
  note?: string | undefined;
}) => (
  <Link to={to} className={styles.item} aria-current={active ? 'page' : undefined}>
    <span className={styles.glyph}>
      <Icon name={icon} size={24} weight={1.9} />
      {note && <span className={styles.dot} title={note} role="img" aria-label={note} />}
    </span>
    {children}
  </Link>
);

/** When the last sync finished. The words change by themselves as time passes. */
const Synced = ({ at, known }: { at: string | undefined; known: boolean }) => {
  const [, tick] = useState(0);
  useEffect(() => {
    const timer = setInterval(() => tick((n) => n + 1), 20_000);
    return () => clearInterval(timer);
  }, []);
  return (
    <p className={styles.synced}>
      {at ? (
        <>
          Synced
          <br />
          {ago(at)}
        </>
      ) : (
        known && 'Not synced yet'
      )}
    </p>
  );
};

export const Shell = () => {
  const path = useRouterState({ select: (state) => state.location.pathname });
  const answer = useQuery(queries.sources()).data;
  const sources = answer?.items ?? [];
  const finished = sources.flatMap((source) => {
    const run = source.lastRun;
    return run?.finishedAt && run.state !== 'failed' ? [run.finishedAt] : [];
  });
  const trouble = sources.some(
    (source) => source.quietSince || source.lastRun?.state === 'failed' || source.lastRun?.state === 'partial',
  );
  const inCity = ['/city', '/teams', '/assets'].some((start) => path === start || path.startsWith(`${start}/`));
  const inManage = ['/manage', '/setup'].some((start) => path.startsWith(start));
  return (
    <div className={styles.shell}>
      <a href="#page" className={styles.skip}>
        Skip the menu
      </a>
      <nav aria-label="Main" className={styles.menu}>
        <Item to="/" icon="home" active={path === '/'}>
          Home
        </Item>
        <Item to="/city" icon="city" active={inCity}>
          City
        </Item>
        <Item to="/routes" icon="routes" active={path === '/routes'}>
          Routes
        </Item>
        <Item to="/changes" icon="clock" active={path === '/changes'}>
          Changes
        </Item>
        <Item to="/no-owner" icon="nobody" active={path === '/no-owner'}>
          No owner
        </Item>
        <div className={styles.end}>
          <Clusters />
          <Item
            to="/manage/sources"
            icon="plus"
            active={inManage}
            note={trouble ? 'A source needs attention' : undefined}
          >
            Sources
          </Item>
          <Synced at={finished.sort().at(-1)} known={answer !== undefined} />
        </div>
      </nav>
      <div id="page" className={styles.page} tabIndex={-1}>
        <Outlet />
      </div>
      <Jump />
    </div>
  );
};
