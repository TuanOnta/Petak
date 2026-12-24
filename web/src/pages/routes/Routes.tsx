import { useMutation, useQuery } from '@tanstack/react-query';
import { getRouteApi, useNavigate } from '@tanstack/react-router';
import { type FormEvent, useMemo, useState } from 'react';
import { answer, api, type Schemas } from '../../api/client';
import { queries, refreshMap } from '../../api/queries';
import { flowColour } from '../../city/palette';
import { typeIcon } from '../../icons';
import { Icon } from '../../ui/Icon';
import { type Option, Picker } from '../../ui/Picker';
import { Failure, Loading, Mistake, ui, useSettled, useTitle } from '../../ui/parts';
import { and, count, few, kindAndOwner, number, spelled } from '../../ui/words';
import city from '../city/City.module.css';
import { lead, nothing } from '../shared/Finder';
import { AsMapOrList, TeamStage } from '../shared/Stage';
import { useCan } from '../shared/session';
import styles from './Routes.module.css';

const route = getRouteApi('/shell/routes');

type Found = Schemas['FoundRoutes'];
type Side = 'from' | 'to';

export const Routes = () => {
  const { from, to, pick } = route.useSearch();
  const navigate = useNavigate();
  const found = useQuery({ ...queries.routes(from ?? '', to ?? ''), enabled: Boolean(from && to && from !== to) });
  const go = (search: { from?: string | undefined; to?: string | undefined; pick?: string }) => {
    const { from: a, to: b, pick: side } = search;
    return navigate({
      to: '/routes',
      search: { ...(a ? { from: a } : {}), ...(b ? { to: b } : {}), ...(side ? { pick: side } : {}) },
    });
  };
  // Whatever is still missing is asked for first.
  const side: Side | undefined = pick === 'from' || pick === 'to' ? pick : !from ? 'from' : !to ? 'to' : undefined;
  const data = found.isPlaceholderData ? undefined : found.data;
  useTitle(data ? `${data.from.name} to ${data.to.name}` : 'Routes');
  const same = Boolean(from) && from === to;
  return (
    <>
      <section className={styles.side} aria-label="Details">
        {side ? (
          <Choose
            key={side}
            side={side}
            other={side === 'from' ? to : from}
            onCancel={from && to ? () => void go({ from, to }) : undefined}
            onPick={(id) => void go(side === 'from' ? { from: id, to } : { from, to: id })}
          />
        ) : (
          <div className={styles.words}>
            <div className={styles.ends}>
              <End
                label="From"
                id={from ?? ''}
                asset={data?.from}
                onChange={() => void go({ from, to, pick: 'from' })}
              />
              <End label="To" id={to ?? ''} asset={data?.to} onChange={() => void go({ from, to, pick: 'to' })} />
              <button
                type="button"
                className={`${ui.text} ${styles.swap}`}
                onClick={() => void go({ from: to, to: from })}
              >
                <Icon name="swap" />
                Swap them
              </button>
            </div>
            {same && (
              <div className={styles.answer}>
                <h1 className={styles.title}>Both ends are the same</h1>
                <p className={ui.lead}>Pick a different asset in either box to see how the two connect.</p>
              </div>
            )}
            {data && <Answer found={data} />}
          </div>
        )}
      </section>
      <main className={styles.area}>
        {side || same ? (
          <Hint side={side} />
        ) : found.isError ? (
          <Failure error={found.error} retry={() => void found.refetch()} />
        ) : found.data ? (
          <Drawing found={found.data} />
        ) : (
          <Loading what="Looking for routes" />
        )}
      </main>
    </>
  );
};

const Hint = ({ side }: { side: Side | undefined }) => (
  <div className={`${ui.state} ${styles.hint}`}>
    <h2>How does one asset reach another?</h2>
    <p className={ui.lead}>
      {side === 'to' ? 'Choose where the route ends.' : 'Choose where the route starts, and then where it ends.'} petak
      shows the shortest ways between them, and how it knows about every step.
    </p>
  </div>
);

