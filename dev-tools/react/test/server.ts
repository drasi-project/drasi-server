// Copyright 2026 The Drasi Authors.
// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at http://www.apache.org/licenses/LICENSE-2.0

import { vi } from 'vitest';
import type { DrasiClientOptions } from '../src/client/DrasiClient';
import { sse034ResultAdapter } from '../src/client/results';
import type { Component, ComponentEntry, ComponentStatus, QueryEntry } from '../src/client/types';

export const refs: DrasiClientOptions = {
  serverUrl: 'https://drasi.invalid',
  instanceId: 'selected / instance',
  outputIds: ['stocks'],
  reaction: { id: 'stream', endpoint: 'https://events.invalid/proxy/events' },
  resultAdapter: sse034ResultAdapter,
  reconnect: { maxReconnectAttempts: 0, initialReconnectDelayMs: 10, maxReconnectDelayMs: 20 },
};

export const json = (data: unknown) => new Response(JSON.stringify({ success: true, data, error: null }));

/** A reaction's snapshot of `rows`: `ADD` changes, each with an identity in `namespace`. */
export const graphSnapshot = (rows: readonly Record<string, unknown>[], namespace = 'stocks') =>
  rows.map((after, index) => ({ operation: 'ADD', identity: { namespace, id: String(index) }, after }));

/**
 * The reaction's answer for a snapshot whose rows a test gives as a Server
 * response: the rows as `ADD` changes; a failure passes through.
 */
export async function asReactionSnapshot(response: Response, namespace?: string): Promise<Response> {
  if (!response.ok) return response;
  const body = await response.json() as { data?: Record<string, unknown>[] };
  return new Response(JSON.stringify(Array.isArray(body.data) ? graphSnapshot(body.data, namespace) : body));
}

/** Whether a request reads the reaction's snapshot of `queryId` (any query when absent). */
export const isSnapshot = (input: RequestInfo | URL, queryId?: string) =>
  new URL(String(input)).pathname.startsWith(`/snapshot/${queryId === undefined ? '' : encodeURIComponent(queryId)}`);
export const failure = (status: number, code = 'INTERNAL_ERROR') =>
  new Response(JSON.stringify({ code, message: 'Sensitive server detail must not escape' }), { status });

export function queryEntry(name: string, overrides: Partial<QueryEntry> = {}): QueryEntry {
  return {
    name, kind: 'drasi.continuous-model/query', version: '1', inputs: [],
    config: { query: 'MATCH (n) RETURN n' },
    ...overrides,
  };
}

export function componentStatus(name: string, ...state: [ComponentStatus?]) {
  const status = state.length ? state[0] : 'Running';
  return { name, id: `${name}-uuid`, ...(status === undefined ? {} : { status }) };
}

export function component<T extends ComponentEntry>(
  entry: T, status: ComponentStatus = 'Running',
): Component<T> {
  return { name: entry.name, id: `${entry.name}-uuid`, status, entry };
}

export function deferred<T>() {
  let resolve!: (value: T) => void;
  const promise = new Promise<T>(done => { resolve = done; });
  return { promise, resolve };
}

export class ReadServer {
  queryStatus: ComponentStatus | undefined = 'Running';
  reactionStatus: ComponentStatus = 'Running';
  missing: 'query' | 'reaction' | 'instance' | null = null;
  reaction: { name: string; kind: string; version?: string; inputs?: unknown[]; config?: Record<string, unknown> } = {
    name: 'stream', kind: 'drasi.reaction/sse', version: '1', inputs: ['stocks'],
    config: { host: '127.0.0.1', port: 9999, ssePath: '/internal' },
  };
  snapshot = () => Promise.resolve(json([{ id: 'A', value: '10', price: 10 }]));
  fetch = vi.fn(async (input: RequestInfo | URL, init?: RequestInit): Promise<Response> => {
    init?.signal?.throwIfAborted();
    const url = new URL(String(input));
    if (url.origin === new URL(refs.reaction.endpoint).origin && isSnapshot(url)) {
      return asReactionSnapshot(await this.snapshot());
    }
    const prefix = `/api/v1/instances/${encodeURIComponent(refs.instanceId)}/`;
    if (!url.pathname.startsWith(prefix)) throw new Error(`Unscoped request: ${url}`);
    if (this.missing === 'instance') return failure(404, 'INSTANCE_NOT_FOUND');
    const [collection, name, suffix] = url.pathname.slice(prefix.length).split('/').map(decodeURIComponent);
    if (collection === 'continuous-models') {
      if (this.missing === 'query') return failure(404, 'CONTINUOUS_MODEL_NOT_FOUND');
      return json(suffix === 'status' ? componentStatus(name, this.queryStatus) : queryEntry(name));
    }
    if (collection === 'reactions' && name === 'stream') {
      if (this.missing === 'reaction') return failure(404, 'REACTION_NOT_FOUND');
      return json(suffix === 'status' ? componentStatus(name, this.reactionStatus) : this.reaction);
    }
    throw new Error(`Unexpected request: ${url}`);
  });
}
