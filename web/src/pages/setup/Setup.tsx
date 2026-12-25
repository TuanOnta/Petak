// Step 1: where assets come from.

import { useMutation, useQuery } from '@tanstack/react-query';
import { getRouteApi, Link, useNavigate } from '@tanstack/react-router';
import { type ChangeEvent, useMemo, useState } from 'react';
import { answer, api, type Schemas, sendFile } from '../../api/client';
import { client, queries } from '../../api/queries';
import { FAILED, flowColour, NORMAL } from '../../city/palette';
import type { SceneInput } from '../../city/scene';
import { typeIcon } from '../../icons';
import { Icon } from '../../ui/Icon';
import { CopyButton, Failure, Mistake, ui, useTitle } from '../../ui/parts';
import { count, number } from '../../ui/words';
import { SceneStage } from '../shared/Stage';
import { useCan } from '../shared/session';
import { freeName } from './names';
import styles from './Setup.module.css';

const route = getRouteApi('/shell/setup');

type Kind = Schemas['KindOfSource'];

const COMMAND = 'kubectl apply -f petak-collector.yaml';

const OPTIONS = [
  {
    id: 'kubernetes',
    name: 'Kubernetes',
    about: 'Assets and connections fill in on their own',
    icon: 'workload',
    soon: false,
  },
  { id: 'csv', name: 'CSV file', about: 'For on-prem servers and older records', icon: 'server', soon: false },
  { id: 'google', name: 'Google Cloud', about: 'Coming soon', icon: 'load-balancer', soon: true },
  { id: 'api', name: 'API', about: 'Coming soon', icon: 'service', soon: true },
] as const;

/** A small example of what the source will look like. */
const example = (kind: Kind): SceneInput => {
  const cluster = kind === 'kubernetes';
  const spots: readonly (readonly [string, number, number, number])[] = cluster
    ? [
        ['load-balancer', 0, 75, 26],
        ['ingress', 150, 75, 40],
        ['service', 300, 0, 40],
        ['service', 300, 150, 40],
        ['workload', 450, 0, 84],
        ['workload', 450, 150, 60],
        ['database', 600, 75, 92],
      ]
    : [
        ['server', 0, 0, 40],
        ['server', 0, 150, 60],
        ['server', 150, 75, 88],
        ['server', 300, 75, 58],
        ['database', 450, 75, 80],
        ['server', 600, 0, 34],
        ['server', 600, 150, 34],
      ];
  const lines: readonly (readonly [number, number, number])[] = cluster
    ? [
        [0, 1, 1],
        [1, 2, 0],
        [1, 3, 1],
        [2, 4, 0],
        [3, 5, 1],
        [4, 6, 0],
        [5, 6, 1],
      ]
    : [
        [0, 2, 0],
        [1, 2, 2],
        [2, 3, 0],
        [3, 4, 0],
      ];
  const middle = (i: number) => ({ x: (spots[i]?.[1] ?? 0) + 32, y: (spots[i]?.[2] ?? 0) + 32 });
  return {
    grounds: [
      {
        id: 'all',
        x: -24,
        y: -24,
        width: 712,
        depth: 312,
        name: [cluster ? 'Your cluster' : 'Your servers'],
        text: 40,
      },
    ],
    buildings: spots.map(([type, x, y, height], i) => {
      const { shape, path } = typeIcon(type);
      return { id: String(i), shape, icon: path, x, y, size: 64, height, tone: !cluster && i > 4 ? FAILED : NORMAL };
    }),
    lines: lines.map(([from, to, colour], i) => {
      const [a, b] = [middle(from), middle(to)];
      const turn = a.x + 75;
      return {
        id: String(i),
        points: [a, { x: turn, y: a.y }, { x: turn, y: b.y }, b],
        colour: flowColour(colour),
        running: true,
      };
    }),
  };
};

const NO_LABELS = new Map();

