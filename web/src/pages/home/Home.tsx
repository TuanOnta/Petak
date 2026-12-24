import { useQuery } from '@tanstack/react-query';
import { getRouteApi, Link, useNavigate } from '@tanstack/react-router';
import { useEffect, useMemo, useState } from 'react';
import type { Schemas } from '../../api/client';
import { queries } from '../../api/queries';
import { AFFECTED, DISTRICT, DISTRICT_NOBODY, FAILED, NORMAL } from '../../city/palette';
import type { SceneInput } from '../../city/scene';
import { NOBODY } from '../../city/team';
import type { LabelLook } from '../../city/view/Picture';
import { typeIcon } from '../../icons';
import { Icon } from '../../ui/Icon';
import { Picker } from '../../ui/Picker';
import { Failure, Loading, ui, useAddressText, useTitle } from '../../ui/parts';
import { count, fullName, number, when } from '../../ui/words';
import { useFinder } from '../shared/Finder';
import { Quiet } from '../shared/Quiet';
import { SceneStage } from '../shared/Stage';
import styles from './Home.module.css';

const route = getRouteApi('/shell/');

type Attention = Schemas['Attention'];

/** What is special about it, next to its name. */
const remark = (one: Attention): string => {
  switch (one.concern) {
    case 'noOwner':
      return 'no owner';
    case 'holdsMost':
      return `holds up ${number(one.holdsAssets)}`;
    case 'membersMissing':
      return `${number(one.lost ?? 0)} of ${number(one.of ?? 0)} missing`;
  }
};

const LOOK = { noOwner: 'nobody', holdsMost: 'affected', membersMissing: 'paper' } as const;
const STEP = 215;
const SPOT = 170;
const SIZE = 108;

const podium = (all: readonly Attention[]): SceneInput => ({
  grounds: all.map((one, i) => ({
    id: one.group.id,
    x: i * STEP,
    y: -i * STEP,
    width: SPOT,
    depth: SPOT,
    tone: one.concern === 'noOwner' ? DISTRICT_NOBODY : DISTRICT,
  })),
  lines: [],
  buildings: all.map((one, i) => {
    const { shape, path } = typeIcon(one.group.type);
    return {
      id: one.group.id,
      shape,
      icon: path,
      x: i * STEP + (SPOT - SIZE) / 2,
      y: -i * STEP + (SPOT - SIZE) / 2,
      size: SIZE,
      height: 52 + Math.min(76, Math.sqrt(one.holdsAssets) * 2.8),
      tone: one.concern === 'noOwner' ? FAILED : one.concern === 'holdsMost' ? AFFECTED : NORMAL,
    };
  }),
  groundLabels: all.map((one, i) => ({
    id: one.group.id,
    x: i * STEP + SPOT,
    y: -i * STEP + SPOT,
    name: fullName(one.group),
    count: remark(one),
  })),
});

/** The buildings rise once in a visit. After that, nobody has to wait for them again. */
let risen = false;

