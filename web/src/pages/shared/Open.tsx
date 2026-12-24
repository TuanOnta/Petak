// Where a link in an alert leads: /open?q=payment-prod/payment-7d9f8b6c5d-x2x9k opens the map of that workload.

import { useQuery } from '@tanstack/react-query';
import { getRouteApi, useNavigate } from '@tanstack/react-router';
import { useEffect } from 'react';
import { queries } from '../../api/queries';
import { NOBODY } from '../../city/team';
import { Failure, Loading, useTitle } from '../../ui/parts';

const route = getRouteApi('/shell/open');

export const Open = () => {
  useTitle('Open');
  const { q = '' } = route.useSearch();
  const navigate = useNavigate();
  const found = useQuery(queries.search(q.trim()));
  const { data } = found;
  useEffect(() => {
    if (q.trim() !== '' && !data) return;
    const item = data?.items.find((one) => one.kind !== 'team' && one.group.id === data.only);
    if (item && item.kind !== 'team')
      void navigate({
        to: '/teams/$team',
        params: { team: item.view.teamId ?? NOBODY },
        search: { asset: item.group.id },
        replace: true,
      });
    // It can mean several things, or nothing. The home page shows which.
    else void navigate({ to: '/', search: q.trim() ? { q: q.trim() } : {}, replace: true });
  }, [data, q, navigate]);
  return found.isError ? (
    <Failure error={found.error} retry={() => void found.refetch()} />
  ) : (
    <Loading what="Looking for it" />
  );
};
