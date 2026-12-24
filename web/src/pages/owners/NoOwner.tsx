import { useMutation, useQuery } from '@tanstack/react-query';
import { getRouteApi, Link, useNavigate } from '@tanstack/react-router';
import { useEffect, useMemo, useState } from 'react';
import { answer, api, type Schemas } from '../../api/client';
import { client, queries } from '../../api/queries';
import { DISTRICT_NOBODY, FAILED, NORMAL } from '../../city/palette';
import type { SceneInput } from '../../city/scene';
import { NOBODY } from '../../city/team';
import { typeIcon } from '../../icons';
import { Icon } from '../../ui/Icon';
import type { Option } from '../../ui/Picker';
import { Failure, Loading, Mistake, ui, useAddressText, useTitle } from '../../ui/parts';
import { DownloadList, Pager } from '../../ui/Table';
import { and, count, inside, kind, number, spelled } from '../../ui/words';
import { OwnerPicker } from '../shared/OwnerPicker';
import { SceneStage } from '../shared/Stage';
import { useCan } from '../shared/session';
import styles from './NoOwner.module.css';

const route = getRouteApi('/shell/no-owner');

type Item = Schemas['UnownedItem'];
interface Team {
  readonly id: string;
  readonly name: string;
}

const FIRST = 8;
const PAGE = 50;

/** The assets of the list on one piece of ground. Each one that gets an owner turns from red to violet. */
const ground = (items: readonly Item[], owned: ReadonlyMap<string, Team>): SceneInput => ({
  grounds: [{ id: 'nobody', x: 0, y: 0, width: 306, depth: 366, tone: DISTRICT_NOBODY, name: ['No owner'], text: 38 }],
  lines: [],
  buildings: items.slice(0, 9).map((item, i) => {
    const { shape, path } = typeIcon(item.group.type);
    const turn = [...owned.keys()].indexOf(item.group.id);
    return {
      id: item.group.id,
      shape,
      icon: path,
      size: 74,
      x: 20 + (i % 3) * 96,
      y: 20 + Math.floor(i / 3) * 96,
      height: 28 + Math.min(110, item.holdsAssets / 6),
      tone: turn >= 0 ? NORMAL : FAILED,
      // Someone to call at last. Several at once hop one after the other.
      ...(turn >= 0 ? { hop: turn } : {}),
    };
  }),
});

const NO_LABELS = new Map();