export const Home = () => {
  useTitle('');
  const [rises] = useState(!risen);
  const { q = '' } = route.useSearch();
  const navigate = useNavigate();
  const home = useQuery(queries.home());
  const [text, setText] = useAddressText(
    q,
    (next) => void navigate({ to: '/', search: next ? { q: next } : {}, replace: true }),
  );
  const { options, pick, heading, ready } = useFinder(text);
  const searching = text.trim() !== '';
  const attention = home.data?.attention;
  const isThere = attention !== undefined;
  useEffect(() => {
    if (isThere) risen = true;
  }, [isThere]);
  const scene = useMemo(() => podium(attention ?? []), [attention]);
  const labels = useMemo(
    () =>
      new Map<string, LabelLook>(
        attention?.map((one) => [
          one.group.id,
          {
            spoken: `${fullName(one.group)} ${remark(one)}`,
            look: LOOK[one.concern],
            icon: typeIcon(one.group.type).path,
          },
        ]),
      ),
    [attention],
  );
  return (
    <main className={styles.page}>
      <div className={styles.form}>
        <h1 className={styles.title}>What are you looking into?</h1>
        <div className={styles.box}>
          <Picker
            label="What are you looking into?"
            placeholder="An asset, a type, or a team"
            text={text}
            onText={setText}
            options={options}
            open={searching}
            ready={ready}
            onPick={pick}
            field={`light ${styles.field}`}
            iconSize={28}
            autoFocus
            columns={2}
            submit={{ label: 'Find it', className: `${ui.main} ${styles.find}` }}
            heading={
              <h2 className={`${styles.heading} ${styles.found}`} aria-live="polite">
                {heading ?? 'Open on the map'}
              </h2>
            }
          />
        </div>
      </div>
      {searching ? null : home.isPending ? (
        <Loading />
      ) : home.isError ? (
        <Failure error={home.error} retry={() => void home.refetch()} />
      ) : (
        <>
          <Quiet />
          <div className={styles.columns}>
            <section className={styles.first} aria-labelledby="first">
              <h2 id="first" className={styles.heading}>
                Check these first
              </h2>
              {attention && attention.length > 0 ? (
                <SceneStage
                  scene={scene}
                  labels={labels}
                  title="Assets that need attention"
                  most={1.2}
                  rise={rises}
                  onPick={(id) => {
                    const one = attention.find((item) => item.group.id === id);
                    if (one)
                      void navigate({
                        to: '/teams/$team',
                        params: { team: one.view.teamId ?? NOBODY },
                        search: { asset: id },
                      });
                  }}
                />
              ) : (
                <Nothing assets={home.data.assets} />
              )}
              {home.data.assets > 0 && (
                <Link to="/weak-spots" className={`${ui.text} ${styles.all}`}>
                  <Icon name="city" />
                  See where one failure is enough
                </Link>
              )}
              {home.data.unknownCalls > 0 && (
                <Link to="/calls" className={`${ui.text} ${styles.all}`}>
                  <Icon name="routes" />
                  Say what {count(home.data.unknownCalls, 'application')}{' '}
                  {home.data.unknownCalls === 1 ? 'calls' : 'call'}
                </Link>
              )}
            </section>
            <section className={styles.changes} aria-labelledby="changes">
              <h2 id="changes" className={styles.heading}>
                Changed recently
              </h2>
              {home.data.changes.length === 0 && (
                <p className={ui.lead}>Nothing yet. Changes show up here after the next sync.</p>
              )}
              <ul>
                {home.data.changes.map((change) => (
                  <li key={change.id}>
                    <Link
                      to="/teams/$team"
                      params={{ team: change.view.teamId ?? NOBODY }}
                      search={{ asset: change.assetId }}
                      className={`${ui.row} ${styles.change}`}
                    >
                      <Icon path={typeIcon(change.type).path} size={26} weight={1.75} colour="var(--yellow)" />
                      <span>
                        <span className={styles.what}>{change.text}</span>
                        <span className={ui.sub}>{when(change.at)}</span>
                      </span>
                    </Link>
                  </li>
                ))}
              </ul>
              {home.data.changes.length > 0 && (
                <Link to="/changes" className={`${ui.text} ${styles.all}`}>
                  <Icon name="clock" />
                  See everything that changed
                </Link>
              )}
            </section>
          </div>
        </>
      )}
    </main>
  );
};

const Nothing = ({ assets }: { assets: number }) =>
  assets === 0 ? (
    <div className={styles.nothing}>
      <p className={ui.lead}>
        There is nothing on the map yet. Connect a cluster or load a file, and the city builds itself.
      </p>
      <Link to="/setup" className={ui.main}>
        Add your first source
      </Link>
    </div>
  ) : (
    <p className={`${ui.lead} ${styles.nothing}`}>Everything has an owner, and nothing is missing.</p>
  );
