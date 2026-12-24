import { useQuery } from '@tanstack/react-query';
import { getRouteApi, Link, useNavigate } from '@tanstack/react-router';
import { type ReactNode, useEffect, useMemo, useState } from 'react';
import type { Schemas } from '../../api/client';
import { queries } from '../../api/queries';
import { flowColour } from '../../city/palette';
import { NOBODY } from '../../city/team';
import { typeIcon } from '../../icons';
import { Icon } from '../../ui/Icon';
import { Empty, Failure, Loading, ui, useTitle } from '../../ui/parts';
import { and, count, few, number, spelled } from '../../ui/words';
import { Panel } from '../shared/Finder';
import { isReachable, Reach } from '../shared/Reach';
import { AsMapOrList, SceneStage } from '../shared/Stage';
import stage from '../shared/Stage.module.css';
import styles from './City.module.css';
import { cityLabels, cityScene, neighbours } from './CityMap';

const route = getRouteApi('/shell/city');

type CityData = Schemas['CityMap'];

/** The eight shapes of the city, with a type that stands for each. */
const SHAPES = [
  ['load-balancer', 'Load balancer'],
  ['ingress', 'Ingress'],
  ['service', 'Service'],
  ['workload', 'Workload'],
  ['database', 'Database'],
  ['cache', 'Cache'],
  ['queue', 'Queue'],
  ['server', 'Server'],
] as const;

export const Legend = ({ flows }: { flows: readonly Schemas['FlowRef'][] }) => (
  <div className={styles.legend}>
    {flows.length > 0 && (
      <ul className={styles.flows}>
        {flows.map((flow) => (
          <li key={flow.id}>
            <svg aria-hidden="true" width="22" height="6" viewBox="0 0 22 6">
              <path d="M3 3H19" stroke={flowColour(flow.color)} strokeWidth="5" strokeLinecap="round" />
            </svg>
            {flow.name} line
          </li>
        ))}
      </ul>
    )}
    <ul className={styles.shapes}>
      {SHAPES.map(([type, name]) => (
        <li key={type}>
          <Icon path={typeIcon(type).path} weight={1.75} colour="#ffffff" />
          {name}
        </li>
      ))}
    </ul>
  </div>
);

/** The city builds itself once. After that, people come here to look something up. */
let built = false;

export const City = () => {
  useTitle('City');
  const [rises] = useState(!built);
  useEffect(() => {
    built = true;
  }, []);
  const { team: selected, as } = route.useSearch();
  const navigate = useNavigate();
  const city = useQuery(queries.city());
  const scene = useMemo(() => city.data && cityScene(city.data, selected), [city.data, selected]);
  const labels = useMemo(() => city.data && cityLabels(city.data, selected), [city.data, selected]);
  const select = (id: string) => {
    // The ID of a building starts with the ID of its district.
    const district = id.split(' ')[0] ?? id;
    if (district === 'others') void navigate({ to: '/teams' });
    else void navigate({ to: '/city', search: { ...(as ? { as } : {}), team: district } });
  };
  const chosen = city.data?.districts.find((district) => district.id === selected);
  return (
    <>
      <Panel>
        {city.data &&
          (chosen ? <Selected key={chosen.id} city={city.data} district={chosen} /> : <Overview city={city.data} />)}
        {city.data && city.data.districts.length > 0 && <Legend flows={city.data.flows} />}
      </Panel>
      <main className={stage.area}>
        {city.isPending ? (
          <Loading what="Drawing the city" />
        ) : city.isError ? (
          <Failure error={city.error} retry={() => void city.refetch()} />
        ) : city.data.districts.length === 0 ? (
          <Empty title="Nothing is built yet">
            <p className={ui.lead}>Connect a cluster or load a file, and the city builds itself.</p>
            <Link to="/setup" className={ui.main}>
              Add a source
            </Link>
          </Empty>
        ) : (
          <>
            <AsMapOrList
              list={as === 'list'}
              onChange={(list) =>
                void navigate({
                  to: '/city',
                  search: { ...(selected ? { team: selected } : {}), ...(list ? { as: 'list' } : {}) },
                })
              }
            />
            {as === 'list' ? (
              <CityList city={city.data} />
            ) : (
              scene &&
              labels && (
                <SceneStage
                  scene={scene}
                  labels={labels}
                  title="All teams"
                  depth={1}
                  rise={rises}
                  caption={`${count(city.data.assets, 'asset')} in ${count(city.data.teams, 'team')}`}
                  onPick={select}
                  onPickGround={select}
                />
              )
            )}
          </>
        )}
      </main>
    </>
  );
};

