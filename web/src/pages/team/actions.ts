// What people can change about an asset.

import { useMutation } from '@tanstack/react-query';
import { answer, api, type Schemas } from '../../api/client';
import { refreshMap } from '../../api/queries';

export const useSetOwner = () =>
  useMutation({
    mutationFn: ({ asset, team }: { asset: string; team: string | null }) =>
      answer(api.PUT('/api/assets/{id}/owner', { params: { path: { id: asset } }, body: { teamId: team } })),
    onSuccess: refreshMap,
  });

export const useConnect = () =>
  useMutation({
    mutationFn: (body: Schemas['ConnectionInput']) => answer(api.POST('/api/edges', { body })),
    onSuccess: refreshMap,
  });

export const useDisconnect = () =>
  useMutation({
    mutationFn: (id: string) => answer(api.DELETE('/api/edges/{id}', { params: { path: { id } } })),
    onSuccess: refreshMap,
  });

export const useRemoveMissing = () =>
  useMutation({
    mutationFn: (id: string) => answer(api.DELETE('/api/assets/{id}', { params: { path: { id } } })),
    onSuccess: refreshMap,
  });
