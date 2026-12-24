import { useMutation, useQuery } from '@tanstack/react-query';
import { Link } from '@tanstack/react-router';
import { type FormEvent, useState } from 'react';
import { answer, api, type Schemas } from '../../api/client';
import { queries, refreshMap } from '../../api/queries';
import { Empty, Failure, Loading, Mistake, ui, useTitle } from '../../ui/parts';
import { count, number } from '../../ui/words';
import { isReachable, Reach } from '../shared/Reach';
import { useCan } from '../shared/session';
import { Head, Sure } from './Manage';
import styles from './Manage.module.css';

type Team = Schemas['TeamItem'];
interface Fields {
  readonly name: string;
  readonly channel: string;
  readonly link: string;
}

export const ManageTeams = () => {
  useTitle('Teams');
  const admin = useCan('admin');
  const teams = useQuery(queries.teams());
  const [editing, setEditing] = useState<string>();
  const save = useMutation({
    mutationFn: ({ id, fields }: { id: string | undefined; fields: Fields }) => {
      const body = { name: fields.name, channel: fields.channel.trim() || null, link: fields.link.trim() || null };
      return id
        ? answer(api.PATCH('/api/teams/{id}', { params: { path: { id } }, body }))
        : answer(api.POST('/api/teams', { body }));
    },
    onSuccess: async () => {
      setEditing(undefined);
      await refreshMap();
    },
  });
  const remove = useMutation({
    mutationFn: (id: string) => answer(api.DELETE('/api/teams/{id}', { params: { path: { id } } })),
    onSuccess: refreshMap,
  });
  if (teams.isPending) return <Loading />;
  if (teams.isError) return <Failure error={teams.error} retry={() => void teams.refetch()} />;
  const items = teams.data.items;
  const open = (id: string) => {
    save.reset();
    setEditing(id);
  };
  return (
    <>
      <Head
        title="Teams"
        about="A team can be reached somewhere, such as #team-payment. That goes into “Copy who to call”."
      >
        {admin && editing !== 'new' && (
          <button type="button" className={ui.solid} onClick={() => open('new')}>
            Add a team
          </button>
        )}
      </Head>
      <Mistake error={remove.error} />
      {editing === 'new' && (
        <Form
          fields={{ name: '', channel: '', link: '' }}
          busy={save.isPending}
          error={save.error}
          onSave={(fields) => save.mutate({ id: undefined, fields })}
          onClose={() => setEditing(undefined)}
        />
      )}
      {items.length === 0 && editing !== 'new' ? (
        <Empty title="No teams yet">
          <p>Teams appear when you save the first team rules. You can also add them here.</p>
        </Empty>
      ) : (
        <table className={ui.table}>
          <caption className="unseen">Teams</caption>
          <thead>
            <tr>
              <th scope="col">Team</th>
              <th scope="col">Reach them at</th>
              <th scope="col">Assets</th>
              {admin && <th scope="col">Change</th>}
            </tr>
          </thead>
          <tbody>
            {items.map((team: Team) =>
              editing === team.id ? (
                <tr key={team.id}>
                  <td colSpan={4}>
                    <Form
                      fields={{ name: team.name, channel: team.channel ?? '', link: team.link ?? '' }}
                      busy={save.isPending}
                      error={save.error}
                      onSave={(fields) => save.mutate({ id: team.id, fields })}
                      onClose={() => setEditing(undefined)}
                    />
                  </td>
                </tr>
              ) : (
                <tr key={team.id}>
                  <th scope="row" className={styles.links}>
                    <Link to="/teams/$team" params={{ team: team.id }}>
                      {team.name}
                    </Link>
                  </th>
                  <td className={ui.muted}>{isReachable(team) ? <Reach team={team} /> : 'Unknown'}</td>
                  <td>{number(team.assets)}</td>
                  {admin && (
                    <td>
                      <div className={styles.actions}>
                        <button type="button" className={styles.small} onClick={() => open(team.id)}>
                          Edit
                        </button>
                        <Sure
                          label="Delete"
                          ask={`Its rules go too, and ${count(team.assets, 'asset')} may lose their owner.`}
                          yes="Delete it"
                          busy={remove.isPending}
                          onYes={() => remove.mutate(team.id)}
                        />
                      </div>
                    </td>
                  )}
                </tr>
              ),
            )}
          </tbody>
        </table>
      )}
    </>
  );
};

const Form = ({
  fields,
  busy,
  error,
  onSave,
  onClose,
}: {
  fields: Fields;
  busy: boolean;
  error: unknown;
  onSave: (fields: Fields) => void;
  onClose: () => void;
}) => {
  const [name, setName] = useState(fields.name);
  const [channel, setChannel] = useState(fields.channel);
  const [link, setLink] = useState(fields.link);
  return (
    <form
      className={styles.form}
      onSubmit={(event: FormEvent) => {
        event.preventDefault();
        onSave({ name, channel, link });
      }}
    >
      <label className={ui.field}>
        Name
        <input autoFocus required maxLength={80} value={name} onChange={(event) => setName(event.target.value)} />
      </label>
      <label className={ui.field}>
        Reach them at
        <input
          maxLength={120}
          placeholder="#team-payment"
          value={channel}
          onChange={(event) => setChannel(event.target.value)}
        />
      </label>
      <label className={ui.field}>
        Where a click on that leads
        <input
          type="url"
          maxLength={2000}
          placeholder="Their chat, or the page that says who is on call"
          value={link}
          onChange={(event) => setLink(event.target.value)}
        />
      </label>
      <div className={styles.actions} style={{ margin: 0, gap: 10 }}>
        <button type="submit" className={ui.solid} disabled={busy || !name.trim()}>
          Save
        </button>
        <button type="button" className={ui.lite} onClick={onClose}>
          Cancel
        </button>
      </div>
      {error ? <Mistake error={error} /> : null}
    </form>
  );
};
