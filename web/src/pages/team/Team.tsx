import { useQuery } from '@tanstack/react-query';
import { getRouteApi, Link, useNavigate } from '@tanstack/react-router';
import type { Schemas } from '../../api/client';
import { queries } from '../../api/queries';
import { NOBODY } from '../../city/team';
import { headingSize } from '../../city/view/measure';
import { Icon } from '../../ui/Icon';
import { CopyButton, Empty, Failure, Loading, Mistake, ui, useTitle } from '../../ui/parts';
import { count, few, number, since, when } from '../../ui/words';
import { Fact, Legend } from '../city/City';
import city from '../city/City.module.css';
import { Panel } from '../shared/Finder';
import { AsMapOrList, spoken, TeamStage } from '../shared/Stage';
import stage from '../shared/Stage.module.css';
import { useCan } from '../shared/session';
import { About, sizeWords } from './About';
import { useRemoveMissing } from './actions';
import styles from './Team.module.css';

const route = getRouteApi('/shell/teams/$team');

type View = Schemas['TeamView'];
type Impact = Schemas['ViewImpact'];

export const Team = () => {
  const { team } = route.useParams();
  const { asset, part, as } = route.useSearch();
  const navigate = useNavigate();
  const view = useQuery(queries.view(team, asset, part));
  // While the next view is on its way, the old one stays, but its words must not claim to be about the new one.
  const current = view.isPlaceholderData ? undefined : view.data;
  useTitle(current?.impact?.asset.name ?? current?.part?.name ?? current?.name ?? 'Team');
  const here = (search: { asset?: string; part?: string; as?: string }) =>
    navigate({ to: '/teams/$team', params: { team }, search });
  const kept = as ? { as } : {};
  const pick = (building: Schemas['ViewBuilding']) => {
    const { combined } = building;
    if (combined?.opensList)
      void (team === NOBODY
        ? navigate({ to: '/no-owner', search: { all: 'yes' } })
        : navigate({ to: '/teams/$team/groups', params: { team } }));
    else if (combined) void here({ ...kept, part: combined.part });
    else void here({ ...kept, ...(part ? { part } : {}), asset: building.id });
  };
  return (
    <>
      <Panel>
        <Link
          {...(asset || part
            ? { to: '/teams/$team' as const, params: { team }, search: asset && part ? { ...kept, part } : kept }
            : { to: '/city' as const })}
          className={ui.back}
        >
          <Icon name="back" />
          {asset || part ? `${current?.name ?? 'The team'}` : 'All teams'}
        </Link>
        {current &&
          (current.impact ? (
            <Selected key={current.impact.asset.id} view={current} impact={current.impact} team={team} />
          ) : (
            <>
              <Overview view={current} />
              {current.buildings.length > 0 && <Legend flows={current.flows} />}
            </>
          ))}
      </Panel>
      <main className={stage.area}>
        {view.isPending ? (
          <Loading what="Drawing the map" />
        ) : view.isError ? (
          <Failure error={view.error} retry={() => void view.refetch()} />
        ) : view.data.buildings.length === 0 ? (
          <Empty title={team === NOBODY ? 'Everything has an owner' : `${view.data.name} owns nothing yet`}>
            {team !== NOBODY && (
              <p className={ui.lead}>
                Assets join a team through its rules, or when someone chooses it as their owner.
              </p>
            )}
            <Link to="/city" className={ui.main}>
              See all teams
            </Link>
          </Empty>
        ) : (
          <>
            <AsMapOrList
              list={as === 'list'}
              onChange={(list) =>
                void here({ ...(asset ? { asset } : {}), ...(part ? { part } : {}), ...(list ? { as: 'list' } : {}) })
              }
            />
            {as === 'list' ? (
              <TeamList view={view.data} onPick={pick} />
            ) : (
              <TeamStage map={view.data} title={`${view.data.name} and what it touches`} onPick={pick} />
            )}
          </>
        )}
      </main>
    </>
  );
};