export const NoOwner = () => {
  useTitle('No owner');
  const { q = '', all, cursor } = route.useSearch();
  const navigate = useNavigate();
  const editor = useCan('editor');
  const full = all === 'yes' || q !== '';
  const limit = full ? PAGE : FIRST;
  const list = useQuery(queries.unowned({ q, limit, ...(cursor ? { cursor } : {}) }));
  const [text, setText] = useAddressText(
    q,
    (next) => void navigate({ to: '/no-owner', search: { all: 'yes', ...(next ? { q: next } : {}) }, replace: true }),
  );
  // What was chosen here. The rows stay until the page is left, so that a wrong choice can be undone.
  const [rows, setRows] = useState<{ key: string; items: readonly Item[] }>({ key: '', items: [] });
  const [picked, setPicked] = useState<ReadonlyMap<string, Team>>(new Map());
  const [owned, setOwned] = useState<ReadonlyMap<string, Team>>(new Map());
  const [open, setOpen] = useState('');
  /** Goes up with every step to another page, because that can have the same address as the one before. */
  const [round, setRound] = useState(0);

  const key = `${q} ${all} ${cursor} ${round}`;
  const fresh = list.data && !list.isPlaceholderData ? list.data : undefined;
  // biome-ignore lint/correctness/useExhaustiveDependencies: a refresh in the background must not take rows away
  useEffect(() => {
    if (!fresh) return;
    setRows((old) => (old.key === key && old.items.length > 0 ? old : { key, items: fresh.items }));
    if (rows.key !== key) setOwned(new Map());
  }, [fresh, key]);

  const save = useMutation({
    mutationFn: (choices: readonly { item: Item; team: Team | null }[]) =>
      answer(
        api.POST('/api/owners/batch', {
          body: {
            // Whoever looks after an application also looks after its Service.
            items: choices.flatMap(({ item, team }) =>
              [item.group, ...item.with].map(({ id }) => ({ assetId: id, teamId: team?.id ?? null })),
            ),
          },
        }),
      ),
    onSuccess: (_, choices) => {
      setOwned((old) => {
        const next = new Map(old);
        for (const { item, team } of choices) {
          if (team) next.set(item.group.id, team);
          else next.delete(item.group.id);
        }
        return next;
      });
      return client.invalidateQueries({ predicate: (query) => query.queryKey[0] !== 'session' });
    },
  });

  const items = rows.key === key ? rows.items : [];
  const teamOf = (item: Item): Team | undefined => picked.get(item.group.id) ?? item.suggestion?.team;
  const left = items.filter((item) => !owned.has(item.group.id));
  const ready = left.flatMap((item) => {
    const team = teamOf(item);
    return team ? [{ item, team }] : [];
  });
  const scene = useMemo(() => ground(items, owned), [items, owned]);
  const assets = list.data?.assets ?? 0;
  const total = list.data?.total ?? 0;
  const start = Number(cursor ?? 0);

  return (
    <>
      <section className={styles.side} aria-label="Details">
        {list.data && (
          <>
            <div aria-live="polite" className={styles.words}>
              <h1 className={ui.title}>
                <em data-tone="coral">{count(assets, 'asset')}</em> {assets === 1 ? 'has' : 'have'} no owner
              </h1>
              <p className={ui.lead}>
                {total === 0 && !q
                  ? 'Everything on the map has someone to call.'
                  : full
                    ? 'The ones that hold up the most come first.'
                    : items.length === 1
                      ? 'Choose who looks after it, and it turns from red to violet.'
                      : `These ${spelled(items.length)} hold up the most, so start here. Each one you assign turns from red to violet.`}
              </p>
            </div>
            {editor && ready.length > 0 && (
              <button
                type="button"
                className={`${ui.main} ${styles.all}`}
                disabled={save.isPending}
                onClick={() => save.mutate(ready)}
              >
                {ready.length === items.length && ready.length > 1
                  ? `Accept all ${ready.length} suggestions`
                  : ready.length === 1
                    ? 'Accept the suggestion'
                    : `Accept ${ready.length === left.length ? 'the other' : 'these'} ${ready.length}`}
              </button>
            )}
            <Mistake error={save.error} />
            {items.length > 0 && (
              <SceneStage scene={scene} labels={NO_LABELS} title="Assets without an owner" most={1} />
            )}
          </>
        )}
      </section>
      <main className={styles.area}>
        <div className={`light ${ui.sheet}`}>
          {full && (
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
          )}
          {list.isPending || (list.isPlaceholderData && items.length === 0) ? (
            <Loading />
          ) : list.isError ? (
            <Failure error={list.error} retry={() => void list.refetch()} />
          ) : items.length === 0 ? (
            <div className={ui.state}>
              <h2>{q ? 'Nothing here matches' : 'Everything has an owner'}</h2>
              <p>
                {q
                  ? 'Clear the filter to see everything again.'
                  : 'New assets without an owner show up here after a sync.'}
              </p>
            </div>
          ) : (
            <>
              <table className={ui.table}>
                <caption className="unseen">Assets without an owner</caption>
                <thead>
                  <tr>
                    <th scope="col" style={{ width: '31%' }}>
                      Asset
                    </th>
                    <th scope="col" style={{ width: '13%' }}>
                      Holds up
                    </th>
                    <th scope="col" style={{ width: '21%' }}>
                      Best clue
                    </th>
                    <th scope="col" style={{ width: '35%' }}>
                      Owner
                    </th>
                  </tr>
                </thead>
                <tbody>
                  {items.map((item) => (
                    <Row
                      key={item.group.id}
                      item={item}
                      team={teamOf(item)}
                      owned={owned.get(item.group.id)}
                      open={open === item.group.id}
                      editor={editor}
                      busy={save.isPending}
                      onOpen={(on) => setOpen(on ? item.group.id : '')}
                      onPick={(team) => {
                        setPicked((old) => new Map(old).set(item.group.id, team));
                        setOpen('');
                      }}
                      onAssign={(team) => save.mutate([{ item, team }])}
                    />
                  ))}
                </tbody>
              </table>
              {full ? (
                <Pager
                  first={start + 1}
                  shown={items.length}
                  total={total + owned.size}
                  onPrevious={
                    start > 0
                      ? () =>
                          void navigate({
                            to: '/no-owner',
                            search: {
                              all: 'yes',
                              ...(q ? { q } : {}),
                              ...(start > PAGE ? { cursor: String(start - PAGE) } : {}),
                            },
                          })
                      : undefined
                  }
                  onNext={
                    total > start + left.length
                      ? () => {
                          setRound(round + 1);
                          // What got an owner here is not in the list any more, so the rest has moved up.
                          void navigate({
                            to: '/no-owner',
                            search: { all: 'yes', ...(q ? { q } : {}), cursor: String(start + left.length) },
                          });
                        }
                      : undefined
                  }
                >
                  <DownloadList list="unowned" q={q} />
                </Pager>
              ) : (
                <p className={styles.shown}>
                  {owned.size > 0
                    ? `${number(owned.size)} assigned just now, ${number(total)} still to go.`
                    : `Showing ${number(items.length)} of ${number(total)}, highest impact first.`}
                  {total > items.length - owned.size && (
                    <Link to="/no-owner" search={{ all: 'yes' }}>
                      See the full list
                    </Link>
                  )}
                </p>
              )}
            </>
          )}
        </div>
      </main>
    </>
  );
};

