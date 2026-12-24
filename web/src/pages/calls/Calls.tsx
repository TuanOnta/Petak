// What software calls. No source can see that, so people say it here, one after the other.

import { useQuery } from '@tanstack/react-query';
import { getRouteApi, useNavigate } from '@tanstack/react-router';
import { useMemo, useState } from 'react';
import type { Schemas } from '../../api/client';
import { queries } from '../../api/queries';
import { typeIcon } from '../../icons';
import { Icon } from '../../ui/Icon';
import { type Option, Picker } from '../../ui/Picker';
import { Empty, Failure, Loading, Mistake, ui, useSettled, useTitle } from '../../ui/parts';
import { Pager } from '../../ui/Table';
import { kindAndOwner, number } from '../../ui/words';
import { lead } from '../shared/Finder';
import { SceneStage } from '../shared/Stage';
import { useCan } from '../shared/session';
import { TeamFilter } from '../shared/TeamFilter';
import { useConnect, useConnectAll, useDisconnect, useSettleCalls } from '../team/actions';
import page from '../weak/WeakSpots.module.css';
import styles from './Calls.module.css';
import { byReason, isDescribed, islands, type Said, useRows } from './rows';

const route = getRouteApi('/shell/calls');

type Item = Schemas['UnknownCallsItem'];
type Asset = Pick<Schemas['GroupRef'], 'id' | 'name' | 'type'>;

const PAGE = 50;
/** The server takes so many connections in one request. */
const AT_ONCE = 200;
const NO_LABELS = new Map();

const callOf = ({ from, clue }: { from: string; clue: Schemas['CallClue'] }): Schemas['ConnectionInput'] => ({
  from,
  to: clue.asset.id,
  kind: 'calls',
  over: clue.over ?? null,
});

