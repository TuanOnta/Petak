// Lists for what does not fit on a map: every group of a team, and every team.

import { useQuery } from '@tanstack/react-query';
import { getRouteApi, Link, useNavigate } from '@tanstack/react-router';
import { queries } from '../../api/queries';
import { Icon } from '../../ui/Icon';
import { Empty, Failure, Loading, ui, useAddressText, useTitle } from '../../ui/parts';
import { DownloadList, Pager } from '../../ui/Table';
import { count, kind, number, since } from '../../ui/words';
import city from '../city/City.module.css';
import { Panel } from '../shared/Finder';
import { isReachable, Reach } from '../shared/Reach';
import styles from './Members.module.css';

const route = getRouteApi('/shell/teams/$team/groups');
const PAGE = 50;

export const Groups = () => {
  const { team } = route.useParams();
  const { q = '', cursor } = route.useSearch();
  const navigate = useNavigate();
  const groups = useQuery(queries.groups(team, { q, ...(cursor ? { cursor } : {}) }));
  const name = useQuery(queries.teams()).data?.items.find((one) => one.id === team)?.name ?? 'The team';
  useTitle(`${name}, all groups`);
  const go = (search: { q?: string; cursor?: string }, replace = false) =>
    navigate({ to: '/teams/$team/groups', params: { team }, search, replace });
  const [text, setText] = useAddressText(q, (next) => void go(next ? { q: next } : {}, true));
  const start = Number(cursor ?? 0);
  const page = groups.data;
  const kept = q ? { q } : {};
  return (
    <>
      <Panel>
        <Link to="/teams/$team" params={{ team }} className={ui.back}>
          <Icon name="back" />
          Back to the map
        </Link>
        <div className={city.words}>
          <h1 className={ui.title}>
            <em>{name}</em> as a list
          </h1>
          <p className={ui.lead}>Everything this team owns, with the groups that hold up the most first.</p>
        </div>
      </Panel>
      <main className={styles.area}>
        <div className={`light ${ui.sheet}`}>
          <label className={ui.search}>
            <Icon name="search" />
            <input
              type="search"
              aria-label="Filter by name or type"
              placeholder="Filter by name or type"
              value={text}
              onChange={(event) => setText(event.target.value)}
            />
          </label>
          {groups.isPending ? (
            <Loading />
          ) : groups.isError ? (
            <Failure error={groups.error} retry={() => void groups.refetch()} />
          ) : page?.items.length === 0 ? (
            <Empty title={q ? 'Nothing here matches' : 'This team owns nothing yet'} />
          ) : (
            <>
              <table className={ui.table}>
                <caption className="unseen">Every group of {name}</caption>
                <thead>
                  <tr>
                    <th scope="col">Name</th>
                    <th scope="col">Type</th>
                    <th scope="col">Assets</th>
                    <th scope="col">Holds up</th>
                  </tr>
                </thead>
                <tbody>
                  {page?.items.map((group) => (
                    <tr key={group.id}>
                      <th scope="row" className={styles.links}>
                        <Link to="/teams/$team" params={{ team }} search={{ asset: group.id }}>
                          {group.name}
                        </Link>
                      </th>
                      <td className={ui.muted}>
                        {kind(group)}
                        {group.missingSince && (
                          <span className={styles.missing}>, not seen since {since(group.missingSince)}</span>
                        )}
                      </td>
                      <td>{number(group.assets)}</td>
                      <td>{group.holdsAssets > 0 ? count(group.holdsAssets, 'asset') : 'Nothing else'}</td>
                    </tr>
                  ))}
                </tbody>
              </table>
              <Pager
                first={start + 1}
                shown={page?.items.length ?? 0}
                total={page?.total ?? 0}
                onPrevious={
                  start > 0
                    ? () => void go({ ...kept, ...(start > PAGE ? { cursor: String(start - PAGE) } : {}) })
                    : undefined
                }
                onNext={page?.next ? () => void go({ ...kept, cursor: page.next ?? '' }) : undefined}
              >
                <DownloadList list="groups" team={team} q={q} />
              </Pager>
            </>
          )}
        </div>
      </main>
    </>
  );
};

export const Teams = () => {
  useTitle('All teams');
  const teams = useQuery(queries.teams());
  const items = [...(teams.data?.items ?? [])].sort((a, b) => b.assets - a.assets);
  return (
    <>
      <Panel>
        <Link to="/city" className={ui.back}>
          <Icon name="back" />
          Back to the city
        </Link>
        <div className={city.words}>
          <h1 className={ui.title}>
            <em>{count(items.length, 'team')}</em>, all of them
          </h1>
          <p className={ui.lead}>The city has room for the largest ones. Here is every team.</p>
        </div>
      </Panel>
      <main className={styles.area}>
        <div className={`light ${ui.sheet}`}>
          {teams.isPending ? (
            <Loading />
          ) : teams.isError ? (
            <Failure error={teams.error} retry={() => void teams.refetch()} />
          ) : (
            <table className={ui.table}>
              <caption className="unseen">Every team</caption>
              <thead>
                <tr>
                  <th scope="col">Team</th>
                  <th scope="col">Reach them at</th>
                  <th scope="col">Groups</th>
                  <th scope="col">Assets</th>
                </tr>
              </thead>
              <tbody>
                {items.map((team) => (
                  <tr key={team.id}>
                    <th scope="row" className={styles.links}>
                      <Link to="/teams/$team" params={{ team: team.id }}>
                        {team.name}
                      </Link>
                    </th>
                    <td className={ui.muted}>{isReachable(team) ? <Reach team={team} /> : 'Unknown'}</td>
                    <td>{number(team.groups)}</td>
                    <td>{number(team.assets)}</td>
                  </tr>
                ))}
              </tbody>
            </table>
          )}
        </div>
      </main>
    </>
  );
};
