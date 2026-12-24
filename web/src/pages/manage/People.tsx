import { useMutation, useQuery } from '@tanstack/react-query';
import { getRouteApi, useNavigate } from '@tanstack/react-router';
import { type FormEvent, useState } from 'react';
import { answer, api, type Schemas } from '../../api/client';
import { changePerson, client, NOBODY_HERE, queries } from '../../api/queries';
import { Failure, Loading, Mistake, ui, useTitle } from '../../ui/parts';
import { number, when } from '../../ui/words';
import type { Role } from '../shared/session';
import { Head } from './Manage';
import styles from './Manage.module.css';

type User = Schemas['UserItem'];

const ROLES: readonly (readonly [Role, string, string])[] = [
  ['viewer', 'Viewer', 'Sees everything'],
  ['editor', 'Editor', 'Also sets owners, connections, and flows'],
  ['admin', 'Admin', 'Also manages teams, rules, sources, and people'],
];
const roleOf = (text: string): Role => ROLES.find(([id]) => id === text)?.[0] ?? 'viewer';
const SHORTEST = 12;

const refresh = () => client.invalidateQueries({ queryKey: ['users'] });

export const People = () => {
  useTitle('People');
  const users = useQuery(queries.users());
  const me = useQuery(queries.session()).data?.user?.id;
  const [adding, setAdding] = useState(false);
  const [renewing, setRenewing] = useState<User>();
  const change = useMutation({
    mutationFn: ({ id, name, role, disabled }: User) =>
      answer(api.PATCH('/api/users/{id}', { params: { path: { id } }, body: { name, role, disabled } })),
    onSuccess: refresh,
  });
  if (users.isPending) return <Loading />;
  if (users.isError) return <Failure error={users.error} retry={() => void users.refetch()} />;
  return (
    <>
      <Head
        title="People"
        about="Everyone who can sign in sees the whole map. Hiding parts of it would make the numbers wrong."
      >
        {!adding && (
          <button type="button" className={ui.solid} onClick={() => setAdding(true)}>
            Add a person
          </button>
        )}
      </Head>
      <Mistake error={change.error} />
      {adding && <Add onClose={() => setAdding(false)} />}
      {renewing && <Renew key={renewing.id} user={renewing} onClose={() => setRenewing(undefined)} />}
      <table className={ui.table}>
        <caption className="unseen">People</caption>
        <thead>
          <tr>
            <th scope="col">Name</th>
            <th scope="col">Email</th>
            <th scope="col">Can</th>
            <th scope="col">Change</th>
          </tr>
        </thead>
        <tbody>
          {users.data.items.map((user) => (
            <tr key={user.id} style={user.disabled ? { opacity: 0.6 } : undefined}>
              <th scope="row">
                {user.name}
                {user.id === me && ' (you)'}
              </th>
              <td className={ui.muted}>{user.email}</td>
              <td>
                <select
                  className={styles.input}
                  aria-label={`Role of ${user.name}`}
                  value={user.role}
                  disabled={change.isPending}
                  onChange={(event) => change.mutate({ ...user, role: roleOf(event.target.value) })}
                >
                  {ROLES.map(([id, name]) => (
                    <option key={id} value={id}>
                      {name}
                    </option>
                  ))}
                </select>
              </td>
              <td>
                <div className={styles.actions}>
                  <button
                    type="button"
                    className={styles.small}
                    disabled={change.isPending}
                    onClick={() => change.mutate({ ...user, disabled: !user.disabled })}
                  >
                    {user.disabled ? 'Enable again' : 'Disable'}
                  </button>
                  {user.id !== me && (
                    <button type="button" className={styles.small} onClick={() => setRenewing(user)}>
                      New password
                    </button>
                  )}
                </div>
              </td>
            </tr>
          ))}
        </tbody>
      </table>
    </>
  );
};

const Add = ({ onClose }: { onClose: () => void }) => {
  const [email, setEmail] = useState('');
  const [name, setName] = useState('');
  const [role, setRole] = useState<Role>('viewer');
  const [password, setPassword] = useState('');
  const add = useMutation({
    mutationFn: () => answer(api.POST('/api/users', { body: { email, name, role, password } })),
    onSuccess: async () => {
      onClose();
      await refresh();
    },
  });
  return (
    <form
      className={styles.form}
      onSubmit={(event: FormEvent) => {
        event.preventDefault();
        add.mutate();
      }}
    >
      <label className={ui.field}>
        Name
        <input
          autoFocus
          required
          maxLength={80}
          autoComplete="off"
          value={name}
          onChange={(event) => setName(event.target.value)}
        />
      </label>
      <label className={ui.field}>
        Email
        <input
          type="email"
          required
          autoComplete="off"
          value={email}
          onChange={(event) => setEmail(event.target.value)}
        />
      </label>
      <label className={ui.field}>
        Can
        <select value={role} onChange={(event) => setRole(roleOf(event.target.value))}>
          {ROLES.map(([id, title, about]) => (
            <option key={id} value={id}>
              {title}: {about}
            </option>
          ))}
        </select>
      </label>
      <label className={ui.field}>
        First password
        <input
          type="password"
          required
          minLength={SHORTEST}
          autoComplete="new-password"
          value={password}
          onChange={(event) => setPassword(event.target.value)}
        />
        <small>{SHORTEST} characters or more. They can change it.</small>
      </label>
      <div className={styles.actions} style={{ margin: 0, gap: 10 }}>
        <button type="submit" className={ui.solid} disabled={add.isPending}>
          Add
        </button>
        <button type="button" className={ui.lite} onClick={onClose}>
          Cancel
        </button>
      </div>
      <Mistake error={add.error} />
    </form>
  );
};

