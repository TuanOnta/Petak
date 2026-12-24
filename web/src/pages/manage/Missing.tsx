// What complete syncs did not find any more. It stays on the map until an admin takes it away.

import { useMutation, useQuery } from '@tanstack/react-query';
import { getRouteApi, Link, useNavigate } from '@tanstack/react-router';
import { answer, api } from '../../api/client';
import { queries, refreshMap } from '../../api/queries';
import { NOBODY } from '../../city/team';
import { Empty, Failure, Loading, Mistake, ui, useTitle } from '../../ui/parts';
import { Pager } from '../../ui/Table';
import { count, kind, number, since } from '../../ui/words';
import { useCan } from '../shared/session';
import { useRemoveMissing } from '../team/actions';
import { Head, Sure } from './Manage';
import styles from './Manage.module.css';

const route = getRouteApi('/shell/manage/missing');
const PAGE = 50;

export const Missing = () => {
  useTitle('Not seen any more');
  const { cursor } = route.useSearch();
  const navigate = useNavigate();
  const admin = useCan('admin');
  const list = useQuery(queries.missing(cursor ? { cursor } : {}));
  const remove = useRemoveMissing();
  const clear = useMutation({ mutationFn: () => answer(api.DELETE('/api/missing')), onSuccess: refreshMap });
  if (list.isPending) return <Loading />;
  if (list.isError) return <Failure error={list.error} retry={() => void list.refetch()} />;
  const { items, total, long, next } = list.data;
  const start = Number(cursor ?? 0);
  const go = (to: number) =>
    void navigate({ to: '/manage/missing', search: to > 0 ? { cursor: String(to) } : {}, replace: true });
  return (
    <>
      <Head
        title="Not seen any more"
        about="Their source does not have them any more. They stay on the map, because something that is gone by mistake must not go unnoticed. Remove what was taken down on purpose."
      />
      <Mistake error={remove.error ?? clear.error} />
      {items.length === 0 ? (
        <Empty title={start > 0 ? 'Nothing is left on this page' : 'Everything is still there'}>
          {start > 0 && (
            <button type="button" className={ui.lite} onClick={() => go(0)}>
              See the first page
            </button>
          )}
        </Empty>
      ) : (
        <>
          <table className={ui.table}>
            <caption className="unseen">Not seen any more</caption>
            <thead>
              <tr>
                <th scope="col">Asset</th>
                <th scope="col">Owner</th>
                <th scope="col">Source</th>
                <th scope="col">Not seen since</th>
                {admin && <th scope="col">Change</th>}
              </tr>
            </thead>
            <tbody>
              {items.map(({ group, source, view }) => (
                <tr key={group.id}>
                  <th scope="row" className={styles.links}>
                    <Link to="/teams/$team" params={{ team: view.teamId ?? NOBODY }} search={{ asset: group.id }}>
                      {group.name}
                    </Link>
                    <span className={ui.sub}>{kind(group)}</span>
                  </th>
                  <td>{group.team?.name ?? 'No\u00a0owner'}</td>
                  <td className={ui.muted}>{source}</td>
                  <td className={ui.muted}>{group.missingSince && since(group.missingSince)}</td>
                  {admin && (
                    <td>
                      <div className={styles.actions}>
                        <Sure
                          label="Remove"
                          ask="Its owner, note, and connections go too."
                          yes="Remove it"
                          busy={remove.isPending}
                          onYes={() => remove.mutate(group.id)}
                        />
                      </div>
                    </td>
                  )}
                </tr>
              ))}
            </tbody>
          </table>
          <Pager
            first={start + 1}
            shown={items.length}
            total={total}
            onPrevious={start > 0 ? () => go(Math.max(0, start - PAGE)) : undefined}
            onNext={next ? () => go(Number(next)) : undefined}
          >
            {admin && long > 0 && (
              <Sure
                label={long === 1 ? 'Remove the one gone for 7 days' : `Remove all ${number(long)} gone for 7 days`}
                ask="Their owners, notes, and connections go too."
                yes={`Remove ${count(long, 'asset')}`}
                busy={clear.isPending}
                onYes={() => clear.mutate()}
              />
            )}
          </Pager>
        </>
      )}
    </>
  );
};
