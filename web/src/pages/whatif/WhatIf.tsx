// What happens when several things fail together. For whoever plans a maintenance.

import { useQuery } from '@tanstack/react-query';
import { getRouteApi, Link, useNavigate } from '@tanstack/react-router';
import { useMemo, useState } from 'react';
import type { Schemas } from '../../api/client';
import { queries } from '../../api/queries';
import { NOBODY } from '../../city/team';
import { typeIcon } from '../../icons';
import { Icon } from '../../ui/Icon';
import { type Option, Picker } from '../../ui/Picker';
import { CopyButton, Empty, Failure, Loading, ui, useSettled, useTitle } from '../../ui/parts';
import { DownloadList } from '../../ui/Table';
import { count, few, fullName, kind, kindAndOwner, number } from '../../ui/words';
import { Fact } from '../city/City';
import city from '../city/City.module.css';
import { cityLabels, cityScene } from '../city/CityMap';
import { spreadOf } from '../city/spread';
import { OnlyHere, useOnlyName } from '../shared/Clusters';
import { lead } from '../shared/Finder';
import { isReachable, Reach } from '../shared/Reach';
import { AsMapOrList, SceneStage } from '../shared/Stage';
import stage from '../shared/Stage.module.css';
import { messageFor } from './message';
import styles from './WhatIf.module.css';

const route = getRouteApi('/shell/what-if');

type Together = Schemas['Together'];

export const WhatIf = () => {
  useTitle('What if');
  const { fail = '', as } = route.useSearch();
  const navigate = useNavigate();
  const failing = fail ? fail.split(',') : [];
  const plan = useQuery({ ...queries.together(fail), enabled: fail !== '' });
  const map = useQuery(queries.city());
  const go = (ids: readonly string[], replace = false) =>
    navigate({
      to: '/what-if',
      search: { ...(ids.length > 0 ? { fail: ids.join(',') } : {}), ...(as ? { as } : {}) },
      replace,
    });
  const data = fail ? plan.data : undefined;
  const drawn = useMemo(() => {
    if (!map.data) return undefined;
    const spread = data && spreadOf(data, map.data.districts);
    return { scene: cityScene(map.data, undefined, spread), labels: cityLabels(map.data, undefined, spread?.hits) };
  }, [map.data, data]);
  return (
    <>
      <section className={styles.side} aria-label="Details">
        <h1 className={ui.title}>What if these fail?</h1>
        <OnlyHere />
        <Add taken={failing} onAdd={(id) => void go([...failing, id])} />
        {failing.length === 0 ? (
          <p className={ui.lead}>
            Planning a maintenance? Choose everything that will be away at the same time. petak shows who is affected,
            and writes the message for them.
          </p>
        ) : (
          <ul className={styles.failing} aria-label="These fail">
            {failing.map((id) => {
              const asset = data?.assets.find((one) => one.id === id);
              const name = asset && fullName(asset);
              return (
                <li key={id}>
                  <Icon path={typeIcon(asset?.type ?? 'unknown').path} size={20} weight={1.75} />
                  <span className={ui.grow}>{name ?? 'Looking'}</span>
                  <button
                    type="button"
                    aria-label={`Take ${name ?? 'it'} out`}
                    onClick={() => void go(failing.filter((one) => one !== id))}
                  >
                    <Icon name="close" size={18} />
                  </button>
                </li>
              );
            })}
          </ul>
        )}
        {data && <Answer plan={data} old={plan.isPlaceholderData} />}
      </section>
      <main className={stage.area}>
        {plan.isError && fail ? (
          <Failure error={plan.error} retry={() => void plan.refetch()} />
        ) : map.isPending ? (
          <Loading what="Drawing the city" />
        ) : map.isError ? (
          <Failure error={map.error} retry={() => void map.refetch()} />
        ) : map.data.districts.length === 0 ? (
          <Empty title="Nothing is built yet">
            <p className={ui.lead}>Connect a cluster or load a file, and the city builds itself.</p>
          </Empty>
        ) : (
          <>
            <AsMapOrList
              list={as === 'list'}
              onChange={(list) =>
                void navigate({
                  to: '/what-if',
                  search: { ...(fail ? { fail } : {}), ...(list ? { as: 'list' } : {}) },
                })
              }
            />
            {as === 'list' ? (
              <Affected plan={data} fail={fail} />
            ) : (
              drawn && (
                <SceneStage
                  scene={drawn.scene}
                  labels={drawn.labels}
                  title="How far it reaches"
                  depth={1}
                  caption={
                    data &&
                    `Without ${few(data.assets.map(fullName), 3)}, ${count(data.assetCount, 'asset')} ${data.assetCount === 1 ? 'is' : 'are'} affected`
                  }
                  onPick={(id) => {
                    const district = id.split(' ')[0] ?? id;
                    if (district === 'others') void navigate({ to: '/teams' });
                    else void navigate({ to: '/teams/$team', params: { team: district } });
                  }}
                />
              )
            )}
          </>
        )}
      </main>
    </>
  );
};

