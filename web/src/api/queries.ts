// Every question to the server, with the key that its answer is remembered under.

import { keepPreviousData, QueryCache, QueryClient, queryOptions } from '@tanstack/react-query';
import { answer, api, Problem, type Schemas } from './client';

const MINUTE = 60_000;

export const client: QueryClient = new QueryClient({
  queryCache: new QueryCache({
    onError: (error, query) => {
      // The session ended somewhere else. The sign-in page takes over, and the address stays.
      if (error instanceof Problem && error.status === 401 && query.queryKey[0] !== 'session') {
        void client.invalidateQueries({ queryKey: ['session'] });
      }
    },
  }),
  defaultOptions: {
    queries: {
      staleTime: 10_000,
      // What is wrong with a request does not change when it is sent again. A bad connection does.
      retry: (count, error) => count < 2 && !(error instanceof Problem && error.status >= 400 && error.status < 500),
    },
  },
});

/**
 * Someone signed in or out. What the last person saw is forgotten. The session itself is replaced and not removed,
 * because the page that shows it would otherwise wait for a session that nobody asks for any more.
 */
export const changePerson = (session: Schemas['SessionInfo']): void => {
  client.setQueryData(['session'], session);
  client.removeQueries({ predicate: (query) => query.queryKey[0] !== 'session' });
};

export const NOBODY_HERE: Schemas['SessionInfo'] = { user: null, hasAccounts: true, hasSources: null };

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
  users: () =>
    queryOptions({ queryKey: ['users'], queryFn: ({ signal }) => answer(api.GET('/api/users', { signal })) }),
  audit: (cursor?: number) =>
    queryOptions({
      queryKey: ['audit', cursor],
      queryFn: ({ signal }) => answer(api.GET('/api/audit', { signal, params: { query: cursor ? { cursor } : {} } })),
      placeholderData: keepPreviousData,
    }),
};
