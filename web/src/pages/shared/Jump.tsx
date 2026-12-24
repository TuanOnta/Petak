// Ctrl K, or a slash: finds anything from everywhere. Nothing in it moves, because it is made for the keyboard.

import { useNavigate } from '@tanstack/react-router';
import { useEffect, useRef, useState } from 'react';
import { lately } from '../../api/visited';
import { typeIcon } from '../../icons';
import { type Option, Picker } from '../../ui/Picker';
import { ui } from '../../ui/parts';
import { useFinder } from './Finder';
import styles from './Jump.module.css';
import { useCan } from './session';

const PAGES = [
  ['/', 'Home', 'Search, and what to look at first', false],
  ['/city', 'City', 'All teams on one map', false],
  ['/routes', 'Routes', 'How one asset reaches another', false],
  ['/what-if', 'What if', 'Several failures at once, for a maintenance', false],
  ['/changes', 'Changes', 'Everything that changed', false],
  ['/weak-spots', 'Weak spots', 'Where one failure is enough', false],
  ['/calls', 'Calls', 'Software of which nobody knows what it calls', false],
  ['/no-owner', 'No owner', 'Assets that nobody has claimed', false],
  ['/manage/sources', 'Sources', 'Where assets come from', false],
  ['/manage/missing', 'Not seen any more', 'What the sources do not have', false],
  ['/manage/rules', 'Team rules', 'How assets find their team', false],
  ['/manage/teams', 'Teams', 'Names, and where to reach them', false],
  ['/manage/flows', 'Flows', 'Journeys such as Checkout', false],
  ['/manage/people', 'People', 'Who can sign in', true],
  ['/manage/bots', 'Bots', 'Programs that may ask petak', true],
  ['/manage/history', 'History', 'What people changed', true],
  ['/manage/account', 'Your account', 'Password and signing out', false],
] as const;

const PAGE_ICON = 'M6 3h8l4 4v14H6zM14 3v4h4';

/** Someone who types a slash into a field wants a slash. */
const isTyping = (target: EventTarget | null): boolean =>
  target instanceof HTMLElement && target.closest('input, textarea, select') !== null;

export const Jump = () => {
  const dialog = useRef<HTMLDialogElement>(null);
  const [open, setOpen] = useState(false);
  useEffect(() => {
    const onKey = (event: KeyboardEvent) => {
      const plain = !event.shiftKey && !event.altKey;
      const control = event.ctrlKey || event.metaKey;
      const asked =
        (plain && control && event.key.toLowerCase() === 'k') ||
        (!control && !event.altKey && event.key === '/' && !isTyping(event.target));
      if (!asked) return;
      event.preventDefault();
      setOpen(true);
    };
    window.addEventListener('keydown', onKey);
    return () => window.removeEventListener('keydown', onKey);
  }, []);
  useEffect(() => {
    if (open) dialog.current?.showModal();
    else dialog.current?.close();
  }, [open]);
  return (
    // biome-ignore lint/a11y/useKeyWithClickEvents: Esc closes a dialog by itself, and this is only for a click next to it
    <dialog
      ref={dialog}
      className={styles.jump}
      aria-label="Find anything"
      onClose={() => setOpen(false)}
      onClick={(event) => event.target === event.currentTarget && setOpen(false)}
    >
      {open && <Inside onDone={() => setOpen(false)} />}
    </dialog>
  );
};

const Inside = ({ onDone }: { onDone: () => void }) => {
  const [text, setText] = useState('');
  const navigate = useNavigate();
  const admin = useCan('admin');
  const found = useFinder(text);
  const [seen] = useState(lately);
  const words = text.toLowerCase().split(/\s+/).filter(Boolean);
  const pages: Option[] = PAGES.filter(
    ([, name, about, onlyAdmin]) =>
      (admin || !onlyAdmin) && words.every((word) => `${name} ${about}`.toLowerCase().includes(word)),
  ).map(([to, name, sub]) => ({ id: `page ${to}`, name, sub, icon: PAGE_ICON }));
  const before: Option[] = seen.map(({ id, name, type, sub }) => ({
    id: `seen ${id}`,
    name,
    sub,
    icon: typeIcon(type).path,
  }));
  const empty = words.length === 0;
  const assets = found.options.slice(0, 8);
  // What is only nearly right does not come before a page that is meant.
  const options = empty
    ? [...before, ...pages]
    : found.exact
      ? [...assets, ...pages.slice(0, 4)]
      : [...pages.slice(0, 4), ...assets];
  return (
    <Picker
      label="Find anything"
      placeholder="An asset, a team, or a page"
      text={text}
      onText={setText}
      options={options}
      open
      ready={empty || found.ready}
      autoFocus
      onClose={onDone}
      onPick={(option) => {
        onDone();
        const page = PAGES.find(([to]) => option.id === `page ${to}`);
        const old = seen.find(({ id }) => option.id === `seen ${id}`);
        if (page) void navigate({ to: page[0] });
        else if (old) void navigate({ to: '/teams/$team', params: { team: old.team }, search: { asset: old.id } });
        else found.pick(option);
      }}
      heading={
        <p className={styles.heading} aria-live="polite">
          {empty
            ? before.length > 0
              ? 'Looked at lately, and every page'
              : 'Every page'
            : pages.length > 0
              ? 'Open'
              : (found.heading ?? (options.length > 0 ? 'Open' : 'Looking'))}
        </p>
      }
      note={
        <p className={`${ui.sub} ${styles.keys}`}>
          <kbd>↑</kbd> <kbd>↓</kbd> to move, <kbd>Enter</kbd> to open, <kbd>Esc</kbd> to close
        </p>
      }
    />
  );
};
