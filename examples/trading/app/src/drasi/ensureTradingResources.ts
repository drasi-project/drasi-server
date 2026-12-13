// Copyright 2026 The Drasi Authors.
// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at http://www.apache.org/licenses/LICENSE-2.0

import { DrasiClient, DrasiError, type Component, type ComponentEntry, type DrasiErrorDetails } from '@drasi/react/client';
import {
  TRADING_DEFINITION, TRADING_QUERIES, TRADING_QUERY_IDS, TRADING_REACTION, tradingQueryEntry,
} from './config';

const SETUP_TIMEOUT_MS = 60000;
const POLL_MS = 200;
const isRecord = (value: unknown): value is Record<string, unknown> =>
  value !== null && typeof value === 'object' && !Array.isArray(value);

function canonical(value: unknown): string {
  if (Array.isArray(value)) return `[${value.map(canonical).join(',')}]`;
  if (isRecord(value)) return `{${Object.keys(value).sort().map(key =>
    `${JSON.stringify(key)}:${canonical(value[key])}`).join(',')}}`;
  return JSON.stringify(value);
}

interface ExpectedEntry {
  readonly kind: string;
  readonly inputs: readonly string[];
  readonly config: Readonly<Record<string, unknown>>;
}

/**
 * An existing entry is the app's own when it has the same kind and inputs and
 * every setting the app writes. Settings the app does not write are the
 * operator's to choose.
 */
function matchesEntry(actual: ComponentEntry, expected: ExpectedEntry): boolean {
  const config = actual.config ?? {};
  const sameQuery = (key: string, value: unknown) => key === 'query' && typeof value === 'string' &&
    typeof config.query === 'string' && config.query.trim() === value.trim();
  return actual.kind === expected.kind &&
    canonical(actual.inputs ?? []) === canonical(expected.inputs) &&
    Object.entries(expected.config).every(([key, value]) =>
      sameQuery(key, value) || canonical(config[key]) === canonical(value));
}

/** Only positively identified, known Trading resources are eligible for setup. */
export function canPrepareTrading(error: unknown, instanceId: string): error is DrasiError {
  return error instanceof DrasiError && error.instanceId === instanceId &&
    ['CONTINUOUS_MODEL_NOT_FOUND', 'REACTION_NOT_FOUND', 'RESOURCE_STOPPED', 'RESOURCE_STARTING'].includes(error.code) &&
    ((error.resourceKind === 'query' && TRADING_QUERY_IDS.includes(error.resourceId ?? '')) ||
      (error.resourceKind === 'reaction' && error.resourceId === TRADING_REACTION.id));
}

async function request(
  fetcher: typeof fetch, url: string, signal: AbortSignal, init: RequestInit = {}, resource: DrasiErrorDetails = {},
): Promise<{ status: number; data: unknown }> {
  const details = { ...resource };
  const controller = new AbortController();
  const abort = () => controller.abort();
  const timer = setTimeout(abort, 10000);
  signal.addEventListener('abort', abort, { once: true });
  try {
    signal.throwIfAborted();
    const response = await fetcher(url, { ...init, signal: controller.signal });
    details.status = response.status;
    // A revision conflict means another writer changed the definition first.
    if (response.status === 409 && init.method === 'PUT') return { status: 409, data: null };
    if (!response.ok) {
      throw new DrasiError(response.status === 401 ? 'UNAUTHENTICATED'
        : response.status === 403 ? 'FORBIDDEN'
          : response.status >= 500 ? 'SERVER_UNAVAILABLE' : 'INCOMPATIBLE_RESOURCE', details);
    }
    const body: unknown = await response.json();
    if (!isRecord(body) || body.success !== true || !('data' in body)) {
      throw new DrasiError('INVALID_PAYLOAD', details);
    }
    controller.signal.throwIfAborted();
    return { status: response.status, data: body.data };
  } catch (error) {
    if (signal.aborted && signal.reason instanceof DrasiError) {
      throw new DrasiError(signal.reason.code, details);
    }
    signal.throwIfAborted();
    if (error instanceof DrasiError) throw error;
    throw new DrasiError(error instanceof SyntaxError ? 'INVALID_PAYLOAD' : 'SERVER_UNAVAILABLE', details);
  } finally {
    clearTimeout(timer);
    signal.removeEventListener('abort', abort);
  }
}

