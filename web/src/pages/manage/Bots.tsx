// Programs that may ask petak who is affected: a command in the chat, or a pipeline before a deployment.

import { useMutation, useQuery } from '@tanstack/react-query';
import { type FormEvent, useState } from 'react';
import { answer, api, type Schemas, words } from '../../api/client';
import { client, queries } from '../../api/queries';
import { CopyButton, Failure, Loading, Mistake, ui, useTitle } from '../../ui/parts';
import { when } from '../../ui/words';
import setup from '../setup/Setup.module.css';
import { Head, Sure } from './Manage';
import styles from './Manage.module.css';

const refresh = () => client.invalidateQueries({ queryKey: ['bots'] });

const commandFor = (token: string): string =>
  `curl --header "Authorization: Bearer ${token}" "${window.location.origin}/api/ask?q=payment"`;

export const Bots = () => {
  useTitle('Bots');
  const bots = useQuery(queries.bots());
  const [adding, setAdding] = useState(false);
  const [made, setMade] = useState<Schemas['NewBot']>();
  const remove = useMutation({
    mutationFn: (id: string) => answer(api.DELETE('/api/bots/{id}', { params: { path: { id } } })),
    onSuccess: (_, id) => {
      setMade((old) => (old?.id === id ? undefined : old));
      return refresh();
    },
  });
  if (bots.isPending) return <Loading />;
  if (bots.isError) return <Failure error={bots.error} retry={() => void bots.refetch()} />;
  const items = bots.data.items;
  return (
    <>
      <Head
        title="Bots"
        about="A command in your chat, or a pipeline before a deployment, can ask who is affected and whom to call. The token of a bot can do nothing else."
      >
        {!adding && (
          <button type="button" className={ui.solid} onClick={() => setAdding(true)}>
            Add a bot
          </button>
        )}
      </Head>
      <Mistake error={remove.error} />
      {adding && (
        <Add
          onClose={() => setAdding(false)}
          onMade={(bot) => {
            setMade(bot);
            setAdding(false);
          }}
        />
      )}
      {made && (
        <div className={`${ui.warn} ${styles.once}`}>
          petak shows this token only now. Keep it like a password. This is how the bot asks:
          <code className={setup.code}>{commandFor(made.token)}</code>
          <CopyButton text={commandFor(made.token)} label="Copy the command" className={ui.lite} />
        </div>
      )}
      {items.length > 0 && (
        <table className={ui.table}>
          <caption className="unseen">Bots</caption>
          <thead>
            <tr>
              <th scope="col">Bot</th>
              <th scope="col">Added</th>
              <th scope="col">Asked last</th>
              <th scope="col">Change</th>
            </tr>
          </thead>
          <tbody>
            {items.map((bot) => (
              <tr key={bot.id}>
                <th scope="row">{bot.name}</th>
                <td className={ui.muted}>
                  {when(bot.createdAt)}
                  {bot.by && `, by ${bot.by}`}
                </td>
                <td className={ui.muted}>{bot.lastUsedAt ? when(bot.lastUsedAt) : 'Never'}</td>
                <td>
                  <div className={styles.actions}>
                    <Sure
                      label="Remove"
                      ask="Its token stops working at once."
                      yes="Remove it"
                      busy={remove.isPending}
                      onYes={() => remove.mutate(bot.id)}
                    />
                  </div>
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      )}
      <Try />
    </>
  );
};

const Add = ({ onMade, onClose }: { onMade: (bot: Schemas['NewBot']) => void; onClose: () => void }) => {
  const [name, setName] = useState('');
  const add = useMutation({
    mutationFn: () => answer(api.POST('/api/bots', { body: { name } })),
    onSuccess: (bot) => {
      onMade(bot);
      return refresh();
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
          placeholder="Such as: the /petak command"
          value={name}
          onChange={(event) => setName(event.target.value)}
        />
      </label>
      <div className={styles.actions} style={{ margin: 0, gap: 10 }}>
        <button type="submit" className={ui.solid} disabled={add.isPending || !name.trim()}>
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

/** Shows what a bot gets, without one. */
const Try = () => {
  const [text, setText] = useState('');
  const ask = useMutation({
    mutationFn: (q: string) => words(api.GET('/api/ask', { params: { query: { q } }, parseAs: 'text' })),
  });
  return (
    <section className={styles.once}>
      <h3 className={styles.title}>Try a question</h3>
      <form
        className={styles.try}
        onSubmit={(event: FormEvent) => {
          event.preventDefault();
          ask.mutate(text);
        }}
      >
        <input
          type="text"
          className={ui.input}
          aria-label="What fails?"
          placeholder="A name, a pod, an address, or the line of an alert"
          maxLength={300}
          value={text}
          onChange={(event) => setText(event.target.value)}
        />
        <button type="submit" className={ui.solid} disabled={ask.isPending || !text.trim()}>
          Ask
        </button>
      </form>
      {ask.data && (
        <pre className={setup.code} aria-live="polite">
          {ask.data.trim()}
        </pre>
      )}
      <Mistake error={ask.error} />
    </section>
  );
};
