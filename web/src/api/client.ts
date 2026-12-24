// Talks to the server. The types come from its own description, so they are never written by hand.

import createClient from 'openapi-fetch';
import type { components, paths } from './schema';

export type Schemas = components['schemas'];

export const api = createClient<paths>({ baseUrl: window.location.origin });

/** An answer that is not the one we asked for. The message is safe to show. */
export class Problem extends Error {
  readonly status: number;
  readonly code: string;
  readonly details: Readonly<Record<string, unknown>>;

  constructor(status: number, code: string, message: string, details: Readonly<Record<string, unknown>> = {}) {
    super(message);
    this.status = status;
    this.code = code;
    this.details = details;
  }
}

const isRecord = (value: unknown): value is Record<string, unknown> => typeof value === 'object' && value !== null;

const problem = (status: number, body: unknown): Problem => {
  if (isRecord(body) && typeof body.message === 'string' && typeof body.code === 'string') {
    return new Problem(status, body.code, body.message, isRecord(body.details) ? body.details : {});
  }
  return new Problem(status, 'no_answer', 'petak did not answer as expected. Try again in a moment.');
};

interface Reply<T> {
  readonly data?: T;
  readonly error?: unknown;
  readonly response: Response;
}

const reach = async <T>(request: Promise<Reply<T>>): Promise<Reply<T>> => {
  try {
    return await request;
  } catch (error) {
    if (error instanceof DOMException && error.name === 'AbortError') throw error;
    throw new Problem(0, 'offline', 'petak cannot be reached. Check your connection and try again.');
  }
};

/** The data of an answer, or a `Problem` that says what went wrong and what to do. */
export const answer = async <T>(request: Promise<Reply<T>>): Promise<T> => {
  const reply = await reach(request);
  if (!reply.response.ok) throw problem(reply.response.status, reply.error);
  return reply.data as T;
};

/** An answer in words, as a bot gets it. "There is no such asset" is one too. */
export const words = async (request: Promise<Reply<string>>): Promise<string> => {
  const reply = await reach(request);
  if (reply.response.status === 404 && typeof reply.error === 'string') return reply.error;
  if (!reply.response.ok) throw problem(reply.response.status, reply.error);
  return reply.data ?? '';
};

/** Sends a file as it is. */
export const sendFile = async <T>(path: string, file: Blob): Promise<T> => {
  let response: Response;
  try {
    response = await fetch(path, { method: 'POST', body: file, headers: { 'content-type': 'text/csv' } });
  } catch {
    throw new Problem(0, 'offline', 'The file could not be sent. If you changed it, choose it again.');
  }
  const body: unknown = await response.json().catch(() => undefined);
  if (!response.ok) throw problem(response.status, body);
  return body as T;
};