export const Calls = () => {
  useTitle('Calls');
  const { team = '', cursor } = route.useSearch();
  const navigate = useNavigate();
  const editor = useCan('editor');
  const list = useQuery(queries.unknownCalls({ ...(team ? { team } : {}), ...(cursor ? { cursor } : {}) }));
  /** Goes up with every step to another page, because that can have the same address as the one before. */
  const [round, setRound] = useState(0);
  const go = (search: { team?: string; cursor?: string }) => {
    setRound(round + 1);
    void navigate({ to: '/calls', search });
  };
  const rows = useRows<Item>(`${team} ${cursor} ${round}`, list.isPlaceholderData ? undefined : list.data?.items);
  const [said, setSaid] = useState<ReadonlyMap<string, Said>>(new Map());
  const say = (id: string, change: (old: Said) => Said) =>
    setSaid((old) => new Map(old).set(id, change(old.get(id) ?? { calls: [], nothing: false })));
  const connectAll = useConnectAll();
  // Somebody wrote these rules, so they are worth more than what is only near by.
  const allowed = rows
    .filter((row) => !said.get(row.group.id)?.nothing)
    .flatMap(({ group, clues }) =>
      clues
        .filter(({ allowed, asset }) => allowed && !said.get(group.id)?.calls.some((call) => call.id === asset.id))
        .map((clue) => ({ from: group.id, clue })),
    )
    .slice(0, AT_ONCE);
  const addAll = (ids: readonly string[]) =>
    allowed.forEach(({ from, clue: { asset } }, i) => {
      say(from, (old) => ({ ...old, calls: [...old.calls, { edge: ids[i] ?? '', id: asset.id, name: asset.name }] }));
    });
  const { total = 0, software = 0 } = list.data ?? {};
  const share = software > 0 ? (software - total) / software : 0;
  const scene = useMemo(() => islands(rows, said, share), [rows, said, share]);
  const start = Number(cursor ?? 0);
  const kept = team ? { team } : {};
  // What was described here is not in the list any more, so the rest has moved up.
  const next = start + rows.filter((row) => !isDescribed(said.get(row.group.id))).length;
  return (
    <>
      <section className={page.side} aria-label="Details">
        <div className={page.words}>
          <h1 className={ui.title}>What do these call?</h1>
          <p className={ui.lead}>
            Kubernetes does not know which application calls which. Say it once, and petak can tell who is affected when
            something fails.
          </p>
          {list.data && software > 0 && (
            <div className={styles.known}>
              <p aria-live="polite">
                Known for <em>{number(software - total)}</em> of {number(software)}
              </p>
              <span className={styles.meter} aria-hidden="true">
                <span style={{ transform: `scaleX(${share})` }} />
              </span>
            </div>
          )}
        </div>
        {editor && allowed.length > 1 && (
          <button
            type="button"
            className={`${ui.main} ${styles.all}`}
            disabled={connectAll.isPending}
            onClick={() => connectAll.mutate(allowed.map(callOf), { onSuccess: ({ ids }) => addAll(ids) })}
          >
            Add all {allowed.length} that policies allow
          </button>
        )}
        <Mistake error={connectAll.error} />
        {rows.length > 0 && start === 0 && (
          <SceneStage scene={scene} labels={NO_LABELS} title="The software that nobody has described" most={1} rise />
        )}
      </section>
      <main className={page.area}>
        <div className={`light ${ui.sheet}`}>
          <div className={page.filters}>
            <h2 className={`${page.heading} ${ui.grow}`}>The most important come first</h2>
            <TeamFilter team={team} onPick={(one) => go(one ? { team: one } : {})} />
          </div>
          {list.isPending || (list.isPlaceholderData && rows.length === 0) ? (
            <Loading />
          ) : list.isError ? (
            <Failure error={list.error} retry={() => void list.refetch()} />
          ) : rows.length === 0 ? (
            <Empty title={software === 0 ? 'No software here' : 'Everything is described'}>
              <p>
                {software === 0
                  ? 'petak asks about Deployments, StatefulSets, and everything else that runs pods.'
                  : 'New software shows up here after a sync, until somebody says what it calls.'}
              </p>
            </Empty>
          ) : (
            <>
              <table className={`${ui.table} ${styles.table}`}>
                <caption className="unseen">Software, and what it calls</caption>
                <thead>
                  <tr>
                    <th scope="col" style={{ width: '32%' }}>
                      Software
                    </th>
                    <th scope="col" style={{ width: '14%' }}>
                      Holds up
                    </th>
                    <th scope="col">It calls</th>
                  </tr>
                </thead>
                <tbody>
                  {rows.map((item) => (
                    <tr key={item.group.id}>
                      <th scope="row">
                        <span className={page.asset}>
                          <Icon
                            path={typeIcon(item.group.type).path}
                            size={26}
                            weight={1.75}
                            colour={isDescribed(said.get(item.group.id)) ? 'var(--ground)' : 'var(--sheet-muted)'}
                          />
                          <span>
                            <span className={ui.name}>{item.group.name}</span>
                            <span className={ui.sub}>{kindAndOwner(item.group)}</span>
                          </span>
                        </span>
                      </th>
                      <td className={page.holds}>{number(item.holdsAssets)}</td>
                      <td>
                        <Answer
                          item={item}
                          said={said.get(item.group.id)}
                          editor={editor}
                          onSay={(change) => say(item.group.id, change)}
                        />
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
              <Pager
                first={start + 1}
                shown={rows.length}
                total={total + rows.length - (next - start)}
                onPrevious={
                  start > 0
                    ? () => go({ ...kept, ...(start > PAGE ? { cursor: String(start - PAGE) } : {}) })
                    : undefined
                }
                onNext={total > next ? () => go({ ...kept, cursor: String(next) }) : undefined}
              />
            </>
          )}
        </div>
      </main>
    </>
  );
};

interface AnswerProps {
  readonly item: Item;
  readonly said: Said | undefined;
  readonly editor: boolean;
  readonly onSay: (change: (old: Said) => Said) => void;
}

/** What somebody has said about one asset here, and what they can say next. */
const Answer = ({ item, said, editor, onSay }: AnswerProps) => {
  const [choosing, setChoosing] = useState(false);
  const connect = useConnect();
  const disconnect = useDisconnect();
  const settle = useSettleCalls();
  const { id, name } = item.group;
  const calls = said?.calls ?? [];
  const clues = item.clues.filter((clue) => !calls.some((call) => call.id === clue.asset.id));
  const busy = connect.isPending || disconnect.isPending || settle.isPending;
  const add = (asset: Asset, over: string | null = null) =>
    connect.mutate(
      { from: id, to: asset.id, kind: 'calls', over },
      {
        onSuccess: ({ id: edge }) =>
          onSay((old) => ({ nothing: false, calls: [...old.calls, { edge, id: asset.id, name: asset.name }] })),
      },
    );
  const nothing = (known: boolean) =>
    settle.mutate({ asset: id, known }, { onSuccess: () => onSay((old) => ({ ...old, nothing: known })) });

  if (said?.nothing) {
    return (
      <p className={styles.said}>
        <span className={ui.grow}>Nothing</span>
        <button type="button" className={ui.lite} disabled={busy} onClick={() => nothing(false)}>
          Undo
        </button>
      </p>
    );
  }
  const may = clues.length > 0 && (
    <ul className={styles.clues} aria-label={`What ${name} may call`}>
      {byReason(clues).map(([why, same]) => (
        <li key={why}>
          {same.map((clue) =>
            editor ? (
              <button
                key={clue.asset.id}
                type="button"
                disabled={busy}
                onClick={() => add(clue.asset, clue.over ?? null)}
              >
                <Icon name="plus" size={16} />
                {clue.asset.name}
              </button>
            ) : (
              <strong key={clue.asset.id}>{clue.asset.name}</strong>
            ),
          )}
          <span className={ui.sub}>{why}</span>
        </li>
      ))}
    </ul>
  );
  const hasSome = calls.length + clues.length > 0;
  const more = choosing ? (
    <Choose
      name={name}
      taken={[id, ...calls.map((call) => call.id)]}
      onPick={(asset) => add(asset)}
      onClose={() => setChoosing(false)}
    />
  ) : (
    <span className={styles.actions}>
      <button
        type="button"
        className={ui.lite}
        // What people see is part of what is spoken, so that they can say it.
        aria-label={hasSome ? `Something else that ${name} calls` : `Choose what ${name} calls`}
        onClick={() => setChoosing(true)}
      >
        {hasSome ? 'Something else' : 'Choose'}
      </button>
      {calls.length === 0 && (
        <button
          type="button"
          className={ui.lite}
          aria-label={`${name} calls nothing`}
          disabled={busy}
          onClick={() => nothing(true)}
        >
          Nothing
        </button>
      )}
    </span>
  );
  return (
    <div className={styles.answer}>
      {calls.length > 0 && (
        <ul className={styles.chips} aria-label={`What ${name} calls`}>
          {calls.map((call) => (
            <li key={call.edge}>
              {call.name}
              <button
                type="button"
                aria-label={`${name} does not call ${call.name}`}
                disabled={busy}
                onClick={() =>
                  disconnect.mutate(call.edge, {
                    onSuccess: () =>
                      onSay((old) => ({ ...old, calls: old.calls.filter((one) => one.edge !== call.edge) })),
                  })
                }
              >
                <Icon name="close" size={16} />
              </button>
            </li>
          ))}
        </ul>
      )}
      {/* What was said stands together. Before that, the clues come first. */}
      {editor && calls.length > 0 && more}
      {may}
      {editor && calls.length === 0 && more}
      {!editor && clues.length === 0 && <span className={ui.muted}>Nobody has said it yet</span>}
      <Mistake error={connect.error ?? disconnect.error ?? settle.error} />
    </div>
  );
};

interface ChooseProps {
  readonly name: string;
  readonly taken: readonly string[];
  readonly onPick: (asset: Asset) => void;
  readonly onClose: () => void;
}

/** Finds one asset after the other, until someone presses Esc. */
const Choose = ({ name, taken, onPick, onClose }: ChooseProps) => {
  const [text, setText] = useState('');
  const settled = useSettled(text.trim(), 120);
  const found = useQuery({ ...queries.targets({}, settled), enabled: settled !== '' });
  const assets = (found.data?.items ?? []).map(({ asset }) => asset).filter((asset) => !taken.includes(asset.id));
  const options: Option[] = assets.slice(0, 6).map((asset) => ({
    id: asset.id,
    name: asset.name,
    sub: kindAndOwner(asset),
    icon: typeIcon(asset.type).path,
  }));
  const typing = text.trim() !== '';
  const ready = settled === text.trim() && !found.isPlaceholderData && (found.isSuccess || found.isError);
  const about = options.length > 0 ? lead(found.data?.fit, settled) : undefined;
  return (
    <div className={styles.choose}>
      <Picker
        label={`What ${name} calls`}
        placeholder="Find what it calls"
        text={text}
        onText={setText}
        options={typing ? options : []}
        open={typing}
        ready={ready}
        autoFocus
        onClose={onClose}
        onPick={(option) => {
          setText('');
          const asset = assets.find((one) => one.id === option.id);
          if (asset) onPick(asset);
        }}
        heading={about && <p className={ui.sub}>{about}</p>}
        note={typing && ready && options.length === 0 && <p className={ui.sub}>Nothing matches</p>}
      >
        <button type="button" className={ui.lite} onClick={onClose}>
          Done
        </button>
      </Picker>
    </div>
  );
};