export const Setup = () => {
  useTitle('Add a source');
  const { kind: chosen, source } = route.useSearch();
  const navigate = useNavigate();
  const admin = useCan('admin');
  const known = useQuery(queries.sources()).data?.items.find((one) => one.id === source);
  const kind: Kind = known?.kind ?? (chosen === 'csv' ? 'csv' : 'kubernetes');
  const scene = useMemo(() => example(kind), [kind]);
  return (
    <>
      <section className={styles.side}>
        <p className={styles.stepNumber}>{known ? 'A newer file' : 'Step 1 of 2'}</p>
        <h1 className={styles.title}>{known ? known.name : 'Where do your assets live?'}</h1>
        <p className={styles.lead}>
          {known
            ? 'The new file replaces the old one. What it no longer lists is marked as not seen, and what people decided stays.'
            : 'Connect once and the city builds itself. You never enter assets one by one.'}
        </p>
        {!known && (
          <fieldset className={styles.options}>
            <legend className="unseen">Source</legend>
            {OPTIONS.map((option) => (
              <label key={option.id} className={styles.option} data-on={option.id === kind} data-soon={option.soon}>
                <input
                  type="radio"
                  name="source"
                  checked={option.id === kind}
                  disabled={option.soon}
                  onChange={() => void navigate({ to: '/setup', search: { kind: option.id }, replace: true })}
                />
                <Icon path={typeIcon(option.icon).path} size={28} weight={1.75} />
                <span>
                  <span className={styles.optionName}>{option.name}</span>
                  <span className={styles.optionAbout}>{option.about}</span>
                </span>
              </label>
            ))}
          </fieldset>
        )}
        <Link to="/manage/sources" className={`${ui.text} ${styles.leave}`}>
          <Icon name="back" />
          All sources
        </Link>
      </section>
      <main className={styles.area}>
        <SceneStage
          // Another source builds another example.
          key={kind}
          scene={scene}
          labels={NO_LABELS}
          title={kind === 'csv' ? 'An example of servers' : 'An example of a cluster'}
          most={1.1}
          rise
        />
        <div className={`light ${ui.sheet} ${styles.sheet}`}>
          {!admin ? (
            <p>Only an admin can add sources. Ask one of them.</p>
          ) : kind === 'kubernetes' ? (
            <Cluster />
          ) : (
            <File key={source ?? 'new'} source={known} />
          )}
        </div>
      </main>
    </>
  );
};

const Cluster = () => {
  const navigate = useNavigate();
  const [name, setName] = useState('Production cluster');
  const create = useMutation({
    mutationFn: () => answer(api.POST('/api/sources', { body: { kind: 'kubernetes', name } })),
    onSuccess: () => client.invalidateQueries({ queryKey: ['sources'] }),
  });
  const made = create.data;
  return (
    <>
      <div className={styles.cluster}>
        <div className={styles.column}>
          {made ? (
            <>
              <h2 className={styles.heading}>Run this on your cluster</h2>
              <Download name="petak-collector.yaml" text={made.collectorFile ?? ''} />
              <code className={styles.code}>{COMMAND}</code>
              <div className={styles.inline}>
                <CopyButton text={COMMAND} label="Copy" className={ui.lite} />
                <span className={ui.muted}>Access is read-only.</span>
              </div>
              <p className={ui.warn}>
                The file holds the token of this source, and petak shows it only now. Keep it like a password.
              </p>
            </>
          ) : (
            <form
              className={styles.column}
              onSubmit={(event) => {
                event.preventDefault();
                create.mutate();
              }}
            >
              <h2 className={styles.heading}>Give the cluster a name</h2>
              <label className={ui.field}>
                Name
                <input required maxLength={80} value={name} onChange={(event) => setName(event.target.value)} />
              </label>
              <Mistake error={create.error} />
              <button
                type="submit"
                className={`${ui.solid} ${styles.start}`}
                disabled={create.isPending || !name.trim()}
              >
                Create the file for it
              </button>
            </form>
          )}
        </div>
        <div>
          <h3 className={styles.small}>What we read</h3>
          <p>Names, labels, and addresses</p>
          <p>What connects to what</p>
          <p>Namespaces and nodes</p>
        </div>
        <div>
          <h3 className={styles.small}>What we never read</h3>
          <p>Secret values</p>
          <p>Environment variables</p>
          <p>Application logs</p>
        </div>
      </div>
      {made && (
        <button
          type="button"
          className={`${ui.solid} ${styles.go}`}
          onClick={() => void navigate({ to: '/setup/scan', search: { source: made.id } })}
        >
          Start scanning
        </button>
      )}
    </>
  );
};

/** Offers a text as a file. */
export const Download = ({ name, text }: { name: string; text: string }) => {
  const save = () => {
    const url = URL.createObjectURL(new Blob([text], { type: 'application/yaml' }));
    const link = document.createElement('a');
    link.href = url;
    link.download = name;
    link.click();
    setTimeout(() => URL.revokeObjectURL(url), 1000);
  };
  return (
    <button type="button" className={`${ui.solid} ${styles.start}`} onClick={save}>
      <Icon name="file" />
      Download {name}
    </button>
  );
};

const COLUMNS = [
  ['name', 'Asset name'],
  ['type', 'Type'],
  ['id', 'Stable ID'],
  ['team', 'Owner team'],
  ['called_by', 'Called by'],
  ['runs_on', 'Runs on'],
  ['namespace', 'Namespace'],
  ['technology', 'Technology'],
  ['address', 'Address'],
] as const;

/** Two lines are enough to recognise a column. The rest of a long text shows up under a hand. */
const Examples = ({ texts }: { texts: readonly string[] }) => {
  const all = texts.filter(Boolean).join(', ') || 'Empty';
  return (
    <span className={styles.examples} title={all}>
      {all}
    </span>
  );
};