/** Preserve the one-instance demo without making the reusable package guess. */
export async function resolveTradingInstance(
  serverUrl: string, fetcher: typeof fetch, signal: AbortSignal, configuredId?: string,
): Promise<string> {
  if (configuredId !== undefined) {
    if (!configuredId.trim()) throw new DrasiError('INVALID_CONFIGURATION');
    return configuredId;
  }
  const { data } = await request(fetcher, `${serverUrl}/api/v1/instances`, signal);
  if (!Array.isArray(data) || !data.every(item => isRecord(item) && typeof item.id === 'string' && item.id)) {
    throw new DrasiError('INVALID_PAYLOAD');
  }
  if (data.length === 0) throw new DrasiError('INSTANCE_NOT_FOUND', { resourceKind: 'instance' });
  if (data.length !== 1) throw new DrasiError('INVALID_CONFIGURATION');
  return data[0].id;
}

function delay(signal: AbortSignal): Promise<void> {
  return new Promise((resolve, reject) => {
    signal.throwIfAborted();
    const done = () => { signal.removeEventListener('abort', abort); resolve(); };
    const timer = setTimeout(done, POLL_MS);
    const abort = () => {
      clearTimeout(timer);
      signal.removeEventListener('abort', abort);
      reject(signal.reason);
    };
    signal.addEventListener('abort', abort, { once: true });
  });
}

interface SetupOptions {
  client: DrasiClient;
  serverUrl: string;
  fetch: typeof fetch;
}

const MAX_REVISION_RETRIES = 3;

async function prepare(
  { client, serverUrl, fetch: fetcher }: SetupOptions, signal: AbortSignal, active: DrasiErrorDetails,
): Promise<void> {
  const instanceId = client.instanceId;
  const instanceUrl = `${serverUrl}/api/v1/instances/${encodeURIComponent(instanceId)}`;
  const details = (kind: 'query' | 'reaction', id: string) => ({ instanceId, resourceKind: kind, resourceId: id });
  const checkState = (component: Component<ComponentEntry>, kind: 'query' | 'reaction') => {
    if (component.status !== undefined &&
        !['Running', 'Starting', 'Reconfiguring', 'Stopped', 'Added'].includes(component.status)) {
      throw new DrasiError('RESOURCE_UNAVAILABLE', { ...details(kind, component.name), resourceStatus: component.status });
    }
  };
  const readQuery = async (id: string) => {
    Object.assign(active, details('query', id));
    const component = await client.getQuery(id, signal);
    const definition = TRADING_QUERIES.find(query => query.id === id)!;
    if (!matchesEntry(component.entry, tradingQueryEntry(definition))) {
      throw new DrasiError('INCOMPATIBLE_RESOURCE', details('query', id));
    }
    checkState(component, 'query');
    return component;
  };
  const readReaction = async () => {
    Object.assign(active, details('reaction', TRADING_REACTION.id));
    const component = await client.getReaction(signal);
    if (!matchesEntry(component.entry, TRADING_REACTION.entry)) {
      throw new DrasiError('INCOMPATIBLE_RESOURCE', details('reaction', TRADING_REACTION.id));
    }
    checkState(component, 'reaction');
    return component;
  };
  const readOptional = async <T,>(read: () => Promise<T>, code: 'CONTINUOUS_MODEL_NOT_FOUND' | 'REACTION_NOT_FOUND') => {
    try { return await read(); }
    catch (error) {
      if (error instanceof DrasiError && error.code === code) return null;
      throw error;
    }
  };
  const readAll = async () => {
    const queries = [];
    for (const id of TRADING_QUERY_IDS) {
      queries.push([id, await readOptional(() => readQuery(id), 'CONTINUOUS_MODEL_NOT_FOUND')] as const);
    }
    return { queries, reaction: await readOptional(readReaction, 'REACTION_NOT_FOUND') };
  };

  // Preflight every Trading entry before any write. Do not merge around an
  // authorization, malformed-data or conflicting-entry failure.
  let current = await readAll();
  const missing = () => current.queries.some(([, component]) => component === null) || current.reaction === null;
  for (let attempt = 0; missing(); attempt += 1) {
    if (attempt === MAX_REVISION_RETRIES) throw new DrasiError('INCOMPATIBLE_RESOURCE', active);
    const firstMissing = current.queries.find(([, component]) => component === null)?.[0];
    const target = firstMissing === undefined
      ? details('reaction', TRADING_REACTION.id) : details('query', firstMissing);
    Object.assign(active, target);
    const { data: runtime } = await request(fetcher, `${instanceUrl}/runtime`, signal, {}, target);
    if (!isRecord(runtime) || typeof runtime.revision !== 'number') throw new DrasiError('INVALID_PAYLOAD', target);
    // Merging adds the missing entries and leaves identical ones unchanged.
    // The revision guard makes a concurrent writer re-run the preflight.
    await request(fetcher, `${instanceUrl}/definition?mode=merge&expectedRevision=${runtime.revision}`, signal, {
      method: 'PUT', headers: { 'Content-Type': 'application/json' },
      body: JSON.stringify(TRADING_DEFINITION),
    }, target);
    current = await readAll();
  }

  const start = async (
    kind: 'query' | 'reaction', id: string, read: () => Promise<Component<ComponentEntry>>,
    known: Component<ComponentEntry>,
  ) => {
    signal.throwIfAborted();
    let component = known;
    if (component.status === 'Stopped') {
      component = await read(); // Another tab may already have started it.
    }
    if (component.status === 'Stopped') {
      const collection = kind === 'query' ? 'continuous-models' : 'reactions';
      try {
        await request(fetcher, `${instanceUrl}/${collection}/${encodeURIComponent(id)}/start`, signal,
          { method: 'POST' }, details(kind, id));
      } catch (error) {
        // The server can report a racing start as an operation error. Accept
        // it only after a compatible, active read.
        if (!(error instanceof DrasiError) || error.status === undefined || error.status < 400 ||
            error.status === 401 || error.status === 403) throw error;
        component = await read();
        if (!['Running', 'Starting', 'Reconfiguring'].includes(component.status ?? '')) throw error;
      }
      component = await read();
    }
    // A component without a status is not built yet; the instance converges it.
    while (component.status !== 'Running') {
      await delay(signal);
      component = await read();
    }
  };
  for (const [id, component] of current.queries) await start('query', id, () => readQuery(id), component!);
  await start('reaction', TRADING_REACTION.id, readReaction, current.reaction!);
}