const Overview = ({ view }: { view: View }) => {
  const nobody = !view.team;
  return (
    <div aria-live="polite" className={city.words}>
      <h1 className={ui.title}>
        {view.part
          ? `${view.part.name} and what they touch`
          : nobody
            ? 'No owner yet'
            : `${view.name} and what it touches`}
      </h1>
      <p className={ui.lead}>
        {view.buildings.some((building) => building.combined)
          ? 'This is too much for one map, so similar groups share a building. The taller it is, the more relies on it. Click one to look inside.'
          : 'Each building is a group, so 96 identical pods are one building. The taller it is, the more relies on it. Click one to see what depends on it.'}
      </p>
      <LeftOut view={view} />
      {nobody ? (
        <Link to="/no-owner" className={`${ui.main} ${city.open}`}>
          Find owners
        </Link>
      ) : (
        view.team?.channel && <Fact head="Reach them at" text={view.team.channel} />
      )}
    </div>
  );
};

/** Says so when the map does not draw every line. */
const LeftOut = ({ view }: { view: View }) => {
  const drawn = view.lines.filter((line) => line.drawn).length;
  return drawn < view.lines.length ? (
    <p className={ui.sub}>
      The map draws the {number(drawn)} busiest of {number(view.lines.length)} lines. The list has them all.
    </p>
  ) : null;
};

/** What "Copy who to call" copies. */
export const whoToCall = (impact: Impact): string => {
  const lines = impact.teams.map((one) => {
    const names = few(
      one.groups.map((group) => group.name),
      12,
      one.groupCount,
    );
    return one.team
      ? `${one.team.name}${one.team.channel ? ` (${one.team.channel})` : ''}: ${names}`
      : `No owner: ${names}`;
  });
  return [`${impact.asset.name} is down. ${count(impact.assetCount, 'asset')} affected.`, ...lines].join('\n');
};

/** What a failure does. Sometimes nothing yellow is in view, because all of it belongs to teams that are not. */
const effect = ({ groupCount, outside }: Impact): string => {
  if (outside === 0) return 'everything in yellow is affected.';
  if (outside < groupCount)
    return `everything in yellow is affected, plus ${count(outside, 'more group')} in teams off this view.`;
  return outside === 1
    ? 'one group is affected, but it is not in this view.'
    : `${number(outside)} groups are affected, but none of them is in this view.`;
};

const Selected = ({ view, impact, team }: { view: View; impact: Impact; team: string }) => {
  const { asset } = impact;
  const admin = useCan('admin');
  const editor = useCan('editor');
  const remove = useRemoveMissing();
  const navigate = useNavigate();
  return (
    <div className={city.words}>
      <div aria-live="polite" className={city.words}>
        <h1 className={ui.title} style={{ fontSize: headingSize(asset.name, 326) }}>
          <em data-tone="coral" className={styles.name}>
            {asset.name}
          </em>{' '}
          {impact.assetCount > 0 ? `is holding up ${count(impact.assetCount, 'asset')}` : 'holds up nothing else'}
        </h1>
        {asset.missingSince && (
          <p className={styles.missing}>
            Not seen since {since(asset.missingSince)}. It may be gone, or its source could not see it.
            {admin && (
              <button
                type="button"
                className={ui.text}
                disabled={remove.isPending}
                onClick={() =>
                  remove.mutate(asset.id, { onSuccess: () => void navigate({ to: '/teams/$team', params: { team } }) })
                }
              >
                Remove it from the map
              </button>
            )}
          </p>
        )}
        <Mistake error={remove.error} />
        <p className={ui.lead}>
          {impact.assetCount > 0
            ? `If this ${sizeWords(asset)} fails, ${effect(impact)}`
            : 'Nothing we know of calls it. Only the people using it directly would notice.'}
        </p>
      </div>
      <div className={styles.actions}>
        {asset.assets > 1 && (
          <Link to="/assets/$asset/members" params={{ asset: asset.id }} search={{ team }} className={ui.main}>
            See all {count(asset.assets, asset.unit.one, asset.unit.many)}
          </Link>
        )}
        {!asset.team && editor && (
          <Link to="/no-owner" search={{ q: asset.name }} className={asset.assets > 1 ? ui.quiet : ui.main}>
            Find an owner
          </Link>
        )}
        {impact.betterView && (
          <Link
            to="/teams/$team"
            params={{ team: impact.betterView.teamId ?? NOBODY }}
            search={{ asset: asset.id }}
            className={ui.quiet}
          >
            See more of it in {impact.betterView.name}
          </Link>
        )}
        {impact.assetCount > 0 && <CopyButton text={whoToCall(impact)} label="Copy who to call" />}
      </div>
      {impact.teams.length > 0 && (
        <ul className={styles.teams}>
          {impact.teams.map((one) => (
            <li key={one.team?.id ?? NOBODY}>
              <Fact
                head={one.team ? `Call ${one.team.name}` : 'Nobody owns these'}
                tone="yellow"
                text={few(
                  one.groups.map((group) => group.name),
                  2,
                  one.groupCount,
                )}
              />
              {one.team?.channel && <p className={ui.sub}>{one.team.channel}</p>}
            </li>
          ))}
        </ul>
      )}
      {impact.partlyHosted.length > 0 && (
        <section>
          <h2 className={city.fact}>Also runs here</h2>
          <ul>
            {impact.partlyHosted.slice(0, 8).map(({ group, lost, members }) => (
              <li key={group.id} className={ui.lead}>
                {number(lost)} of {count(members, group.unit.one, group.unit.many)} of {group.name}
              </li>
            ))}
            {impact.partlyHosted.length > 8 && (
              <li className={ui.lead}>and {number(impact.partlyHosted.length - 8)} more groups</li>
            )}
          </ul>
        </section>
      )}
      <Link to="/routes" search={{ to: asset.id }} className={`${ui.text} ${styles.routes}`}>
        <Icon name="routes" />
        How something reaches it
      </Link>
      <About id={asset.id} open={impact.callsUnknown && impact.assetCount === 0} />
      <LeftOut view={view} />
      {view.syncedAt && <p className={ui.sub}>As of {when(view.syncedAt)}</p>}
    </div>
  );
};