const File = ({ source }: { source: Schemas['SourceItem'] | undefined }) => {
  const navigate = useNavigate();
  const [file, setFile] = useState<Blob & { name: string }>();
  const [made, setMade] = useState(source?.id);
  const [check, setCheck] = useState<Schemas['CsvCheck']>();
  const query = (columns: readonly (string | null | undefined)[]) =>
    `?columns=${columns.map((one) => one ?? '').join(',')}`;

  const checking = useMutation({
    mutationFn: async ({
      chosen,
      columns,
    }: {
      chosen: Blob & { name: string };
      columns?: readonly (string | null | undefined)[];
    }) => {
      let id = made;
      if (!id) {
        const names = (await client.fetchQuery(queries.sources())).items.map((one) => one.name);
        const name = freeName(chosen.name.replace(/\.csv$/i, ''), names);
        id = (await answer(api.POST('/api/sources', { body: { kind: 'csv', name } }))).id;
        setMade(id);
        void client.invalidateQueries({ queryKey: ['sources'] });
      }
      return sendFile<Schemas['CsvCheck']>(`/api/sources/${id}/csv/check${columns ? query(columns) : ''}`, chosen);
    },
    onSuccess: setCheck,
  });
  const importing = useMutation({
    mutationFn: () => {
      if (!file || !made || !check) throw new Error('nothing to import');
      return sendFile<Schemas['CsvImport']>(
        `/api/sources/${made}/csv/import${query(check.columns.map((column) => column.holds))}`,
        file,
      );
    },
    onSuccess: async () => {
      await client.invalidateQueries({ predicate: (one) => one.queryKey[0] !== 'session' });
      void navigate({ to: '/setup/scan', search: { source: made ?? '' } });
    },
  });

  const choose = (event: ChangeEvent<HTMLInputElement>) => {
    const chosen = event.target.files?.[0];
    // The same file can be chosen again after it was changed.
    event.target.value = '';
    if (!chosen) return;
    setFile(chosen);
    setCheck(undefined);
    importing.reset();
    checking.mutate({ chosen });
  };
  const hold = (place: number, what: string) => {
    if (!check || !file) return;
    // A column can only hold one thing, and one thing is only in one column.
    const columns = check.columns.map((column, i) => (i === place ? what : column.holds === what ? '' : column.holds));
    setCheck({ ...check, columns: check.columns.map((column, i) => ({ ...column, holds: columns[i] || null })) });
    checking.mutate({ chosen: file, columns });
  };
  const input = (label: string) => (
    <input id="csv" type="file" accept=".csv,text/csv" className="unseen" aria-label={label} onChange={choose} />
  );

  if (!file) {
    return (
      <div className={styles.column}>
        <h2 className={styles.heading}>Choose a file</h2>
        <p className={ui.muted}>
          One row is one asset, and the first row holds the names of the columns. petak needs a name and a type. It can
          also read an ID, a team, what calls the asset, and where it runs.
        </p>
        <label htmlFor="csv" className={`${ui.solid} ${styles.start} ${styles.pick}`}>
          <Icon name="file" />
          Choose a CSV file
          {input('Choose a CSV file')}
        </label>
      </div>
    );
  }
  return (
    <>
      <div className={styles.file}>
        <div className={styles.column}>
          <h2 className={styles.heading}>Match your columns</h2>
          <p className={ui.muted}>
            {file.name}
            {check && `, ${count(check.rows, 'row')}. Check our guesses first.`}
          </p>
          {checking.isPending && !check && <p role="status">Checking every row</p>}
          <Mistake error={checking.error ?? importing.error} />
          {check?.blocked && <p className={ui.warn}>{check.blocked}</p>}
          {check && !check.blocked && check.problemCount > 0 && (
            <div className={ui.warn}>
              {count(check.problemCount, 'row has', 'rows have')} a problem and will be left out. Nothing will be marked
              as missing.
              <ul className={styles.problems}>
                {check.problems.slice(0, 100).map((problem) => (
                  <li key={`${problem.row} ${problem.message}`}>
                    Row {number(problem.row)}: {problem.message}
                  </li>
                ))}
                {check.problemCount > 100 && <li>And {number(check.problemCount - 100)} more</li>}
              </ul>
            </div>
          )}
          <label htmlFor="csv" className={`${ui.lite} ${styles.start} ${styles.pick}`}>
            Choose another file
            {input('Choose another file')}
          </label>
        </div>
        {check && (
          <div className={styles.columns}>
            <table className={`${ui.table} ${styles.mapping}`}>
              <caption className="unseen">What every column holds</caption>
              <thead>
                <tr>
                  <th scope="col" style={{ width: '30%' }}>
                    Column
                  </th>
                  <th scope="col">Example</th>
                  <th scope="col" style={{ width: 164 }}>
                    Becomes
                  </th>
                </tr>
              </thead>
              <tbody>
                {check.columns.map((column, i) => (
                  // biome-ignore lint/suspicious/noArrayIndexKey: two columns can have the same name, but they never change places
                  <tr key={i}>
                    <th scope="row">{column.name || `Column ${i + 1}`}</th>
                    <td className={ui.muted}>
                      <Examples texts={column.examples} />
                    </td>
                    <td>
                      <select
                        className={ui.input}
                        aria-label={`What the ${column.name} column becomes`}
                        value={column.holds ?? ''}
                        onChange={(event) => hold(i, event.target.value)}
                      >
                        {COLUMNS.map(([id, name]) => (
                          <option key={id} value={id}>
                            {name}
                          </option>
                        ))}
                        <option value="">Leave out</option>
                      </select>
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        )}
      </div>
      {check && (
        <button
          type="button"
          className={`${ui.solid} ${styles.go}`}
          disabled={Boolean(check.blocked) || checking.isPending || importing.isPending}
          onClick={() => importing.mutate()}
        >
          {importing.isPending ? 'Importing' : `Import ${count(check.good, 'asset')}`}
        </button>
      )}
    </>
  );
};

const scan = getRouteApi('/shell/setup/scan');

/** What happens between step 1 and step 2: petak reads the source, and says what it could not read. */
export const Scan = () => {
  useTitle('Reading your assets');
  const { source: id } = scan.useSearch();
  const sources = useQuery({ ...queries.sources(), refetchInterval: 2000 });
  const source = sources.data?.items.find((one) => one.id === id);
  const run = source?.lastRun;
  const done = run?.state === 'complete' || run?.state === 'partial';
  const scene = useMemo(() => example(source?.kind ?? 'kubernetes'), [source?.kind]);
  if (sources.isError) return <Failure error={sources.error} retry={() => void sources.refetch()} />;
  if (sources.isSuccess && !source) {
    return (
      <div className={ui.state}>
        <h2>This source is gone</h2>
        <Link to="/setup" className={ui.main}>
          Add a source
        </Link>
      </div>
    );
  }
  return (
    <>
      <section className={styles.side}>
        <p className={styles.stepNumber}>Step 1 of 2</p>
        <h1 className={styles.title} aria-live="polite">
          {!run
            ? 'Waiting for the first scan'
            : run.state === 'running'
              ? 'Reading'
              : run.state === 'failed'
                ? 'That scan did not work'
                : `Found ${count(run.seen, 'asset')}`}
        </h1>
        <p className={styles.lead}>
          {!run
            ? `As soon as the collector in ${source?.name ?? 'your cluster'} is running, its assets show up here. The first scan can take a minute.`
            : run.state === 'running'
              ? 'petak is saving what it found. You can leave this page, and it goes on.'
              : run.state === 'failed'
                ? 'Nothing was changed. petak tries again by itself with the next scan.'
                : run.state === 'partial'
                  ? 'Some of it could not be read. What petak did find is on the map, and nothing was marked as missing.'
                  : 'Everything could be read.'}
        </p>
        <div className={styles.buttons}>
          <Link to="/setup" className={ui.quiet}>
            Back
          </Link>
          {done && (
            <Link to="/setup/teams" className={ui.main}>
              Continue
            </Link>
          )}
        </div>
      </section>
      <main className={styles.area}>
        <SceneStage
          key={done ? 'done' : 'reading'}
          scene={scene}
          labels={NO_LABELS}
          title="An example"
          most={1.1}
          rise
        />
        <div className={`light ${ui.sheet} ${styles.sheet}`} role="status">
          {!run ? (
            <div className={styles.column}>
              <h2 className={styles.heading}>Nothing arrived yet</h2>
              <p>
                Check that the collector runs with <code className={styles.word}>kubectl -n petak get pods</code>, and
                what it says with <code className={styles.word}>kubectl -n petak logs deploy/petak-collector</code>.
              </p>
            </div>
          ) : (
            <div className={styles.column}>
              <h2 className={styles.heading}>
                {run.problems.length > 0 ? 'What we could not read' : done ? 'Nothing went wrong' : 'Working on it'}
              </h2>
              {run.problems.length > 0 ? (
                <ul className={styles.problems}>
                  {run.problems.map((problem) => (
                    <li key={problem}>{problem}</li>
                  ))}
                </ul>
              ) : (
                <p>
                  {done
                    ? `${count(run.seen, 'asset')}, ${number(run.added)} of them new.`
                    : 'This page changes by itself.'}
                </p>
              )}
            </div>
          )}
        </div>
      </main>
    </>
  );
};
