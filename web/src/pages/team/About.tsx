// Everything we know about one asset: who owns it and why, what it is connected to, and how we know.

import { useQuery } from '@tanstack/react-query';
import { Link } from '@tanstack/react-router';
import { type FormEvent, useState } from 'react';
import type { Schemas } from '../../api/client';
import { queries } from '../../api/queries';
import { typeIcon } from '../../icons';
import { Icon } from '../../ui/Icon';
import { type Option, Picker } from '../../ui/Picker';
import { Failure, Loading, Mistake, ui, useSettled } from '../../ui/parts';
import { count, day, few, inside, kindAndOwner, number } from '../../ui/words';
import { OwnerPicker } from '../shared/OwnerPicker';
import { isReachable, Reach } from '../shared/Reach';
import { useCan } from '../shared/session';
import styles from './About.module.css';
import { useConnect, useDisconnect, useSetOwner } from './actions';

type Asset = Schemas['AssetDetail'];

export const About = ({ id, open }: { id: string; open: boolean }) => {
  const asset = useQuery(queries.asset(id));
  const [shown, setShown] = useState(open);
  return (
    <details className={styles.about} open={shown} onToggle={(event) => setShown(event.currentTarget.open)}>
      <summary className={styles.summary}>
        <Icon name="down" />
        What we know about it
      </summary>
      {shown &&
        (asset.isPending ? (
          <Loading />
        ) : asset.isError ? (
          <Failure error={asset.error} retry={() => void asset.refetch()} />
        ) : (
          <Facts asset={asset.data} />
        ))}
    </details>
  );
};

const Facts = ({ asset }: { asset: Asset }) => {
  const editor = useCan('editor');
  const [connecting, setConnecting] = useState(false);
  const labels = Object.entries(asset.labels);
  return (
    <div className={styles.facts}>
      <OwnerFact key={asset.id} asset={asset} editor={editor} />
      <dl className={styles.list}>
        <dt>Type</dt>
        <dd>
          {asset.typeName}
          {asset.technologyName && `, ${asset.technologyName}`}
        </dd>
        {asset.namespace && (
          <>
            <dt>Namespace</dt>
            <dd>{asset.namespace}</dd>
          </>
        )}
        {asset.addresses.length > 0 && (
          <>
            <dt>Reached at</dt>
            <dd>{few(asset.addresses, 6)}</dd>
          </>
        )}
        <dt>Source</dt>
        <dd>{asset.source.name}</dd>
        <dt>First seen</dt>
        <dd>{day(asset.firstSeenAt)}</dd>
        {labels.length > 0 && (
          <>
            <dt>Labels</dt>
            <dd>
              {labels.slice(0, 12).map(([key, value]) => (
                <span key={key} className={styles.label}>
                  {key}={value}
                </span>
              ))}
              {labels.length > 12 && `and ${labels.length - 12} more`}
            </dd>
          </>
        )}
      </dl>
      <Connections
        title="It needs"
        empty={asset.callsUnknown ? undefined : 'Nothing we know of'}
        connections={asset.needs}
        total={asset.needsTotal}
        editor={editor}
      />
      {asset.callsUnknown && (
        <p className={ui.lead}>We cannot see what this calls yet.{editor && ' Add a connection.'}</p>
      )}
      <Connections
        title="Needed by"
        empty="Nothing we know of"
        connections={asset.neededBy}
        total={asset.neededByTotal}
        editor={editor}
      />
      {editor &&
        !asset.missingSince &&
        (connecting ? (
          <Connect asset={asset} onDone={() => setConnecting(false)} />
        ) : (
          <button type="button" className={`${ui.text} ${styles.add}`} onClick={() => setConnecting(true)}>
            <Icon name="plus" />
            Add a connection
          </button>
        ))}
    </div>
  );
};

const OwnerFact = ({ asset, editor }: { asset: Asset; editor: boolean }) => {
  const [choosing, setChoosing] = useState(false);
  const setOwner = useSetOwner();
  const { team, text, reason } = asset.owner;
  return (
    <section>
      <h2 className={styles.head}>Owned by</h2>
      <p className={styles.owner}>
        <span className={ui.grow}>
          {team ? team.name : 'No owner'}
          {isReachable(team) && (
            <>
              , <Reach team={team} />
            </>
          )}
          <span className={ui.sub}>{text}</span>
        </span>
        {editor && !choosing && (
          <button type="button" className={styles.change} onClick={() => setChoosing(true)}>
            Change
          </button>
        )}
      </p>
      {choosing && (
        <OwnerPicker
          label={`Owner of ${asset.name}`}
          extra={reason === 'manual' ? { id: '', name: 'Let the rules decide again' } : undefined}
          onClose={() => setChoosing(false)}
          onPick={(option) =>
            setOwner.mutate({ asset: asset.id, team: option.id || null }, { onSuccess: () => setChoosing(false) })
          }
        />
      )}
      <Mistake error={setOwner.error} />
    </section>
  );
};

const proofText = (proof: Schemas['Proof']): string =>
  [proof.kind === 'uses' ? 'Uses it' : proof.kind === 'runs_on' ? 'Runs on it' : undefined, proof.over, proof.foundIn]
    .filter(Boolean)
    .join(', ') || 'No details';

