// Small parts that many pages use.

import { type ReactNode, useEffect, useRef, useState } from 'react';
import { Problem } from '../api/client';
import styles from './ui.module.css';

export { styles as ui };

export const Loading = ({ what = 'Loading' }: { what?: string }) => {
  // A quick answer needs no loading state, and one that flashes by only disturbs.
  const [late, setLate] = useState(false);
  useEffect(() => {
    const timer = setTimeout(() => setLate(true), 300);
    return () => clearTimeout(timer);
  }, []);
  return (
    <div className={styles.state} role="status">
      {late && (
        <>
          <span className={styles.pulse} aria-hidden="true">
            <i />
            <i />
            <i />
          </span>
          <p>{what}</p>
        </>
      )}
    </div>
  );
};

export const Empty = ({ title, children }: { title: string; children?: ReactNode }) => (
  <div className={styles.state}>
    <h2>{title}</h2>
    {children}
  </div>
);

/** Says what happened and what to do next. */
export const Failure = ({ error, retry }: { error: unknown; retry?: (() => void) | undefined }) => {
  const known = error instanceof Problem ? error : undefined;
  return (
    <div className={styles.state} role="alert">
      <h2>
        {known?.status === 403
          ? 'You do not have access'
          : known?.status === 404
            ? 'This is gone'
            : 'That did not work'}
      </h2>
      <p>{known?.message ?? 'Something went wrong on this page. Load it again.'}</p>
      {retry && known?.status !== 403 && (
        <button type="button" className={styles.main} onClick={retry}>
          Try again
        </button>
      )}
    </div>
  );
};

/** A problem next to the button or field that caused it. */
export const Mistake = ({ error }: { error: unknown }) =>
  error ? (
    <p role="alert" className={styles.warn}>
      {error instanceof Problem ? error.message : 'That did not work. Try again.'}
    </p>
  ) : null;

export const CopyButton = ({
  text,
  label,
  className = styles.quiet,
  disabled = false,
}: {
  text: string;
  label: string;
  className?: string | undefined;
  disabled?: boolean;
}) => {
  const [said, setSaid] = useState('');
  const timer = useRef<ReturnType<typeof setTimeout>>(undefined);
  useEffect(() => () => clearTimeout(timer.current), []);
  const say = (words: string) => {
    setSaid(words);
    clearTimeout(timer.current);
    timer.current = setTimeout(() => setSaid(''), 2500);
  };
  const copy = async () => {
    try {
      await navigator.clipboard.writeText(text);
      say('Copied');
    } catch {
      say('Could not copy');
    }
  };
  return (
    <button type="button" className={className} disabled={disabled} onClick={copy}>
      <span aria-live="polite">{said || label}</span>
    </button>
  );
};

/** The value, once it has not changed for a moment. */
export const useSettled = <T,>(value: T, after = 160): T => {
  const [settled, setSettled] = useState(value);
  useEffect(() => {
    const timer = setTimeout(() => setSettled(value), after);
    return () => clearTimeout(timer);
  }, [value, after]);
  return settled;
};

/**
 * A text field whose text is also in the address, so that a link and the Back button bring it back. The field
 * itself changes at once, and the address follows when the person stops typing.
 */
export const useAddressText = (inAddress: string, write: (text: string) => void): [string, (text: string) => void] => {
  const [text, setText] = useState(inAddress);
  const written = useRef(inAddress);
  // The Back button, or a link to the same page.
  useEffect(() => {
    if (inAddress !== written.current) {
      written.current = inAddress;
      setText(inAddress);
    }
  }, [inAddress]);
  const latest = useRef(write);
  useEffect(() => {
    latest.current = write;
  });
  useEffect(() => {
    if (text === written.current) return;
    const timer = setTimeout(() => {
      written.current = text;
      latest.current(text);
    }, 250);
    return () => clearTimeout(timer);
  }, [text]);
  return [text, setText];
};

/** Sets the title of the browser tab. */
export const useTitle = (title: string) => {
  useEffect(() => {
    document.title = title ? `${title} · petak` : 'petak';
  }, [title]);
};