const Choose = ({
  side,
  other,
  onPick,
  onCancel,
}: {
  side: Side;
  other: string | undefined;
  onPick: (id: string) => void;
  onCancel: (() => void) | undefined;
}) => {
  const [text, setText] = useState('');
  const settled = useSettled(text.trim(), 120);
  // The natural direction counts first: a start sits before the end it calls.
  const end = other ? (side === 'from' ? { to: other } : { from: other }) : {};
  const targets = useQuery(queries.targets(end, settled));
  const name = useQuery({ ...queries.asset(other ?? ''), enabled: Boolean(other) }).data?.name;
  const items = targets.data?.items ?? [];
  const options: Option[] = items.map(({ asset, steps, reversed }) => ({
    id: asset.id,
    name: asset.name,
    sub: kindAndOwner(asset),
    icon: typeIcon(asset.type).path,
    end: other && (
      <span className={styles.far} data-near={typeof steps === 'number'}>
        {typeof steps === 'number' ? count(steps, 'step') : reversed ? 'Reversed' : 'No route'}
      </span>
    ),
  }));
  const total = targets.data?.total ?? 0;
  const connected = targets.data?.connected ?? 0;
  const heading = () => {
    if (settled && total === 0) return nothing(settled);
    if (settled) return lead(targets.data?.fit, settled) ?? count(total, 'match', 'matches');
    if (!name) return 'Any asset can be one end';
    if (connected === 0) return side === 'from' ? `Nothing reaches ${name}` : `${name} reaches nothing`;
    return side === 'from' ? `These reach ${name}` : `${name} reaches these`;
  };
  const note = () => {
    if (settled && total === 0) return 'Check the spelling, or try a type or team, such as “database” or “payment”.';
    if (total > items.length) return `Showing the ${items.length} nearest of ${number(total)}. Type to narrow it down.`;
    return settled || !other ? '' : 'Type to search every other asset too.';
  };
  return (
    <div className={styles.choose}>
      <div className={styles.ask}>
        <h1 className={styles.question}>{side === 'from' ? 'Start from' : 'Go to'}</h1>
        {onCancel && (
          <button type="button" className={ui.text} onClick={onCancel}>
            Cancel
          </button>
        )}
      </div>
      <Picker
        label={side === 'from' ? 'Start from' : 'Go to'}
        placeholder="Name, type, or team"
        text={text}
        onText={setText}
        options={options}
        open
        onPick={(option) => onPick(option.id)}
        onClose={onCancel}
        autoFocus
        field={styles.field}
        iconSize={22}
        heading={
          <p aria-live="polite" className={styles.heading}>
            {targets.isError ? 'The search did not work. Try again.' : targets.data ? heading() : 'Looking'}
          </p>
        }
        note={<p className={`${ui.sub} ${styles.note}`}>{note()}</p>}
      />
    </div>
  );
};

const End = ({
  label,
  id,
  asset,
  onChange,
}: {
  label: string;
  id: string;
  asset: Schemas['GroupRef'] | undefined;
  onChange: () => void;
}) => {
  // The name is there at once when the asset was looked at before.
  const known = useQuery({ ...queries.asset(id), enabled: !asset && id !== '' }).data;
  const shown =
    asset ??
    (known ? { name: known.name, type: known.type, typeName: known.typeName, team: known.owner.team } : undefined);
  return (
    <div className={styles.end}>
      <span id={`end-${label}`} className={styles.label}>
        {label}
      </span>
      <button type="button" className={styles.box} onClick={onChange} aria-describedby={`end-${label}`}>
        <Icon path={typeIcon(shown?.type ?? 'unknown').path} size={26} weight={1.75} colour="var(--yellow)" />
        <span className={ui.grow}>
          <span className={styles.name}>{shown?.name ?? 'Looking'}</span>
          <span className={ui.sub}>{shown && kindAndOwner(shown)}</span>
        </span>
        <span className={styles.change}>Change</span>
      </button>
    </div>
  );
};

