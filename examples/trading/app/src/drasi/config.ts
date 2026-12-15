/// <reference types="vite/client" />
// Copyright 2025 The Drasi Authors.
//
// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at
//
//     http://www.apache.org/licenses/LICENSE-2.0
//
// Unless required by applicable law or agreed to in writing, software
// distributed under the License is distributed on an "AS IS" BASIS,
// WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
// See the License for the specific language governing permissions and
// limitations under the License.

/**
 * Trading-application configuration for the reusable `@drasi/react` package.
 *
 * Everything in this file is specific to the Trading example: its continuous
 * queries and the SSE reaction that streams them, as the graph-definition
 * entries the app merges into the Trading instance. The reusable components
 * contain none of this — the package receives only references; setup stays
 * in this application.
 */

import { DrasiError, nativeGraphResultAdapter } from '@drasi/react/client';
import { ALL_QUERIES, type QueryJoin } from '@/services/queries';

/** Base URL of the Drasi Server REST API used by the Trading example. */
function environment(name: string): string | undefined {
  return import.meta.env?.[name] ?? (typeof process === 'undefined' ? undefined : process.env[name]);
}
const ssePort = Number(environment('VITE_TRADING_SSE_PORT') ?? 8281);
if (!Number.isInteger(ssePort) || ssePort <= 0 || ssePort > 65535) {
  throw new DrasiError('INVALID_CONFIGURATION');
}
export const DRASI_SERVER_URL = environment('VITE_DRASI_SERVER_URL') ?? 'http://localhost:8280';

/** The page's origin, which reads the reaction's stream and snapshots cross-origin. */
const APP_ORIGIN = environment('VITE_TRADING_APP_ORIGIN')
  ?? (typeof location === 'undefined' ? 'http://localhost:5273' : location.origin);

/** One continuous query of the Trading example, as the app declares it. */
export interface TradingQueryDefinition {
  readonly id: string;
  readonly description: string;
  readonly query: string;
  /** Producer names, in rank order. */
  readonly inputs: readonly string[];
  readonly joins: readonly QueryJoin[];
}

/** All continuous queries the Trading example multiplexes over one connection. */
export const TRADING_QUERIES: TradingQueryDefinition[] = ALL_QUERIES.map(({ id, description, query, inputs, joins }) => ({
  id, description, query, inputs, joins,
}));
export const TRADING_QUERY_IDS = TRADING_QUERIES.map(query => query.id);

/** A query's definition entry: a Continuous Query (`drasi.continuous-model/query`). */
export function tradingQueryEntry(query: TradingQueryDefinition) {
  return {
    kind: 'drasi.continuous-model/query',
    description: query.description,
    inputs: [...query.inputs],
    config: {
      query: query.query,
      ...(query.joins.length > 0 ? { joins: query.joins.map(join => ({ id: join.id, keys: join.keys.map(key => ({ ...key })) })) } : {}),
      outboxCapacity: 1000,
    },
  };
}

/**
 * The SSE reaction that streams every query over a single connection. It
 * listens on loopback (the SSE plugin refuses an unauthenticated listener on
 * any other address) and lets the page's origin read it.
 */
export const TRADING_REACTION = {
  id: 'sse-stream',
  entry: {
    kind: 'drasi.reaction/sse',
    inputs: TRADING_QUERY_IDS,
    config: {
      host: environment('VITE_TRADING_SSE_HOST') ?? '127.0.0.1',
      port: ssePort,
      ssePath: '/events',
      heartbeatIntervalMs: 15000,
      corsAllowedOrigins: [APP_ORIGIN],
    },
  },
};

/** The components the app merges into the Trading instance's definition. */
export const TRADING_DEFINITION = {
  version: 1,
  continuousModels: Object.fromEntries(TRADING_QUERIES.map(query => [query.id, tradingQueryEntry(query)])),
  reactions: { [TRADING_REACTION.id]: TRADING_REACTION.entry },
};

/** The browser URL is not the reaction's server bind address. */
export const TRADING_STREAM = {
  id: TRADING_REACTION.id,
  endpoint: environment('VITE_TRADING_SSE_URL') ?? `http://localhost:${ssePort}/events`,
};

/**
 * The SSE reaction sends standard graph changes, each naming its query, and
 * serves each query's current rows beside its event stream.
 */
export const tradingResultAdapter = nativeGraphResultAdapter;
export const TRADING_GRAPH_SNAPSHOTS = {
  url: (queryId: string) => new URL(`/snapshot/${encodeURIComponent(queryId)}`, TRADING_STREAM.endpoint).toString(),
};