const Add = ({ taken, onAdd }: { taken: readonly string[]; onAdd: (id: string) => void }) => {
  const [text, setText] = useState('');
  const settled = useSettled(text.trim(), 120);
  const found = useQuery({ ...queries.targets({}, settled), enabled: settled !== '' });
  const options: Option[] = (found.data?.items ?? [])
    .filter(({ asset }) => !taken.includes(asset.id))
    .slice(0, 8)
    .map(({ asset }) => ({
      id: asset.id,
      name: asset.name,
      sub: kindAndOwner(asset),
      icon: typeIcon(asset.type).path,
    }));
  const ready = settled === text.trim() && !found.isPlaceholderData && (found.isSuccess || found.isError);
  const about = options.length > 0 ? lead(found.data?.fit, settled) : undefined;
  return (
    <div className={styles.add}>
      <Picker
        label="Add an asset that fails"
        placeholder={taken.length > 0 ? 'Add another one' : 'Name, type, or team'}
        text={text}
        onText={setText}
        options={text.trim() ? options : []}
        open={text.trim() !== ''}
        ready={ready}
        onPick={(option) => {
          setText('');
          onAdd(option.id);
        }}
        autoFocus
        heading={about && <p className={ui.sub}>{about}</p>}
        note={ready && options.length === 0 && <p className={ui.lead}>Nothing more matches “{text.trim()}”</p>}
      />
    </div>
  );
};

/** `old` while the answer to the last change is on its way. Nobody may copy a message that is about something else. */
const Answer = ({ plan, old }: { plan: Together; old: boolean }) => {
  const teams = plan.teams.filter((one) => one.team).length;
  const only = useOnlyName();
  return (
    <div className={`${city.words} ${city.fresh}`} aria-busy={old} style={old ? { opacity: 0.5 } : undefined}>
      <p aria-live="polite" className={styles.answer}>
        {plan.groupCount === 0 ? (
          'Nothing else is affected.'
        ) : (
          <>
            <em>{count(plan.assetCount, 'asset')}</em>
            {teams > 0 && ` in ${count(teams, 'team')}`} {plan.assetCount === 1 ? 'is' : 'are'} affected.
          </>
        )}
      </p>
      <CopyButton
        text={messageFor(plan, only)}
        label="Copy a message for them"
        className={`${ui.main} ${city.open}`}
        disabled={old}
      />
      {plan.teams.length > 0 && (
        <ul className={styles.teams}>
          {plan.teams.map((one) => (
            <li key={one.team?.id ?? NOBODY}>
              <Fact
                head={one.team ? `Tell ${one.team.name}` : 'Nobody owns these'}
                tone="yellow"
                text={few(
                  one.groups.map((group) => group.name),
                  2,
                  one.groupCount,
                )}
              />
              {isReachable(one.team) && (
                <p className={ui.sub}>
                  <Reach team={one.team} />
                </p>
              )}
            </li>
          ))}
        </ul>
      )}
      {plan.partlyHosted.length > 0 && (
        <p className={ui.sub}>
          {count(plan.partlyHosted.length, 'more group loses', 'more groups lose')} some of their members, but not all.
        </p>
      )}
    </div>
  );
};

const Affected = ({ plan, fail }: { plan: Together | undefined; fail: string }) => (
  <div className={`light ${ui.sheet} ${city.list}`}>
    {!plan || plan.groups.length === 0 ? (
      <Empty title={plan ? 'Nothing else is affected' : 'Choose what fails first'} />
    ) : (
      <table className={ui.table}>
        <caption className="unseen">Everything that is affected</caption>
        <thead>
          <tr>
            <th scope="col">Name</th>
            <th scope="col">Type</th>
            <th scope="col">Team</th>
            <th scope="col">Assets</th>
            <th scope="col">Steps away</th>
          </tr>
        </thead>
        <tbody>
          {plan.groups.map(({ group, distance }) => (
            <tr key={group.id}>
              <th scope="row">
                <Link to="/teams/$team" params={{ team: group.team?.id ?? NOBODY }} search={{ asset: group.id }}>
                  {group.name}
                </Link>
              </th>
              <td className={ui.muted}>{kind(group)}</td>
              <td>{group.team?.name ?? 'No owner'}</td>
              <td>{number(group.assets)}</td>
              <td>{number(distance)}</td>
            </tr>
          ))}
        </tbody>
      </table>
    )}
    {plan && plan.groups.length > 0 && (
      <p style={{ display: 'flex', alignItems: 'center', marginTop: 'auto' }}>
        <span className={`${ui.muted} ${ui.grow}`}>
          {plan.groups.length < plan.groupCount &&
            `These are the nearest ${number(plan.groups.length)} of ${number(plan.groupCount)}.`}
        </span>
        <DownloadList list="impact" assets={fail} />
      </p>
    )}
  </div>
);
