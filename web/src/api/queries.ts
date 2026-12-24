// Every question to the server, with the key that its answer is remembered under.

import { keepPreviousData, MutationCache, QueryCache, QueryClient, queryOptions } from '@tanstack/react-query';
import { answer, api, Problem, type Schemas } from './client';
import { readOnly, writeOnly } from './only';
import { forget } from './visited';

const MINUTE = 60_000;

/** The session ended somewhere else. The sign-in page takes over, and the address stays. */
const onError = (error: Error): void => {
  // A wrong password is a 401 too, but it says nothing about a session.
  if (error instanceof Problem && error.code === 'not_signed_in') {
    void client.invalidateQueries({ queryKey: ['session'] });
  }
};

export const client: QueryClient = new QueryClient({
  queryCache: new QueryCache({ onError }),
  mutationCache: new MutationCache({ onError }),
  defaultOptions: {
    queries: {
      staleTime: 10_000,
      retry: (count, error) => {
        // A link leads out of the only cluster that is shown. Whoever follows it wants to see where it goes.
        if (error instanceof Problem && error.code === 'other_cluster' && readOnly()) {
          void showOnly('');
          return true;
        }
        // What is wrong with a request does not change when it is sent again. A bad connection does.
        return count < 2 && !(error instanceof Problem && error.status >= 400 && error.status < 500);
      },
    },
  },
});

/**
 * Someone signed in or out. What the last person saw is forgotten. The session itself is replaced and not removed,
 * because the page that shows it would otherwise wait for a session that nobody asks for any more.
 */
export const changePerson = (session: Schemas['SessionInfo']): void => {
  forget();
  client.setQueryData(['session'], session);
  client.removeQueries({ predicate: (query) => query.queryKey[0] !== 'session' });
};

export const NOBODY_HERE: Schemas['SessionInfo'] = { user: null, hasAccounts: true, hasSources: null };

/** Shows only this cluster, or all of them when the text is empty. */
export const showOnly = async (cluster: string): Promise<void> => {
  writeOnly(cluster);
  const isMap = ({ queryKey }: { queryKey: readonly unknown[] }) =>
    !['session', 'sources'].includes(String(queryKey[0]));
  // What is known of other pages belongs to the choice before this one.
  client.removeQueries({ type: 'inactive', predicate: isMap });
  await client.invalidateQueries({ predicate: isMap });
};

/** Something on the map has changed, so everything that shows it is asked for again. */
export const refreshMap = (): Promise<void> =>
  client.invalidateQueries({ predicate: (query) => query.queryKey[0] !== 'session' });

const live = { refetchInterval: MINUTE, placeholderData: keepPreviousData } as const;