/** What the routes mean, in words. */
export const meaning = (found: Found): string => {
  const [start, end] = found.reversed ? [found.to.name, found.from.name] : [found.from.name, found.to.name];
  if (found.total === 0) {
    const both = found.commonCallers.map((group) => group.name);
    return both.length > 0
      ? `Neither calls the other, but both receive requests through ${few(both, 3)}.`
      : 'Neither calls the other, and nothing we know of calls them both.';
  }
  const turned = found.reversed ? `It runs the other way round from what you picked: ${start} needs ${end}. ` : '';
  const many = found.moreThan ? `more than ${number(found.total)}` : spelled(found.total);
  const routes =
    found.total === 1 && !found.moreThan
      ? 'There is one route. '
      : `There are ${many} routes${found.total > 3 || found.moreThan ? ', and these are the three shortest' : ''}. `;
  const direct = found.routes[0]?.length === 2;
  // A workload and the Service in front of it often have the same name. Nobody needs to read it twice.
  const shared = [...new Set(found.sharedGroups.map((group) => group.name))];
  if (found.total === 1 && !found.moreThan) {
    return (
      turned +
      routes +
      (direct ? 'They connect directly, with nothing in between.' : 'If anything on it fails, the connection is lost.')
    );
  }
  if (shared.length > 0)
    return `${turned}${routes}All of them pass through ${shared.length > 4 ? few(shared, 3) : and(shared)}, so a failure there cuts every one.`;
  return `${turned}${routes}They share nothing in between, so one can fail without touching the other. They may still do different jobs, so don’t read this as a backup.`;
};

const Answer = ({ found }: { found: Found }) => {
  const editor = useCan('editor');
  const [start, end] = found.reversed ? [found.to.name, found.from.name] : [found.from.name, found.to.name];
  return (
    <div className={styles.answer}>
      <div aria-live="polite" className={styles.answer}>
        <h1 className={styles.title}>
          <em>{start}</em> {found.total > 0 ? 'reaches' : 'has no route to'} <em>{end}</em>
        </h1>
        <p className={ui.lead}>{meaning(found)}</p>
      </div>
      {found.flows.length > 0 && (
        <ul className={city.flows}>
          {found.flows.map((flow) => (
            <li key={flow.id}>
              <svg aria-hidden="true" width="22" height="6" viewBox="0 0 22 6">
                <path d="M3 3H19" stroke={flowColour(flow.color)} strokeWidth="5" strokeLinecap="round" />
              </svg>
              {flow.name} line
            </li>
          ))}
        </ul>
      )}
      {editor && found.total > 0 && <NameFlow key={`${found.from.id} ${found.to.id}`} found={found} />}
    </div>
  );
};

/** Turns the routes on the screen into a flow, such as Checkout. */
const NameFlow = ({ found }: { found: Found }) => {
  const flows = useQuery(queries.flows()).data?.items ?? [];
  const [open, setOpen] = useState(false);
  const [name, setName] = useState('');
  const known = flows.find((flow) => flow.name.toLowerCase() === name.trim().toLowerCase());
  const edges = found.steps.flatMap((step) =>
    step.proof.filter((proof) => proof.kind !== 'runs_on').map((proof) => proof.id),
  );
  const save = useMutation({
    mutationFn: () => {
      if (known) {
        const all = [...new Set([...known.edges, ...edges])];
        return answer(
          api.PATCH('/api/flows/{id}', {
            params: { path: { id: known.id } },
            body: { name: known.name, color: known.color, edges: all },
          }),
        );
      }
      // The colour that the fewest flows have.
      const used = [0, 1, 2, 3].map((color) => flows.filter((flow) => flow.color === color).length);
      const color = used.indexOf(Math.min(...used));
      return answer(api.POST('/api/flows', { body: { name: name.trim(), color, edges: [...new Set(edges)] } }));
    },
    onSuccess: async () => {
      setOpen(false);
      setName('');
      await refreshMap();
    },
  });
  if (!open) {
    return (
      <button type="button" className={`${ui.text} ${styles.swap}`} onClick={() => setOpen(true)}>
        <Icon name="plus" />
        Name this journey
      </button>
    );
  }
  return (
    <form
      className={styles.flow}
      onSubmit={(event: FormEvent) => {
        event.preventDefault();
        if (name.trim()) save.mutate();
      }}
    >
      <label className={ui.field}>
        What do people use this route for?
        <input
          autoFocus
          list="flows"
          maxLength={40}
          placeholder="Such as Checkout"
          value={name}
          onChange={(event) => setName(event.target.value)}
        />
        <small>{known ? `This adds the route to ${known.name}.` : 'It becomes a coloured line on every map.'}</small>
      </label>
      <datalist id="flows">
        {flows.map((flow) => (
          <option key={flow.id} value={flow.name} />
        ))}
      </datalist>
      <Mistake error={save.error} />
      <div className={styles.buttons}>
        <button type="submit" className={ui.main} disabled={!name.trim() || save.isPending}>
          {known ? 'Add it' : 'Save it'}
        </button>
        <button type="button" className={ui.quiet} onClick={() => setOpen(false)}>
          Cancel
        </button>
      </div>
    </form>
  );
};