interface RowProps {
  readonly item: Item;
  readonly team: Team | undefined;
  readonly owned: Team | undefined;
  readonly open: boolean;
  readonly editor: boolean;
  readonly busy: boolean;
  readonly onOpen: (open: boolean) => void;
  readonly onPick: (team: Option) => void;
  readonly onAssign: (team: Team | null) => void;
}

const Row = ({ item, team, owned, open, editor, busy, onOpen, onPick, onAssign }: RowProps) => {
  const { group } = item;
  return (
    <tr className={styles.row}>
      <th scope="row">
        <span className={styles.asset}>
          <Icon
            path={typeIcon(group.type).path}
            size={26}
            weight={1.75}
            colour={owned ? 'var(--ground)' : 'var(--coral-icon)'}
          />
          <span>
            <span className={ui.name}>{group.name}</span>
            <span className={ui.sub}>
              {kind(group)}
              {item.with.length > 0 && `, with its ${and([...new Set(item.with.map((one) => inside(one.typeName)))])}`}
            </span>
          </span>
        </span>
      </th>
      <td className={styles.holds}>
        {number(item.holdsAssets)}
        <Link
          to="/teams/$team"
          params={{ team: NOBODY }}
          search={{ asset: group.id }}
          className={styles.see}
          aria-label={`See map of ${group.name}`}
        >
          See map
        </Link>
      </td>
      <td className={ui.muted}>{item.suggestion?.reason ?? 'No clue points to one team'}</td>
      <td>
        {owned ? (
          <span className={styles.done}>
            <span className={ui.grow}>
              Now with <strong>{owned.name}</strong>
            </span>
            <button type="button" className={ui.lite} disabled={busy} onClick={() => onAssign(null)}>
              Undo
            </button>
          </span>
        ) : !editor ? (
          <span className={ui.muted}>{team ? `Maybe ${team.name}` : 'Unknown'}</span>
        ) : open ? (
          <OwnerPicker
            label={`Owner for ${group.name}`}
            suggested={item.suggestion?.team.id}
            onPick={onPick}
            onClose={() => onOpen(false)}
          />
        ) : (
          <span className={styles.choose}>
            <button
              type="button"
              className={styles.select}
              aria-label={`Owner for ${group.name}, ${team?.name ?? 'nobody chosen'}. Change`}
              onClick={() => onOpen(true)}
            >
              <span>{team?.name ?? 'Choose a team'}</span>
              <Icon name="down" size={18} />
            </button>
            <button type="button" className={ui.solid} disabled={!team || busy} onClick={() => team && onAssign(team)}>
              Assign
            </button>
          </span>
        )}
      </td>
    </tr>
  );
};