export const queries = {
  session: () =>
    queryOptions({
      queryKey: ['session'],
      queryFn: ({ signal }) => answer(api.GET('/api/session', { signal })),
      staleTime: MINUTE,
    }),
  city: () =>
    queryOptions({ queryKey: ['city'], queryFn: ({ signal }) => answer(api.GET('/api/city', { signal })), ...live }),
  home: () =>
    queryOptions({ queryKey: ['home'], queryFn: ({ signal }) => answer(api.GET('/api/home', { signal })), ...live }),
  view: (team: string, asset?: string, part?: string) =>
    queryOptions({
      queryKey: ['view', team, asset, part],
      queryFn: ({ signal }) => {
        const query = { ...(asset ? { asset } : {}), ...(part ? { part } : {}) };
        return team === 'nobody'
          ? answer(api.GET('/api/unowned/view', { signal, params: { query } }))
          : answer(api.GET('/api/teams/{id}/view', { signal, params: { path: { id: team }, query } }));
      },
      ...live,
    }),
  search: (q: string) =>
    queryOptions({
      queryKey: ['search', q],
      queryFn: ({ signal }) => answer(api.GET('/api/search', { signal, params: { query: { q } } })),
      placeholderData: keepPreviousData,
      enabled: q.trim() !== '',
    }),
  asset: (id: string) =>
    queryOptions({
      queryKey: ['asset', id],
      queryFn: ({ signal }) => answer(api.GET('/api/assets/{id}', { signal, params: { path: { id } } })),
      refetchInterval: MINUTE,
    }),
  members: (id: string, query: { q: string; missing: boolean; cursor?: string; limit: number }) =>
    queryOptions({
      queryKey: ['members', id, query],
      queryFn: ({ signal }) => answer(api.GET('/api/assets/{id}/members', { signal, params: { path: { id }, query } })),
      ...live,
    }),
  /** What changed in an asset and in everything it needs. */
  suspects: (id: string) =>
    queryOptions({
      queryKey: ['suspects', id],
      queryFn: ({ signal }) => answer(api.GET('/api/assets/{id}/changes', { signal, params: { path: { id } } })),
      refetchInterval: MINUTE,
    }),
  changes: (query: { q: string; team?: string; from?: string; to?: string; cursor?: number }) =>
    queryOptions({
      queryKey: ['changes', query],
      queryFn: ({ signal }) => answer(api.GET('/api/changes', { signal, params: { query } })),
      ...live,
    }),
  /** How much changed on every day, on the clock of the reader. */
  changeDays: (query: { q: string; team?: string }) =>
    queryOptions({
      queryKey: ['change days', query],
      queryFn: ({ signal }) =>
        answer(
          api.GET('/api/changes/days', {
            signal,
            params: { query: { ...query, ahead: -new Date().getTimezoneOffset() } },
          }),
        ),
      ...live,
    }),
  /** What happens when all of these fail at the same time. */
  together: (assets: string) =>
    queryOptions({
      queryKey: ['together', assets],
      queryFn: ({ signal }) => answer(api.GET('/api/impact', { signal, params: { query: { assets } } })),
      ...live,
    }),
  weakSpots: (query: { team?: string; cursor?: string }) =>
    queryOptions({
      queryKey: ['weak', query],
      queryFn: ({ signal }) => answer(api.GET('/api/weak-spots', { signal, params: { query } })),
      ...live,
    }),
  /** What complete syncs did not find any more. */
  missing: (query: { cursor?: string }) =>
    queryOptions({
      queryKey: ['missing', query],
      queryFn: ({ signal }) => answer(api.GET('/api/missing', { signal, params: { query } })),
      ...live,
    }),
  unknownCalls: (query: { team?: string; cursor?: string }) =>
    queryOptions({
      queryKey: ['calls', query],
      queryFn: ({ signal }) => answer(api.GET('/api/unknown-calls', { signal, params: { query } })),
      ...live,
    }),
  teams: () =>
    queryOptions({ queryKey: ['teams'], queryFn: ({ signal }) => answer(api.GET('/api/teams', { signal })) }),
  groups: (team: string, query: { q: string; cursor?: string }) =>
    queryOptions({
      queryKey: ['groups', team, query],
      queryFn: ({ signal }) =>
        answer(api.GET('/api/teams/{id}/groups', { signal, params: { path: { id: team }, query } })),
      ...live,
    }),
  unowned: (query: { q: string; cursor?: string; limit: number }) =>
    queryOptions({
      queryKey: ['unowned', query],
      queryFn: ({ signal }) => answer(api.GET('/api/unowned', { signal, params: { query } })),
      ...live,
    }),
  routes: (from: string, to: string) =>
    queryOptions({
      queryKey: ['routes', from, to],
      queryFn: ({ signal }) => answer(api.GET('/api/routes', { signal, params: { query: { from, to } } })),
      ...live,
    }),
  targets: (end: { from?: string; to?: string }, q: string) =>
    queryOptions({
      queryKey: ['targets', end, q],
      queryFn: ({ signal }) => answer(api.GET('/api/routes/targets', { signal, params: { query: { ...end, q } } })),
      placeholderData: keepPreviousData,
    }),
  rules: () =>
    queryOptions({ queryKey: ['rules'], queryFn: ({ signal }) => answer(api.GET('/api/team-rules', { signal })) }),
  draft: () =>
    queryOptions({
      queryKey: ['draft'],
      queryFn: ({ signal }) => answer(api.GET('/api/team-rules/draft', { signal })),
      staleTime: Number.POSITIVE_INFINITY,
    }),
  flows: () =>
    queryOptions({ queryKey: ['flows'], queryFn: ({ signal }) => answer(api.GET('/api/flows', { signal })) }),
  sources: () =>
    queryOptions({
      queryKey: ['sources'],
      queryFn: ({ signal }) => answer(api.GET('/api/sources', { signal })),
      refetchInterval: MINUTE / 2,
    }),
  bots: () => queryOptions({ queryKey: ['bots'], queryFn: ({ signal }) => answer(api.GET('/api/bots', { signal })) }),
  users: () =>
    queryOptions({ queryKey: ['users'], queryFn: ({ signal }) => answer(api.GET('/api/users', { signal })) }),
  audit: (cursor?: number) =>
    queryOptions({
      queryKey: ['audit', cursor],
      queryFn: ({ signal }) => answer(api.GET('/api/audit', { signal, params: { query: cursor ? { cursor } : {} } })),
      placeholderData: keepPreviousData,
    }),
};