const Renew = ({ user, onClose }: { user: User; onClose: () => void }) => {
  const [password, setPassword] = useState('');
  const renew = useMutation({
    mutationFn: () =>
      answer(api.PUT('/api/users/{id}/password', { params: { path: { id: user.id } }, body: { password } })),
    onSuccess: onClose,
  });
  return (
    <form
      className={styles.form}
      onSubmit={(event: FormEvent) => {
        event.preventDefault();
        renew.mutate();
      }}
    >
      <label className={ui.field}>
        New password for {user.name}
        <input
          autoFocus
          type="password"
          required
          minLength={SHORTEST}
          autoComplete="new-password"
          value={password}
          onChange={(event) => setPassword(event.target.value)}
        />
        <small>{SHORTEST} characters or more. It signs them out everywhere.</small>
      </label>
      <div className={styles.actions} style={{ margin: 0, gap: 10 }}>
        <button type="submit" className={ui.solid} disabled={renew.isPending}>
          Save
        </button>
        <button type="button" className={ui.lite} onClick={onClose}>
          Cancel
        </button>
      </div>
      <Mistake error={renew.error} />
    </form>
  );
};

const history = getRouteApi('/shell/manage/history');

export const History = () => {
  useTitle('History');
  const { before } = history.useSearch();
  const navigate = useNavigate();
  const log = useQuery(queries.audit(before ? Number(before) : undefined));
  if (log.isPending) return <Loading />;
  if (log.isError) return <Failure error={log.error} retry={() => void log.refetch()} />;
  return (
    <>
      <Head
        title="History"
        about={`What people changed, newest first. ${number(log.data.total)} entries, and nobody can edit them.`}
      />
      <table className={ui.table}>
        <caption className="unseen">History</caption>
        <thead>
          <tr>
            <th scope="col">When</th>
            <th scope="col">Who</th>
            <th scope="col">What</th>
          </tr>
        </thead>
        <tbody>
          {log.data.items.map((entry) => (
            <tr key={entry.id}>
              <td className={ui.muted} style={{ whiteSpace: 'nowrap' }}>
                {when(entry.at)}
              </td>
              <td>
                {entry.who ?? (
                  <span className={ui.muted}>{entry.action === 'sign_in_failed' ? 'Someone' : 'The command line'}</span>
                )}
              </td>
              <td style={{ overflowWrap: 'anywhere' }}>{entry.text}</td>
            </tr>
          ))}
        </tbody>
      </table>
      <div className={styles.bar}>
        <span className={ui.grow} />
        {before && (
          <button type="button" className={ui.lite} onClick={() => void navigate({ to: '/manage/history' })}>
            Newest
          </button>
        )}
        <button
          type="button"
          className={ui.lite}
          disabled={!log.data.next}
          onClick={() => void navigate({ to: '/manage/history', search: { before: log.data.next ?? '' } })}
        >
          Older
        </button>
      </div>
    </>
  );
};

export const Account = () => {
  useTitle('Your account');
  const user = useQuery(queries.session()).data?.user;
  const [current, setCurrent] = useState('');
  const [next, setNext] = useState('');
  const leave = () => changePerson(NOBODY_HERE);
  const change = useMutation({
    mutationFn: () => answer(api.PUT('/api/session/password', { body: { current, new: next } })),
    onSuccess: leave,
  });
  const signOut = useMutation({ mutationFn: () => answer(api.DELETE('/api/session')), onSuccess: leave });
  return (
    <>
      <Head
        title="Your account"
        about={user ? `${user.name}, ${user.email}. ${ROLES.find(([id]) => id === user.role)?.[2] ?? ''}.` : ''}
      >
        <button type="button" className={ui.lite} disabled={signOut.isPending} onClick={() => signOut.mutate()}>
          Sign out
        </button>
      </Head>
      <form
        className={styles.form}
        onSubmit={(event: FormEvent) => {
          event.preventDefault();
          change.mutate();
        }}
      >
        <input type="text" name="username" autoComplete="username" value={user?.email ?? ''} readOnly hidden />
        <label className={ui.field}>
          Current password
          <input
            type="password"
            required
            autoComplete="current-password"
            value={current}
            onChange={(event) => setCurrent(event.target.value)}
          />
        </label>
        <label className={ui.field}>
          New password
          <input
            type="password"
            required
            minLength={SHORTEST}
            autoComplete="new-password"
            value={next}
            onChange={(event) => setNext(event.target.value)}
          />
        </label>
        <button type="submit" className={ui.solid} disabled={change.isPending}>
          Change it
        </button>
        <Mistake error={change.error ?? signOut.error} />
      </form>
      <p className={ui.muted}>After you change your password, you sign in again everywhere.</p>
    </>
  );
};