const Overview = ({ city }: { city: CityData }) => (
  <div aria-live="polite" className={styles.words}>
    <h1 className={ui.title}>
      <em>{number(city.assets)}</em> {city.assets === 1 ? 'asset' : 'assets'}, {spelled(city.teams)}{' '}
      {city.teams === 1 ? 'team' : 'teams'}
    </h1>
    <p className={ui.lead}>
      Each district is a team. Buildings show what kinds of assets it runs, and lines show who depends on whom. Click a
      team to start.
    </p>
    {city.lines.length === 0 && city.unknownCalls > 0 ? (
      <>
        <p className={ui.lead}>
          There are no lines yet, because no source can see which application calls which. Say it once, and petak
          remembers.
        </p>
        <Link to="/calls" className={`${ui.main} ${styles.open}`}>
          Say what they call
        </Link>
      </>
    ) : (
      <Link to="/what-if" className={`${ui.quiet} ${styles.open}`}>
        Plan a maintenance
      </Link>
    )}
  </div>
);

const Selected = ({ city, district }: { city: CityData; district: Schemas['CityDistrict'] }) => {
  const names = (ids: readonly string[]) =>
    [...new Set(ids)].flatMap((id) => city.districts.find((one) => one.id === id)?.name ?? []);
  const { usedBy, needs } = neighbours(city.lines, district.id);
  const flows = city.flows.filter((flow) =>
    city.lines.some((line) => line.flowId === flow.id && (line.from === district.id || line.to === district.id)),
  );
  const nobody = district.kind === 'nobody';
  return (
    <div aria-live="polite" className={`${styles.words} ${styles.fresh}`}>
      <Link to="/city" className={ui.back}>
        <Icon name="back" />
        All teams
      </Link>
      <h1 className={ui.title}>
        <em>{district.name}</em> {nobody ? 'yet for' : 'runs'} {count(district.assets, 'asset')}
      </h1>
      {flows.length > 0 && (
        <p className={ui.lead}>
          On the {and(flows.map((flow) => flow.name))} line{flows.length > 1 ? 's' : ''}.
        </p>
      )}
      <Link to="/teams/$team" params={{ team: nobody ? NOBODY : district.id }} className={`${ui.main} ${styles.open}`}>
        Open {district.name}
      </Link>
      {usedBy.length > 0 && <Fact head="Used by" text={few(names(usedBy), 4)} />}
      {needs.length > 0 && <Fact head="Relies on" text={few(names(needs), 4)} />}
      {isReachable(district.team) && <Fact head="Reach them at" text={<Reach team={district.team} />} />}
    </div>
  );
};

export const Fact = ({ head, text, tone }: { head: string; text: ReactNode; tone?: 'yellow' }) => (
  <div>
    <h2 className={styles.fact} data-tone={tone}>
      {head}
    </h2>
    <p className={ui.lead}>{text}</p>
  </div>
);

/** The same city for people who read it instead of looking at it. */
const CityList = ({ city }: { city: CityData }) => {
  const name = (id: string) => city.districts.find((district) => district.id === id)?.name ?? '';
  return (
    <div className={`light ${ui.sheet} ${styles.list}`}>
      <table className={ui.table}>
        <caption className="unseen">All teams and what connects them</caption>
        <thead>
          <tr>
            <th scope="col">Team</th>
            <th scope="col">Assets</th>
            <th scope="col">Mostly</th>
            <th scope="col">Relies on</th>
            <th scope="col">Used by</th>
          </tr>
        </thead>
        <tbody>
          {city.districts.map((district) => (
            <tr key={district.id}>
              <th scope="row">
                {district.kind === 'others' ? (
                  <Link to="/teams">{district.name}</Link>
                ) : (
                  <Link to="/teams/$team" params={{ team: district.id }}>
                    {district.name}
                  </Link>
                )}
              </th>
              <td>{number(district.assets)}</td>
              <td className={ui.muted}>{district.buildings.map((building) => building.typeName).join(', ')}</td>
              <td className={ui.muted}>
                {[...new Set(city.lines.filter((line) => line.from === district.id).map((line) => name(line.to)))].join(
                  ', ',
                ) || 'Nothing we know of'}
              </td>
              <td className={ui.muted}>
                {[...new Set(city.lines.filter((line) => line.to === district.id).map((line) => name(line.from)))].join(
                  ', ',
                ) || 'Nothing we know of'}
              </td>
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  );
};
