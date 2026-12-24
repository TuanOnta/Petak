// What people wrote down about an asset: what to do when it fails, and where to read more.

import { type FormEvent, useState } from 'react';
import type { Schemas } from '../../api/client';
import { Icon } from '../../ui/Icon';
import { Mistake, ui } from '../../ui/parts';
import { when } from '../../ui/words';
import city from '../city/City.module.css';
import { useSetNote } from './actions';
import styles from './Note.module.css';

type Written = Schemas['Note'];

/** Opens in a tab of its own, and does not tell the other site where people come from. */
export const Runbook = ({ link, main }: { link: string; main: boolean }) => (
  <a href={link} target="_blank" rel="noopener noreferrer" className={main ? ui.main : ui.quiet}>
    <Icon name="book" />
    Open the runbook
  </a>
);

export const Note = ({ asset, note, editor }: { asset: string; note: Written | null | undefined; editor: boolean }) => {
  const [writing, setWriting] = useState(false);
  if (writing) return <Write asset={asset} note={note} onDone={() => setWriting(false)} />;
  if (!note) {
    return editor ? (
      <button type="button" className={`${ui.text} ${styles.start}`} onClick={() => setWriting(true)}>
        <Icon name="book" />
        Write down what to do when it fails
      </button>
    ) : null;
  }
  return (
    <section className={styles.note}>
      <h2 className={city.fact}>What to do</h2>
      <p className={styles.text}>{note.text || 'The runbook says what to do.'}</p>
      <p className={`${ui.sub} ${styles.by}`}>
        <span className={ui.grow}>
          {when(note.at)}
          {note.by && `, by ${note.by}`}
        </span>
        {editor && (
          <button type="button" className={styles.change} onClick={() => setWriting(true)}>
            Change
          </button>
        )}
      </p>
    </section>
  );
};

const Write = ({ asset, note, onDone }: { asset: string; note: Written | null | undefined; onDone: () => void }) => {
  const [text, setText] = useState(note?.text ?? '');
  const [link, setLink] = useState(note?.link ?? '');
  const save = useSetNote();
  const submit = (event: FormEvent) => {
    event.preventDefault();
    save.mutate({ asset, text, link: link.trim() || null }, { onSuccess: onDone });
  };
  return (
    <form className={styles.form} onSubmit={submit}>
      <label className={ui.field}>
        What to do when it fails
        <textarea
          autoFocus
          rows={4}
          maxLength={2000}
          placeholder="Such as: restart it once, and then call the bank"
          value={text}
          onChange={(event) => setText(event.target.value)}
        />
      </label>
      <label className={ui.field}>
        Link to the runbook
        <input
          type="url"
          maxLength={2000}
          placeholder="https://"
          value={link}
          onChange={(event) => setLink(event.target.value)}
        />
        <small>Everyone who signs in can read both, so leave passwords out.</small>
      </label>
      <Mistake error={save.error} />
      <div className={styles.buttons}>
        <button type="submit" className={ui.main} disabled={save.isPending}>
          Save
        </button>
        <button type="button" className={ui.quiet} onClick={onDone}>
          Cancel
        </button>
      </div>
    </form>
  );
};