interface Flight {
  controller: AbortController;
  promise: Promise<void>;
  users: number;
}
const flights = new WeakMap<typeof fetch, Map<string, Flight>>();

/**
 * Bounded, app-owned recovery after a typed eligible failure. Concurrent
 * consumers share work; Web Locks serialize tabs where available. 409/read
 * handles independent clients otherwise. The last cancellation aborts work.
 */
export function ensureTradingResources(
  options: SetupOptions, error: DrasiError, signal: AbortSignal,
): Promise<void> {
  signal.throwIfAborted();
  if (!canPrepareTrading(error, options.client.instanceId)) return Promise.reject(error);
  let scopes = flights.get(options.fetch);
  if (!scopes) { scopes = new Map(); flights.set(options.fetch, scopes); }
  const key = JSON.stringify([options.serverUrl, options.client.instanceId]);
  let flight = scopes.get(key);
  if (!flight || flight.controller.signal.aborted) {
    const controller = new AbortController();
    const active: DrasiErrorDetails = {
      instanceId: options.client.instanceId,
    };
    const timer = setTimeout(() => controller.abort(new DrasiError('SERVER_UNAVAILABLE', active)), SETUP_TIMEOUT_MS);
    const run = () => prepare(options, controller.signal, active);
    const promise = (async () => {
      if (globalThis.navigator?.locks) {
        await navigator.locks.request(`trading-setup:${key}`, { signal: controller.signal }, run);
      } else {
        await run();
      }
    })();
    flight = { controller, promise, users: 0 };
    scopes.set(key, flight);
    const current = flight;
    const cleanup = () => {
      clearTimeout(timer);
      if (scopes.get(key) === current) scopes.delete(key);
    };
    void promise.then(cleanup, cleanup);
  }
  const shared = flight;
  shared.users += 1;
  return new Promise((resolve, reject) => {
    let settled = false;
    const finish = (failure?: unknown) => {
      if (settled) return;
      settled = true;
      signal.removeEventListener('abort', abort);
      shared.users -= 1;
      if (shared.users === 0) shared.controller.abort();
      if (failure !== undefined) reject(failure);
      else resolve();
    };
    const abort = () => finish(signal.reason);
    signal.addEventListener('abort', abort, { once: true });
    void shared.promise.then(() => finish(), failure => finish(failure));
  });
}
