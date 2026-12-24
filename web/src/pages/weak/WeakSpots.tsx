// Where a single failure takes everything with it, although others rely on it.

import { useQuery } from '@tanstack/react-query';
import { getRouteApi, Link, useNavigate } from '@tanstack/react-router';
import { useMemo } from 'react';
import type { Schemas } from '../../api/client';
import { queries } from '../../api/queries';
import { DISTRICT, FAILED, NORMAL } from '../../city/palette';
import type { SceneInput } from '../../city/scene';
import { NOBODY } from '../../city/team';
import { typeIcon } from '../../icons';
import { Icon } from '../../ui/Icon';
import { Empty, Failure, Loading, ui, useTitle } from '../../ui/parts';
import { DownloadList, Pager } from '../../ui/Table';
import { count, kind, number } from '../../ui/words';
import { SceneStage } from '../shared/Stage';
import { TeamFilter } from '../shared/TeamFilter';
import styles from './WeakSpots.module.css';

const route = getRouteApi('/shell/weak-spots');

type Item = Schemas['Page_WeakSpotItem']['items'][number];

const PAGE = 50;
const NO_LABELS = new Map();

/** The nine that hold up the most, each on a ground of its own, because nothing stands next to it. */
const islands = (items: readonly Item[]): SceneInput => {
  const top = items.slice(0, 9);
  const at = (i: number) => ({ x: (i % 3) * 124, y: Math.floor(i / 3) * 124 });
  return {
    grounds: top.map((item, i) => ({ id: item.group.id, ...at(i), width: 104, depth: 104, tone: DISTRICT })),
    lines: [],
    buildings: top.map((item, i) => {
      const { shape, path } = typeIcon(item.group.type);
      const { x, y } = at(i);
      const height = 26 + Math.min(110, Math.sqrt(item.holdsAssets) * 4);
      return {
        id: item.group.id,
        shape,
        icon: path,
        x: x + 18,
        y: y + 18,
        size: 68,
        height,
        tone: item.group.team ? NORMAL : FAILED,
      };
    }),
  };
};

export const WeakSpots = () => {
  useTitle('Weak spots');
  const { team = '', cursor } = route.useSearch();
  const navigate = useNavigate();
  const list = useQuery(queries.weakSpots({ ...(team ? { team } : {}), ...(cursor ? { cursor } : {}) }));
  const go = (search: { team?: string; cursor?: string }) => navigate({ to: '/weak-spots', search });
  const page = list.data;
  const scene = useMemo(() => islands(page?.items ?? []), [page]);
  const start = Number(cursor ?? 0);
  const kept = team ? { team } : {};
  return (
    <>
      <section className={styles.side} aria-label="Details">
        {page && (
          <>
            <div aria-live="polite" className={styles.words}>
              <h1 className={ui.title}>
                <em>{page.total === 0 ? 'No weak spots' : count(page.total, 'weak spot')}</em>
              </h1>
              <p className={ui.lead}>
                {page.total === 0
                  ? 'A weak spot is something that others rely on, and that one failure takes down: there is no second one, or all of them run on the same host.'
                  : 'Others rely on these, and one failure is enough. There is no second one, or all of them run on the same host.'}
              </p>
              {page.total > 0 && (
                <p className={ui.sub}>petak cannot see whether something else would take over. Ask the owner.</p>
              )}
            </div>
            {page.items.length > 0 && start === 0 && (
              <SceneStage scene={scene} labels={NO_LABELS} title="The weak spots that hold up the most" most={1} rise />
            )}
          </>
        )}
      </section>
      <main className={styles.area}>
        <div className={`light ${ui.sheet}`}>
          <div className={styles.filters}>
            <h2 className={`${styles.heading} ${ui.grow}`}>The ones that hold up the most come first</h2>
            <TeamFilter team={team} onPick={(next) => void go(next ? { team: next } : {})} />
          </div>
          {list.isPending ? (
            <Loading />
          ) : list.isError ? (
            <Failure error={list.error} retry={() => void list.refetch()} />
          ) : list.data.items.length === 0 ? (
            <Empty title="No weak spots here">
              <p>One failure alone takes down nothing that others rely on, as far as petak knows where things run.</p>
            </Empty>
          ) : (
            <>
              <table className={ui.table}>
                <caption className="unseen">Weak spots</caption>
                <thead>
                  <tr>
                    <th scope="col" style={{ width: '32%' }}>
                      Asset
                    </th>
                    <th scope="col" style={{ width: '30%' }}>
                      Why
                    </th>
                    <th scope="col" style={{ width: '16%' }}>
                      Holds up
                    </th>
                    <th scope="col" style={{ width: '22%' }}>
                      Owner
                    </th>
                  </tr>
                </thead>
                <tbody>
                  {list.data.items.map((item) => (
                    <tr key={item.group.id}>
                      <th scope="row">
                        <Link
                          to="/teams/$team"
                          params={{ team: item.view.teamId ?? NOBODY }}
                          search={{ asset: item.group.id }}
                          className={styles.asset}
                        >
                          <Icon path={typeIcon(item.group.type).path} size={24} weight={1.75} />
                          <span>
                            <span className={ui.name}>{item.group.name}</span>
                            <span className={ui.sub}>{kind(item.group)}</span>
                          </span>
                        </Link>
                      </th>
                      <td>{item.reason}</td>
                      <td className={styles.holds}>{number(item.holdsAssets)}</td>
                      <td className={item.group.team ? undefined : styles.nobody}>
                        {item.group.team?.name ?? 'No owner'}
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
              <Pager
                first={start + 1}
                shown={list.data.items.length}
                total={list.data.total}
                onPrevious={
                  start > 0
                    ? () => void go({ ...kept, ...(start > PAGE ? { cursor: String(start - PAGE) } : {}) })
                    : undefined
                }
                onNext={list.data.next ? () => void go({ ...kept, cursor: list.data.next ?? '' }) : undefined}
              >
                <DownloadList list="weak-spots" team={team} />
              </Pager>
            </>
          )}
        </div>
      </main>
    </>
  );
};
