import { useMutation, useQuery } from '@tanstack/react-query';
import { Link } from '@tanstack/react-router';
import { type FormEvent, useState } from 'react';
import { answer, api, type Schemas } from '../../api/client';
import { client, queries, refreshMap } from '../../api/queries';
import { Empty, Failure, Loading, Mistake, ui, useTitle } from '../../ui/parts';
import { count, number, span, when } from '../../ui/words';
import { Download } from '../setup/Setup';
import { useCan } from '../shared/session';
import { Head, Sure } from './Manage';
import styles from './Manage.module.css';

type Source = Schemas['SourceItem'];

const STATE = {
  running: 'Reading now',
  complete: 'Complete',
  partial: 'Some of it could not be read',
  failed: 'Did not work',
} as const;

export const Sources = () => {
  useTitle('Sources');
  const admin = useCan('admin');
  const sources = useQuery(queries.sources());
  const remove = useMutation({
    mutationFn: (id: string) => answer(api.DELETE('/api/sources/{id}', { params: { path: { id } } })),
    onSuccess: refreshMap,
  });
  const accept = useMutation({
    mutationFn: (id: number) => answer(api.POST('/api/sync-runs/{id}/accept', { params: { path: { id } } })),
    onSuccess: () => client.invalidateQueries({ queryKey: ['sources'] }),
  });
  const [naming, setNaming] = useState<string>();
  const rename = useMutation({
    mutationFn: ({ id, name }: { id: string; name: string }) =>
      answer(api.PATCH('/api/sources/{id}', { params: { path: { id } }, body: { name } })),
    onSuccess: async () => {
      setNaming(undefined);
      await refreshMap();
    },
  });
  const token = useMutation({
    mutationFn: (source: Source) =>
      answer(api.POST('/api/sources/{id}/token', { params: { path: { id: source.id } } })),
  });
  if (sources.isPending) return <Loading />;
  if (sources.isError) return <Failure error={sources.error} retry={() => void sources.refetch()} />;
  const items = sources.data.items;
  return (
    <>
      <Head title="Sources" about="petak only reads from them. It never changes anything there.">
        {admin && (
          <Link to="/setup" className={ui.solid}>
            Add a source
          </Link>
        )}
      </Head>
      <Mistake error={remove.error ?? accept.error ?? token.error} />
      {token.data && (
        <div className={`${ui.warn} ${styles.once}`}>
          The old token has stopped working. This file holds the new one, and petak shows it only now.
          <Download name="petak-collector.yaml" text={token.data.collectorFile ?? ''} />
        </div>
      )}
      {items.length === 0 ? (
        <Empty title="No sources yet">
          <p>Connect a cluster or load a file, and the city builds itself.</p>
        </Empty>
      ) : (
        <table className={ui.table}>
          <caption className="unseen">Sources</caption>
          <thead>
            <tr>
              <th scope="col">Source</th>
              <th scope="col">Assets</th>
              <th scope="col">Last sync</th>
              {admin && <th scope="col">Change</th>}
            </tr>
          </thead>
          <tbody>
            {items.map((source) => {
              const run = source.lastRun;
              return (
                <tr key={source.id} className={styles.top}>
                  <th scope="row">
                    {naming === source.id ? (
                      <NameForm
                        name={source.name}
                        busy={rename.isPending}
                        error={rename.error}
                        onSave={(name) => rename.mutate({ id: source.id, name })}
                        onClose={() => setNaming(undefined)}
                      />
                    ) : (
                      <>
                        {source.name}
                        <span className={ui.sub}>{source.kind === 'csv' ? 'CSV file' : 'Kubernetes'}</span>
                      </>
                    )}
                  </th>
                  <td>{number(source.assets)}</td>
                  <td>
                    {run ? (
                      <>
                        {source.quietSince && (
                          <p className={styles.quiet}>
                            <span className={styles.state} data-state="failed">
                              Nothing has arrived for {span(source.quietSince)}
                            </span>
                            <span className={ui.sub}>
                              The map still shows what was there before. Look at the collector with{' '}
                              <code className={styles.mono}>kubectl -n petak logs deploy/petak-collector</code>
                            </span>
                          </p>
                        )}
                        <span className={styles.state} data-state={run.state}>
                          {STATE[run.state]}
                        </span>
                        <span className={ui.sub}>
                          {when(run.finishedAt ?? run.startedAt)}
                          {run.added > 0 && `, ${number(run.added)} new`}
                          {run.missing > 0 && (
                            <>
                              , <Link to="/manage/missing">{number(run.missing)} not seen any more</Link>
                            </>
                          )}
                        </span>
                        {run.problems.length > 0 && (
                          <details className={styles.problems} open={run.problems.length < 4}>
                            <summary>{count(run.problems.length, 'problem')}</summary>
                            <ul>
                              {run.problems.map((problem) => (
                                <li key={problem}>{problem}</li>
                              ))}
                            </ul>
                          </details>
                        )}
                        {source.acceptSmall && <span className={ui.sub}>The next sync may be smaller.</span>}
                      </>
                    ) : (
                      <span className={ui.muted}>Nothing arrived yet</span>
                    )}
                  </td>
                  {admin && (
                    <td>
                      <div className={styles.actions}>
                        {run?.canAccept && !source.acceptSmall && (
                          <button
                            type="button"
                            className={styles.small}
                            disabled={accept.isPending}
                            onClick={() => accept.mutate(run.id)}
                          >
                            This is right, there are fewer now
                          </button>
                        )}
                        {source.kind === 'csv' ? (
                          <Link to="/setup" search={{ source: source.id }} className={styles.small}>
                            Load a newer file
                          </Link>
                        ) : (
                          <Sure
                            label="New token"
                            ask="The old token stops working at once."
                            yes="Make a new one"
                            busy={token.isPending}
                            onYes={() => token.mutate(source)}
                          />
                        )}
                        {naming !== source.id && (
                          <button
                            type="button"
                            className={styles.small}
                            onClick={() => {
                              rename.reset();
                              setNaming(source.id);
                            }}
                          >
                            Rename
                          </button>
                        )}
                        <Sure
                          label="Delete"
                          ask={`This removes ${count(source.assets, 'asset')} from the map.`}
                          yes="Delete it"
                          busy={remove.isPending}
                          onYes={() => remove.mutate(source.id)}
                        />
                      </div>
                    </td>
                  )}
                </tr>
              );
            })}
          </tbody>
        </table>
      )}
    </>
  );
};

const NameForm = ({
  name,
  busy,
  error,
  onSave,
  onClose,
}: {
  name: string;
  busy: boolean;
  error: unknown;
  onSave: (name: string) => void;
  onClose: () => void;
}) => {
  const [text, setText] = useState(name);
  const submit = (event: FormEvent) => {
    event.preventDefault();
    if (text.trim() === name) onClose();
    else onSave(text);
  };
  return (
    <form className={styles.naming} onSubmit={submit} onKeyDown={(event) => event.key === 'Escape' && onClose()}>
      <input
        className={styles.input}
        aria-label={`New name of ${name}`}
        value={text}
        maxLength={80}
        required
        autoFocus
        onChange={(event) => setText(event.target.value)}
      />
      <span className={styles.actions}>
        <button type="submit" className={styles.small} disabled={busy || text.trim() === ''}>
          Save
        </button>
        <button type="button" className={styles.small} onClick={onClose}>
          Cancel
        </button>
      </span>
      <Mistake error={error} />
    </form>
  );
};
