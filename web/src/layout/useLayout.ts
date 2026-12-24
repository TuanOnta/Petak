// Works out layouts next to the page, so that the page never stops answering.

import { useEffect, useState } from 'react';
import type { Answer, Question } from './layout.worker';
import type { Layout, LayoutInput } from './types';

/** The old map stays for this long before a loading state takes its place. */
const PATIENCE = 300;
const REMEMBERED = 60;

let worker: Worker | undefined;
let count = 0;
const waiting = new Map<number, { done: (layout: Layout) => void; failed: (error: Error) => void }>();
const known = new Map<string, Promise<Layout>>();

const start = (): Worker => {
  const next = new Worker(new URL('./layout.worker.ts', import.meta.url), { type: 'module' });
  next.onmessage = ({ data }: MessageEvent<Answer>) => {
    waiting.get(data.number)?.done(data.layout);
    waiting.delete(data.number);
  };
  next.onerror = () => {
    for (const { failed } of waiting.values()) failed(new Error('The map could not be arranged.'));
    waiting.clear();
    known.clear();
    worker = undefined;
  };
  return next;
};

const ask = (key: string): Promise<Layout> => {
  const before = known.get(key);
  if (before) return before;
  worker ??= start();
  const number = count++;
  const answer = new Promise<Layout>((done, failed) => {
    waiting.set(number, { done, failed });
  });
  const question: Question = { number, key };
  worker.postMessage(question);
  known.set(key, answer);
  const oldest = known.keys().next().value;
  if (known.size > REMEMBERED && oldest !== undefined) known.delete(oldest);
  return answer;
};

export interface Arranged {
  readonly layout: Layout;
  /** The input it belongs to. */
  readonly key: string;
}

interface State {
  readonly ready: Arranged | undefined;
  readonly slow: boolean;
  readonly failed: boolean;
}

/** The text that stands for an input. The same text means the same map. */
export const keyOf = (input: LayoutInput): string => JSON.stringify(input);

/**
 * The newest layout that is ready. While the next one is being worked out, this is still the old one, and
 * `slow` says when that takes so long that people should know.
 */
export const useLayout = (key: string | undefined): State => {
  const [state, setState] = useState<State>({ ready: undefined, slow: false, failed: false });
  useEffect(() => {
    if (key === undefined) return;
    let current = true;
    const patience = setTimeout(() => current && setState((old) => ({ ...old, slow: true })), PATIENCE);
    ask(key).then(
      (layout) => {
        clearTimeout(patience);
        if (current) setState({ ready: { layout, key }, slow: false, failed: false });
      },
      () => {
        clearTimeout(patience);
        if (current) setState((old) => ({ ...old, slow: false, failed: true }));
      },
    );
    return () => {
      current = false;
      clearTimeout(patience);
    };
  }, [key]);
  return state;
};
