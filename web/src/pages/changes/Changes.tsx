// Everything that petak noticed, day by day. A failure often starts with something new.

import { useQuery } from '@tanstack/react-query';
import { getRouteApi, Link, useNavigate } from '@tanstack/react-router';
import { queries } from '../../api/queries';
import { NOBODY } from '../../city/team';
import { typeIcon } from '../../icons';
import { Icon } from '../../ui/Icon';
import { Empty, Failure, Loading, ui, useAddressText, useTitle } from '../../ui/parts';
import { DownloadList } from '../../ui/Table';
import { clock, count, dayName } from '../../ui/words';
import city from '../city/City.module.css';
import { Panel } from '../shared/Finder';
import { TeamFilter } from '../shared/TeamFilter';
import styles from './Changes.module.css';
import { byDay, isLoss } from './days';
import { Skyline } from './Skyline';
import { startOf } from './weeks';

const route = getRouteApi('/shell/changes');

export const Changes = () => {
  useTitle('What changed');
  const { q = '', team = '', day = '', cursor } = route.useSearch();
  const navigate = useNavigate();
  const [start, end] = [startOf(day), startOf(day, 1)];
  const only = start && end ? { from: start.toISOString(), to: end.toISOString() } : {};
  const changes = useQuery(
    queries.changes({ q, ...(team ? { team } : {}), ...only, ...(cursor ? { cursor: Number(cursor) } : {}) }),
  );
  const go = (search: { q?: string; team?: string; day?: string; cursor?: string }, replace = false) =>
    navigate({ to: '/changes', search, replace });
  const kept = { ...(q ? { q } : {}), ...(team ? { team } : {}), ...(start ? { day } : {}) };
  const but = (change: { q?: string; team?: string; day?: string }) =>
    Object.fromEntries(Object.entries({ ...kept, ...change }).filter(([, value]) => value));
  const [text, setText] = useAddressText(q, (next) => void go(but({ q: next }), true));
  const page = changes.data;
  return (
    <>
      <Panel>
        <div className={city.words}>
          <h1 className={ui.title}>What changed</h1>
          <p className={ui.lead}>
            A failure often starts with something new. Here is what petak noticed in the last 90 days, the newest first.
          </p>
          <p className={ui.lead}>
            Looking into one asset? Open it on the map. There you see what changed in it, and in everything it needs.
          </p>
        </div>
        <Skyline q={q} team={team} chosen={start && day} onChoose={(next = '') => void go(but({ day: next }))} />
      </Panel>
      <main className={styles.area}>
        <div className={`light ${ui.sheet}`}>
          <div className={styles.filters}>
            <label className={`${ui.search} ${ui.grow}`}>
              <Icon name="search" />
              <input
                type="search"
                aria-label="Filter by name"
                placeholder="Filter by name"
                value={text}
                onChange={(event) => setText(event.target.value)}
              />
            </label>
            <TeamFilter team={team} onPick={(next = '') => void go(but({ team: next }))} />
          </div>
          {start && (
            <p className={styles.only}>
              Only {dayName(start.toISOString())}
              <button type="button" className={ui.text} onClick={() => void go(but({ day: '' }))}>
                See all days
              </button>
            </p>
          )}
          {changes.isPending ? (
            <Loading />
          ) : changes.isError ? (
            <Failure error={changes.error} retry={() => void changes.refetch()} />
          ) : page?.items.length === 0 ? (
            <Empty title={q || team ? 'Nothing here matches' : start ? 'Nothing changed' : 'Nothing has changed yet'}>
              <p>
                {start
                  ? 'Choose another day, or see all of them.'
                  : q || team
                    ? 'Clear the filter to see everything again.'
                    : 'The first sync of a source is not news. What changes after that shows up here.'}
              </p>
            </Empty>
          ) : (
            <>
              {byDay(page?.items ?? []).map(({ day, changes: some }) => (
                <section key={day} aria-label={day}>
                  <h2 className={styles.day}>{day}</h2>
                  <ul className={styles.list}>
                    {some.map((change) => (
                      <li key={change.id}>
                        <Link
                          to="/teams/$team"
                          params={{ team: change.view.teamId ?? NOBODY }}
                          search={{ asset: change.assetId }}
                          className={styles.change}
                          data-loss={isLoss(change) || undefined}
                        >
                          <Icon path={typeIcon(change.type).path} size={24} weight={1.75} />
                          <span className={styles.what}>{change.text}</span>
                          <span className={ui.muted}>{change.team?.name ?? 'No owner'}</span>
                          <time className={styles.time} dateTime={change.at}>
                            {clock(change.at)}
                          </time>
                        </Link>
                      </li>
                    ))}
                  </ul>
                </section>
              ))}
              <div className={styles.bar}>
                <span className={ui.grow}>{count(page?.total ?? 0, 'change')}</span>
                <DownloadList list="changes" team={team} q={q} {...only} />
                {cursor && (
                  <button type="button" className={ui.lite} onClick={() => void go(kept)}>
                    Newest
                  </button>
                )}
                {(cursor || page?.next) && (
                  <button
                    type="button"
                    className={ui.lite}
                    disabled={!page?.next}
                    onClick={() => void go({ ...kept, cursor: String(page?.next ?? '') })}
                  >
                    Older
                  </button>
                )}
              </div>
            </>
          )}
        </div>
      </main>
    </>
  );
};
