import { layout } from './index';
import type { Layout, LayoutInput } from './types';

export interface Question {
  readonly number: number;
  /** The input as JSON. */
  readonly key: string;
}

export interface Answer {
  readonly number: number;
  readonly layout: Layout;
}

self.onmessage = ({ data }: MessageEvent<Question>) => {
  const answer: Answer = { number: data.number, layout: layout(JSON.parse(data.key) as LayoutInput) };
  self.postMessage(answer);
};
