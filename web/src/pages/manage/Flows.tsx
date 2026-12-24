import { useMutation, useQuery } from '@tanstack/react-query';
import { Link } from '@tanstack/react-router';
import { useState } from 'react';
import { answer, api, type Schemas } from '../../api/client';
import { queries, refreshMap } from '../../api/queries';
import { flowColour } from '../../city/palette';
import { Empty, Failure, Loading, Mistake, ui, useTitle } from '../../ui/parts';
import { count } from '../../ui/words';
import { useCan } from '../shared/session';
import { Head, Sure } from './Manage';
import styles from './Manage.module.css';

const COLOURS = ['Green', 'Pink', 'Blue', 'Orange'] as const;

export const Flows = () => {
  useTitle('Flows');
  const editor = useCan('editor');
  const flows = useQuery(queries.flows());
  const save = useMutation({
    mutationFn: ({ id, name, color, edges }: Schemas['FlowItem']) =>
      answer(api.PATCH('/api/flows/{id}', { params: { path: { id } }, body: { name, color, edges } })),
    onSuccess: refreshMap,
  });
  const remove = useMutation({
    mutationFn: (id: string) => answer(api.DELETE('/api/flows/{id}', { params: { path: { id } } })),
    onSuccess: refreshMap,
  });
  if (flows.isPending) return <Loading />;
  if (flows.isError) return <Failure error={flows.error} retry={() => void flows.refetch()} />;
  const items = flows.data.items;
  return (
    <>
      <Head
        title="Flows"
        about="A flow is a journey that people have named, such as Checkout. It is a coloured line on every map."
      >
        {editor && (
          <Link to="/routes" className={ui.solid}>
            Find a route to name
          </Link>
        )}
      </Head>
      <Mistake error={save.error ?? remove.error} />
      {items.length === 0 ? (
        <Empty title="No flows yet">
          <p>
            No source tells us which journey a request belongs to, so all lines are white. Find a route from one asset
            to another, and give it a name.
          </p>
        </Empty>
      ) : (
        <table className={ui.table}>
          <caption className="unseen">Flows</caption>
          <thead>
            <tr>
              <th scope="col">Flow</th>
              <th scope="col">Colour</th>
              <th scope="col">Runs along</th>
              {editor && <th scope="col">Change</th>}
            </tr>
          </thead>
          <tbody>
            {items.map((flow) => (
              <Row
                key={flow.id}
                flow={flow}
                editor={editor}
                busy={save.isPending || remove.isPending}
                onSave={save.mutate}
                onRemove={() => remove.mutate(flow.id)}
              />
            ))}
          </tbody>
        </table>
      )}
    </>
  );
};

const Row = ({
  flow,
  editor,
  busy,
  onSave,
  onRemove,
}: {
  flow: Schemas['FlowItem'];
  editor: boolean;
  busy: boolean;
  onSave: (flow: Schemas['FlowItem']) => void;
  onRemove: () => void;
}) => {
  const [name, setName] = useState<string>();
  const rename = () => {
    if (name?.trim() && name.trim() !== flow.name) onSave({ ...flow, name: name.trim() });
    setName(undefined);
  };
  return (
    <tr>
      <th scope="row">
        {name === undefined ? (
          flow.name
        ) : (
          <input
            className={styles.input}
            aria-label={`New name for ${flow.name}`}
            autoFocus
            maxLength={40}
            value={name}
            onChange={(event) => setName(event.target.value)}
            onKeyDown={(event) => {
              if (event.key === 'Enter') rename();
              if (event.key === 'Escape') setName(undefined);
            }}
          />
        )}
      </th>
      <td>
        {editor ? (
          <span className={styles.colours}>
            {COLOURS.map((colour, i) => (
              <button
                key={colour}
                type="button"
                aria-label={`${colour} for ${flow.name}`}
                aria-pressed={flow.color === i}
                disabled={busy}
                onClick={() => flow.color !== i && onSave({ ...flow, color: i })}
              >
                <span className={styles.swatch} style={{ background: flowColour(i) }} />
              </button>
            ))}
          </span>
        ) : (
          <>
            <span className={styles.swatch} style={{ background: flowColour(flow.color) }} /> {COLOURS[flow.color]}
          </>
        )}
      </td>
      <td>{flow.edges.length > 0 ? count(flow.edges.length, 'connection') : 'Nothing any more'}</td>
      {editor && (
        <td>
          <div className={styles.actions}>
            {name === undefined ? (
              <button type="button" className={styles.small} onClick={() => setName(flow.name)}>
                Rename
              </button>
            ) : (
              <button type="button" className={styles.small} disabled={busy} onClick={rename}>
                Save the name
              </button>
            )}
            <Sure label="Delete" ask="Its connections stay." yes="Delete it" busy={busy} onYes={onRemove} />
          </div>
        </td>
      )}
    </tr>
  );
};