const Connections = ({
  title,
  empty,
  connections,
  total,
  editor,
}: {
  title: string;
  empty: string | undefined;
  connections: Asset['needs'];
  /** There can be more than the server sends. */
  total: number;
  editor: boolean;
}) => {
  const disconnect = useDisconnect();
  const [all, setAll] = useState(false);
  const shown = all ? connections : connections.slice(0, 6);
  if (connections.length === 0 && !empty) return null;
  return (
    <section>
      <h2 className={styles.head}>{title}</h2>
      {connections.length === 0 && <p className={ui.lead}>{empty}</p>}
      <ul>
        {shown.map(({ asset, proof }) => (
          <li key={asset.id} className={styles.connection}>
            <Link
              to="/teams/$team"
              params={{ team: asset.team?.id ?? 'nobody' }}
              search={{ asset: asset.id }}
              className={styles.link}
            >
              <Icon path={typeIcon(asset.type).path} size={18} weight={1.75} colour="var(--yellow)" />
              {asset.name}
            </Link>
            {proof.map((one) => (
              <p key={one.id} className={ui.sub}>
                {proofText(one)}
                {one.manual && editor && (
                  <button
                    type="button"
                    className={styles.change}
                    disabled={disconnect.isPending}
                    onClick={() => disconnect.mutate(one.id)}
                  >
                    Remove
                  </button>
                )}
              </p>
            ))}
          </li>
        ))}
      </ul>
      {connections.length > shown.length && (
        <button type="button" className={ui.text} onClick={() => setAll(true)}>
          Show {connections.length < total ? `${connections.length} of ${number(total)}` : `all ${total}`}
        </button>
      )}
      {all && connections.length < total && (
        <p className={ui.sub}>and {number(total - connections.length)} more, which are too many to list here</p>
      )}
      <Mistake error={disconnect.error} />
    </section>
  );
};

const KINDS = [
  ['calls', 'calls', 'It sends requests to the other one'],
  ['calledBy', 'is called by', 'The other one sends requests to it'],
  ['uses', 'uses', 'It needs the other one to run, such as a volume'],
  ['runs_on', 'runs on', 'It is hosted on the other one'],
] as const;

/** Adds a connection that no source can see. */
const Connect = ({ asset, onDone }: { asset: Asset; onDone: () => void }) => {
  const [kind, setKind] = useState<(typeof KINDS)[number][0]>('calls');
  const [text, setText] = useState('');
  const [other, setOther] = useState<Option>();
  const [over, setOver] = useState('');
  const connect = useConnect();
  const found = useQuery({ ...queries.targets({}, useSettled(text.trim())), enabled: text.trim() !== '' && !other });
  const options: Option[] = (found.data?.items ?? [])
    .filter((one) => one.asset.id !== asset.id)
    .slice(0, 8)
    .map(({ asset: one }) => ({
      id: one.id,
      name: one.name,
      sub: kindAndOwner(one),
      icon: typeIcon(one.type).path,
    }));
  const submit = (event: FormEvent) => {
    event.preventDefault();
    if (!other) return;
    const [from, to] = kind === 'calledBy' ? [other.id, asset.id] : [asset.id, other.id];
    connect.mutate(
      { from, to, kind: kind === 'calledBy' ? 'calls' : kind, over: over.trim() || null },
      { onSuccess: onDone },
    );
  };
  return (
    <form className={styles.form} onSubmit={submit}>
      <h2 className={styles.head}>Add a connection</h2>
      <label className={ui.field}>
        {asset.name}
        <select
          value={kind}
          onChange={(event) => setKind(KINDS.find(([id]) => id === event.target.value)?.[0] ?? 'calls')}
        >
          {KINDS.map(([id, name]) => (
            <option key={id} value={id}>
              {name}
            </option>
          ))}
        </select>
        <small>{KINDS.find(([id]) => id === kind)?.[2]}</small>
      </label>
      {other ? (
        <p className={styles.owner}>
          <span className={ui.grow}>
            {other.name}
            <span className={ui.sub}>{other.sub}</span>
          </span>
          <button type="button" className={styles.change} onClick={() => setOther(undefined)}>
            Change
          </button>
        </p>
      ) : (
        <Picker
          label="The other asset"
          placeholder="Find the other asset"
          text={text}
          onText={setText}
          options={options}
          open={text.trim() !== ''}
          onPick={setOther}
          autoFocus
          note={found.isSuccess && options.length === 0 && <p className={ui.lead}>Nothing matches “{text.trim()}”</p>}
        />
      )}
      {kind !== 'runs_on' && (
        <label className={ui.field}>
          Over
          <input
            value={over}
            maxLength={60}
            placeholder="Such as TCP 5432, if you know it"
            onChange={(event) => setOver(event.target.value)}
          />
        </label>
      )}
      <Mistake error={connect.error} />
      <div className={styles.buttons}>
        <button type="submit" className={ui.main} disabled={!other || connect.isPending}>
          Add it
        </button>
        <button type="button" className={ui.quiet} onClick={onDone}>
          Cancel
        </button>
      </div>
    </form>
  );
};

/** "server", or "group of 96 pods" */
export const sizeWords = (asset: Schemas['GroupRef']): string =>
  asset.assets > 1 ? `group of ${count(asset.assets, asset.unit.one, asset.unit.many)}` : inside(asset.typeName);
