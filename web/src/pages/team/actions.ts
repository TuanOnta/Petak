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

/** An empty note without a link is taken away. */
export const useSetNote = () =>
  useMutation({
    mutationFn: ({ asset, text, link }: { asset: string; text: string; link: string | null }) =>
      answer(api.PUT('/api/assets/{id}/note', { params: { path: { id: asset } }, body: { text, link } })),
    onSuccess: refreshMap,
  });

export const useConnect = () =>
  useMutation({
    mutationFn: (body: Schemas['ConnectionInput']) => answer(api.POST('/api/edges', { body })),
    onSuccess: refreshMap,
  });

/** All of them are saved, or none. */
export const useConnectAll = () =>
  useMutation({
    mutationFn: (items: Schemas['ConnectionInput'][]) => answer(api.POST('/api/edges/batch', { body: { items } })),
    onSuccess: refreshMap,
  });

export const useDisconnect = () =>
  useMutation({
    mutationFn: (id: string) => answer(api.DELETE('/api/edges/{id}', { params: { path: { id } } })),
    onSuccess: refreshMap,
  });

/** Says that petak knows everything an asset calls, even when that is nothing. */
export const useSettleCalls = () =>
  useMutation({
    mutationFn: ({ asset, known }: { asset: string; known: boolean }) =>
      answer(api.PUT('/api/assets/{id}/calls', { params: { path: { id: asset } }, body: { known } })),
    onSuccess: refreshMap,
  });

export const useRemoveMissing = () =>
  useMutation({
    mutationFn: (id: string) => answer(api.DELETE('/api/assets/{id}', { params: { path: { id } } })),
    onSuccess: refreshMap,
  });