/** The map of these routes. It lights up from the start to the end, in the order in which a request passes. */
const alongRoutes = (found: Found) => {
  const steps = new Map<string, number>();
  for (const route of found.routes)
    route.forEach((id, step) => {
      if (step < (steps.get(id) ?? Number.POSITIVE_INFINITY)) steps.set(id, step);
    });
  const buildings = found.buildings.map((one) => ({ ...one, distance: steps.get(one.id) ?? null }));
  return { ...found, buildings, along: true };
};

type Named = Schemas['GroupName'];

/** The name, and what it is when both ends of a step have the same one: "payment, Kubernetes service". */
const Part = ({ of, other, types }: { of: Named; other: Named; types: ReadonlyMap<string, string> }) => (
  <>
    {of.name}
    {of.name === other.name && <span className={ui.sub}>{types.get(of.id)}</span>}
  </>
);

const Drawing = ({ found }: { found: Found }) => {
  const navigate = useNavigate();
  const types = useMemo(() => new Map(found.buildings.map(({ id, typeName }) => [id, typeName])), [found]);
  const [list, setList] = useState(false);
  const map = useMemo(() => alongRoutes(found), [found]);
  return (
    <>
      {!list && (
        <div className={styles.map}>
          {found.buildings.length > 0 ? (
            <TeamStage
              map={map}
              title={`From ${found.from.name} to ${found.to.name}`}
              depth={2}
              corner="left"
              onPick={(building) =>
                void navigate({
                  to: '/teams/$team',
                  params: { team: building.district },
                  search: { asset: building.id },
                })
              }
            />
          ) : (
            <p className={ui.state}>These routes are too long to draw. Every step is in the table below.</p>
          )}
        </div>
      )}
      <AsMapOrList list={list} onChange={setList} />
      {found.steps.length > 0 && (
        <section className={`light ${ui.sheet} ${styles.proof}`} data-alone={list}>
          <h2 className={styles.how}>How we know they’re connected</h2>
          <table className={ui.table}>
            <thead>
              <tr>
                <th scope="col" style={{ width: '27%' }}>
                  Caller
                </th>
                <th scope="col" style={{ width: '27%' }}>
                  Calls
                </th>
                <th scope="col" style={{ width: '18%' }}>
                  Over
                </th>
                <th scope="col" style={{ width: '28%' }}>
                  Found in
                </th>
              </tr>
            </thead>
            <tbody>
              {found.steps.map((step) => (
                <tr key={`${step.from.id} ${step.to.id}`} className={styles.step}>
                  <th scope="row">
                    <Part of={step.from} other={step.to} types={types} />
                  </th>
                  <td className={styles.target}>
                    <Part of={step.to} other={step.from} types={types} />
                  </td>
                  <td>
                    {[...new Set(step.proof.map((proof) => proof.over).filter(Boolean))].join(', ') || (
                      <span className={ui.muted}>Unknown</span>
                    )}
                  </td>
                  <td className={ui.muted}>
                    {[...new Set(step.proof.map((proof) => proof.foundIn ?? proof.source).filter(Boolean))].join(
                      ', ',
                    ) || 'Unknown'}
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
        </section>
      )}
    </>
  );
};
