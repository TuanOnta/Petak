import { useMutation } from '@tanstack/react-query';
import { type FormEvent, useState } from 'react';
import { answer, api } from '../../api/client';
import { changePerson } from '../../api/queries';
import { Mistake, ui, useTitle } from '../../ui/parts';
import styles from './SignIn.module.css';
import { Toy } from './Toy';

/** Shown in place of every page until someone is signed in. The address stays, so they end up where they wanted. */
export const SignIn = ({ hasAccounts }: { hasAccounts: boolean }) => {
  useTitle('Sign in');
  const [email, setEmail] = useState('');
  const [password, setPassword] = useState('');
  const signIn = useMutation({
    mutationFn: () => answer(api.POST('/api/session', { body: { email, password } })),
    onSuccess: changePerson,
    onError: () => setPassword(''),
  });
  return (
    <main className={styles.page}>
      <div className={styles.words}>
        <p className={styles.brand}>petak</p>
        <h1 className={styles.title}>See what you run, who owns it, and what is affected when it fails.</h1>
        <Toy />
      </div>
      {hasAccounts ? (
        <form
          className={`light ${ui.sheet} ${styles.form}`}
          onSubmit={(event: FormEvent) => {
            event.preventDefault();
            signIn.mutate();
          }}
        >
          <h2 className={styles.heading}>Sign in</h2>
          <label className={ui.field}>
            Email
            <input
              autoFocus
              type="email"
              name="email"
              autoComplete="username"
              required
              value={email}
              onChange={(event) => setEmail(event.target.value)}
            />
          </label>
          <label className={ui.field}>
            Password
            <input
              type="password"
              name="password"
              autoComplete="current-password"
              required
              value={password}
              onChange={(event) => setPassword(event.target.value)}
            />
          </label>
          <Mistake error={signIn.error} />
          <button type="submit" className={ui.solid} disabled={signIn.isPending}>
            {signIn.isPending ? 'Signing in' : 'Sign in'}
          </button>
          <p className={ui.muted}>No account, or a forgotten password? Ask an admin of petak.</p>
        </form>
      ) : (
        <div className={`light ${ui.sheet} ${styles.form}`}>
          <h2 className={styles.heading}>Nobody can sign in yet</h2>
          <p>Create the first admin on the machine that runs petak, and then load this page again.</p>
          <code className={styles.code}>petak admin create --email you@example.com --name "Your name"</code>
        </div>
      )}
    </main>
  );
};
