import { useQuery } from '@tanstack/react-query';
import { getRouteApi, Link, useNavigate } from '@tanstack/react-router';
import { queries } from '../../api/queries';
import { NOBODY } from '../../city/team';
import { headingSize } from '../../city/view/measure';
import { Icon } from '../../ui/Icon';
import { Failure, Loading, ui, useAddressText, useTitle } from '../../ui/parts';
import { DownloadList, Pager, useRows } from '../../ui/Table';
import { ago, count, day, number, since } from '../../ui/words';
import { Fact } from '../city/City';
import city from '../city/City.module.css';
import { Panel } from '../shared/Finder';
import styles from './Members.module.css';

const route = getRouteApi('/shell/assets/$asset/members');

export const Members = () => {
  const { asset: id } = route.useParams();
  const { q = '', missing, cursor, team } = route.useSearch();
  const navigate = useNavigate();
  const limit = useRows(51, 300, 8);
  const asset = useQuery(queries.asset(id));
  const members = useQuery(
    queries.members(id, { q, missing: missing === 'yes', limit, ...(cursor ? { cursor } : {}) }),
  );
  const view = team ?? asset.data?.view.teamId ?? NOBODY;
  useTitle(asset.data ? `${asset.data.name}, all ${asset.data.unit.many}` : 'Assets');

  const go = (search: { q?: string; missing?: string; cursor?: string }, replace = false) =>
    navigate({
      to: '/assets/$asset/members',
      params: { asset: id },
      search: { ...(team ? { team } : {}), ...search },
      replace,
    });
  const filter = { ...(q ? { q } : {}), ...(missing ? { missing } : {}) };
  const [text, setText] = useAddressText(
    q,
    (next) => void go({ ...(next ? { q: next } : {}), ...(missing ? { missing } : {}) }, true),
  );

  const page = members.data;
  return (
    <>
      <Panel>
        <Link to="/teams/$team" params={{ team: view }} search={{ asset: id }} className={ui.back}>
          <Icon name="back" />
          Back to the map
        </Link>
        {asset.data && (
          <div className={city.words}>
            <h1 className={ui.title} style={{ fontSize: headingSize(asset.data.name, 326) }}>
              <em className={styles.name}>{asset.data.name}</em> is{' '}
              {count(asset.data.assets, asset.data.unit.one, asset.data.unit.many)}
            </h1>
            <p className={ui.lead}>
              On the map they are one building, because they do the same job. Here is every one of them.
            </p>
            <Fact
              head="Owned by"
              text={[asset.data.owner.team?.name ?? 'No owner', asset.data.owner.team?.channel]
                .filter(Boolean)
                .join(', ')}
            />
            <Fact
              head="Holds up"
              text={
                asset.data.holdsAssets > 0
                  ? `${count(asset.data.holdsAssets, 'asset')} in ${count(asset.data.holdsTeams, 'team')}`
                  : 'Nothing else'
              }
            />
          </div>
        )}
      </Panel>
      <main className={styles.area}>
        <div className={`light ${ui.sheet}`}>
          <div className={styles.filters}>
            <label className={`${ui.search} ${ui.grow}`}>
              <Icon name="search" />
              <input
                type="search"
                aria-label="Filter by name or node"
                placeholder="Filter by name or node"
                value={text}
                onChange={(event) => setText(event.target.value)}
              />
            </label>
            <label className={ui.check}>
              <input
                type="checkbox"
                checked={missing === 'yes'}
                onChange={(event) =>
                  void go({ ...(q ? { q } : {}), ...(event.target.checked ? { missing: 'yes' } : {}) })
                }
              />
              Only missing
            </label>
          </div>
          {members.isPending || asset.isPending ? (
            <Loading />
          ) : members.isError || asset.isError ? (
            <Failure error={members.error ?? asset.error} retry={() => void members.refetch()} />
          ) : (
            <>
              <table className={ui.table}>
                <caption className="unseen">Every member of {asset.data.name}</caption>
                <thead>
                  <tr>
                    <th scope="col" style={{ width: '33%' }}>
                      Name
                    </th>
                    <th scope="col" style={{ width: '30%' }}>
                      Status
                    </th>
                    <th scope="col" style={{ width: '16%' }}>
                      Runs on
                    </th>
                    <th scope="col" style={{ width: '21%' }}>
                      First seen
                    </th>
                  </tr>
                </thead>
                <tbody>
                  {page?.items.map((member) => (
                    <tr key={member.id}>
                      <th scope="row">{member.name}</th>
                      <td className={member.missingSince ? styles.missing : styles.seen}>
                        {member.missingSince
                          ? `Not seen since ${since(member.missingSince)}`
                          : `Seen ${ago(member.lastSeenAt)}`}
                      </td>
                      <td>{member.runsOn.join(', ') || <span className={ui.muted}>Unknown</span>}</td>
                      <td className={ui.muted}>{day(member.firstSeenAt)}</td>
                    </tr>
                  ))}
                </tbody>
              </table>
              {page?.items.length === 0 && (
                <p className={styles.nothing}>
                  {q || missing
                    ? 'Nothing here matches. Clear the filter to see everything again.'
                    : 'This is a single asset, so there is no list.'}
                </p>
              )}
              {(page?.replaced ?? 0) > 0 && (
                <p className={styles.replaced}>
                  {number(page?.replaced ?? 0)} more were here in the last 7 days. Others took their place, or they are
                  not needed now.
                  <button type="button" className={ui.text} onClick={() => void go({ missing: 'yes' })}>
                    See them
                  </button>
                </p>
              )}
              <Pager
                first={page?.first ?? 0}
                shown={page?.items.length ?? 0}
                total={page?.total ?? 0}
                onPrevious={page?.previous ? () => void go({ ...filter, cursor: page.previous ?? '' }) : undefined}
                onNext={page?.next ? () => void go({ ...filter, cursor: page.next ?? '' }) : undefined}
              >
                {(page?.total ?? 0) > 0 && !missing && <DownloadList list="members" assets={id} q={q} />}
              </Pager>
            </>
          )}
        </div>
      </main>
    </>
  );
};