/** The same map for people who read it instead of looking at it. */
const TeamList = ({ view, onPick }: { view: View; onPick: (building: Schemas['ViewBuilding']) => void }) => {
  const names = new Map(view.buildings.map((building) => [building.id, building.name]));
  const others = (id: string, side: 'from' | 'to') =>
    view.lines
      .filter((line) => line[side] === id)
      .map((line) => names.get(side === 'from' ? line.to : line.from) ?? '')
      .sort()
      .join(', ');
  const sorted = [...view.buildings].sort(
    (a, b) => (a.distance ?? 99) - (b.distance ?? 99) || (a.name < b.name ? -1 : 1),
  );
  const state = (building: Schemas['ViewBuilding']) => {
    if (building.missingSince) return `Not seen since ${since(building.missingSince)}`;
    if (building.state === 'selected') return 'Selected';
    return building.state === 'affected' ? `Affected, ${count(building.distance ?? 0, 'step')} away` : '';
  };
  return (
    <div className={`light ${ui.sheet} ${city.list}`}>
      <table className={ui.table}>
        <caption className="unseen">{view.name} and what it touches</caption>
        <thead>
          <tr>
            <th scope="col">Name</th>
            <th scope="col">Type</th>
            <th scope="col">Team</th>
            <th scope="col">Assets</th>
            <th scope="col">Needs</th>
            <th scope="col">Needed by</th>
            {view.impact && <th scope="col">State</th>}
          </tr>
        </thead>
        <tbody>
          {sorted.map((building) => (
            <tr key={building.id} data-state={building.state} className={styles.line}>
              <th scope="row">
                <button
                  type="button"
                  className={styles.pick}
                  aria-label={spoken(building, view.districts)}
                  onClick={() => onPick(building)}
                >
                  {building.name}
                </button>
              </th>
              <td className={ui.muted}>{building.typeName}</td>
              <td>{view.districts.find((district) => district.id === building.district)?.name}</td>
              <td>{number(building.assets)}</td>
              <td className={ui.muted}>{others(building.id, 'from') || 'Nothing here'}</td>
              <td className={ui.muted}>{others(building.id, 'to') || 'Nothing here'}</td>
              {view.impact && <td>{state(building)}</td>}
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  );
};
