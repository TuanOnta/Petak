// Which cluster someone wants to see, when there are several. It is a cookie, so that every request brings it along, and
// downloads too. It is gone when the browser closes, because nobody should wonder next week where the rest is.

import { useSyncExternalStore } from 'react';

const NAME = 'petak_only';
const listeners = new Set<() => void>();

/** The ID of the only cluster that is shown, or an empty text for all of them. */
export const readOnly = (cookies = document.cookie): string =>
  cookies
    .split(';')
    .map((one) => one.trim().split('='))
    .find(([name]) => name === NAME)?.[1] ?? '';

/** Use `showOnly`, which also asks for the map again. */
export const writeOnly = (cluster: string): void => {
  // biome-ignore lint/suspicious/noDocumentCookie: not every browser has the newer way to write a cookie
  document.cookie = `${NAME}=${cluster}; path=/; SameSite=Strict${cluster ? '' : '; max-age=0'}`;
  for (const listener of listeners) listener();
};

const subscribe = (listener: () => void) => {
  listeners.add(listener);
  // Another tab may have chosen something else in the meantime.
  document.addEventListener('visibilitychange', listener);
  return () => {
    listeners.delete(listener);
    document.removeEventListener('visibilitychange', listener);
  };
};

export const useOnly = (): string => useSyncExternalStore(subscribe, () => readOnly());
