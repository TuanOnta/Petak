// Everything behind the map: sources, teams, rules, flows, people, and history.

import { Link, Outlet, useRouterState } from '@tanstack/react-router';
import type { ReactNode } from 'react';
import { useState } from 'react';
import { ui } from '../../ui/parts';
import { useCan } from '../shared/session';
import styles from './Manage.module.css';

const PAGES = [
  { to: '/manage/sources', name: 'Sources', about: 'Where assets come from', admin: false },
  { to: '/manage/missing', name: 'Not seen any more', about: 'What the sources do not have', admin: false },
  { to: '/manage/rules', name: 'Team rules', about: 'How assets find their team', admin: false },
  { to: '/manage/teams', name: 'Teams', about: 'Names, and where to reach them', admin: false },
  { to: '/manage/flows', name: 'Flows', about: 'Journeys such as Checkout', admin: false },
  { to: '/manage/people', name: 'People', about: 'Who can sign in', admin: true },
  { to: '/manage/bots', name: 'Bots', about: 'Programs that may ask petak', admin: true },
  { to: '/manage/history', name: 'History', about: 'What people changed', admin: true },
  { to: '/manage/account', name: 'Your account', about: 'Password and signing out', admin: false },
] as const;

export const Manage = () => {
  const admin = useCan('admin');
  const path = useRouterState({ select: (state) => state.location.pathname });
  return (
    <>
      <nav className={styles.side} aria-label="Manage">
        <h1 className={ui.title}>Behind the map</h1>
        <ul className={styles.pages}>
          {PAGES.filter((page) => !page.admin || admin).map((page) => (
            <li key={page.to}>
              <Link to={page.to} className={ui.row} aria-current={path === page.to ? 'page' : undefined}>
                <span>
                  <span className={ui.name}>{page.name}</span>
                  <span className={ui.sub}>{page.about}</span>
                </span>
              </Link>
            </li>
          ))}
        </ul>
      </nav>
      <main className={styles.area}>
        <div className={`light ${ui.sheet}`}>
          <Outlet />
        </div>
      </main>
    </>
  );
};

export const Head = ({ title, about, children }: { title: string; about: string; children?: ReactNode }) => (
  <div className={styles.head}>
    <div className={ui.grow}>
      <h2 className={styles.title}>{title}</h2>
      <p className={ui.muted}>{about}</p>
    </div>
    {children}
  </div>
);

/** Asks once more before something is gone. */
export const Sure = ({
  ask,
  label,
  yes,
  busy,
  onYes,
}: {
  ask: string;
  label: string;
  yes: string;
  busy: boolean;
  onYes: () => void;
}) => {
  const [asked, setAsked] = useState(false);
  if (!asked) {
    return (
      <button type="button" className={styles.small} onClick={() => setAsked(true)}>
        {label}
      </button>
    );
  }
  return (
    <span className={styles.sure} role="alertdialog" aria-label={ask}>
      {ask}
      <button
        type="button"
        className={styles.danger}
        disabled={busy}
        onClick={() => {
          setAsked(false);
          onYes();
        }}
      >
        {yes}
      </button>
      <button type="button" className={styles.small} autoFocus onClick={() => setAsked(false)}>
        Keep it
      </button>
    </span>
  );
};
