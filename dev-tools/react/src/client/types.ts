// Copyright 2026 The Drasi Authors.
// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at http://www.apache.org/licenses/LICENSE-2.0

import type { DrasiError, DrasiErrorDetails } from './errors';

/** JSON values in opaque, plugin-owned read-only configuration. */
export type JsonValue = null | boolean | number | string
  | readonly JsonValue[] | { readonly [key: string]: JsonValue };

/** Validated object row. Applications must narrow/transform its unknown fields. */
export type ResultRow = Record<string, unknown>;

/** Canonical element identity: an output-scoped namespace and an opaque key. Never hashed or truncated. */
export interface ElementIdentity {
  readonly namespace: string;
  readonly id: string;
}

/**
 * A standard graph change from any producer, keyed by canonical identity. A
 * property whose value is `null` is a value; a removed property is named in
 * `removed`. `before` is present only when the record carries a full before
 * image; an absent one is unknown, never an empty row.
 */
export type GraphResultChange<T = ResultRow> =
  /** The element joins the dataset with its complete image. */
  | { readonly kind: 'graph-add'; readonly identity: ElementIdentity; readonly after: T }
  /** The complete image replaces the element, so absent properties are gone. */
  | { readonly kind: 'graph-replace'; readonly identity: ElementIdentity; readonly after: T; readonly before?: T }
  /** Only `set` properties change and `removed` names are dropped; everything else is untouched. */
  | { readonly kind: 'graph-patch'; readonly identity: ElementIdentity; readonly set: Partial<T>;
      readonly removed: readonly string[]; readonly before?: T }
  /** The element leaves the dataset; a deletion may carry only its identity. */
  | { readonly kind: 'graph-delete'; readonly identity: ElementIdentity; readonly before?: T };

/** Insert/replace by the application's stable key, or an explicit before/after change, or a graph change by canonical identity. */
export type ResultChange<T = ResultRow> =
  | { readonly kind: 'upsert'; readonly after: T }
  | { readonly kind: 'update'; readonly before: T; readonly after: T }
  | { readonly kind: 'delete'; readonly before: T }
  | GraphResultChange<T>;

export interface OutputSnapshot<T = ResultRow> {
  readonly kind: 'snapshot';
  readonly outputId: string;
  readonly rows: readonly T[];
  /** Local receipt time for display only, never an ordering cursor. */
  readonly receivedAt: number;
}

export interface OutputDelta<T = ResultRow> {
  readonly kind: 'delta';
  readonly outputId: string;
  readonly changes: readonly ResultChange<T>[];
  readonly receivedAt: number;
  /** SSE reaction wall-clock time, when supplied. Not a snapshot cursor. */
  readonly sourceTimestamp?: number;
}

/** The only accumulated-result boundary. Wire alternatives must use a named adapter. */
export type OutputResult<T = ResultRow> = OutputSnapshot<T> | OutputDelta<T>;

export interface ResultAdapterContext extends Readonly<DrasiErrorDetails> {
  readonly receivedAt: number;
}

/** Synchronous wire validation/normalization. Empty output means a validated heartbeat/no-op. */
export type ResultAdapter = (
  payload: unknown,
  context: ResultAdapterContext,
) => readonly OutputDelta[];

export interface LegacyResultAdapterOptions {
  /** Only consulted for payloads without either query ID spelling. Never overrides an envelope ID. */
  routeUnidentified?: RouteUnidentified;
}

/** Raw identity must also work on sparse deletes. No default, transform, or serialization fallback. */
export type RowKey = (row: Readonly<ResultRow>) => string;

export type QueryStatus =
  | 'initial-loading' | 'live' | 'empty' | 'reconnecting' | 'resynchronizing'
  | 'stale-last-good-data' | 'terminal-error';

export type QueryErrorScope = 'query' | 'connection';

/** Subscription work state; hooks additionally distinguish an empty accumulated result set. */
export interface OutputSubscriptionState {
  readonly status: Exclude<QueryStatus, 'empty'>;
  readonly stale: boolean;
  readonly error: DrasiError | null;
  readonly errorScope: QueryErrorScope | null;
}

/** Calling the handle unsubscribes; retry restarts only this subscription's REST reconciliation. */
export interface OutputSubscription {
  (): void;
  retry(): void;
  getState(): OutputSubscriptionState;
}

export interface ResultReconciliationOptions {
  /** Maximum changes observed during a pending snapshot (default 10000), not a result-set limit. */
  maxPendingChanges?: number;
}

/** Live transport status, not proof that each query snapshot is synchronized. */
export interface ConnectionStatus {
  connected: boolean;
  reconnecting?: boolean;
  error?: DrasiError;
  lastConnected?: Date;
}

/**
 * The settings of one input of a definition entry. `from` names the producer
 * (`name`, or `name.port` for one of its output ports).
 */
export interface InputSettings {
  readonly from: string;
  /** The producer's output port; absent means its primary output. */
  readonly port?: string;
  readonly toPort?: string;
  /** The input's label; absent means the producer's name. */
  readonly as?: string;
  readonly initialState?: boolean;
  /** The consumer plugin's settings for this input, for a query its `nodes`, `relations` and `pipeline`. */
  readonly config?: { readonly [setting: string]: JsonValue };
  readonly [setting: string]: unknown;
}

/** A producer's name (`name` or `name.port`) or an input with its settings. */
export type InputEntry = string | InputSettings;

/**
 * A component as the Server's component endpoints return it: its `name` and
 * its graph-definition entry, in the format a definition writes it. Fields the
 * client does not interpret are kept as JSON.
 */
export interface ComponentEntry {
  readonly name: string;
  readonly kind: string;
  readonly version?: string;
  readonly id?: string;
  readonly description?: string;
  /** The plugin's settings, validated by the kind's published schema. */
  readonly config?: { readonly [setting: string]: JsonValue };
  /** What the component reads, in rank order. */
  readonly inputs?: readonly InputEntry[];
  readonly autoStart?: boolean;
  readonly [field: string]: unknown;
}

/** The definition entry of a Continuous Query: a continuous model whose `config.query` is its query text. */
export interface QueryEntry extends ComponentEntry {
  readonly config: { readonly query: string; readonly [setting: string]: JsonValue };
}

/** The definition entry of a reaction. Its `config` belongs to its plugin. */
export interface ReactionEntry extends ComponentEntry {}

export type ComponentStatus =
  | 'Starting' | 'Running' | 'Stopping' | 'Stopped'
  | 'Error' | 'Reconfiguring' | 'Added' | 'Removed';

/** A component's definition entry and its running state (`{collection}/{name}/status`). */
export interface Component<T extends ComponentEntry> {
  readonly name: string;
  /** The component's UUID, once the instance has assigned it. */
  readonly id?: string;
  /** Lifecycle status; absent while the graph has not built the component yet. */
  readonly status?: ComponentStatus;
  readonly errorMessage?: string;
  readonly entry: T;
}

/** Existing SSE reaction reference, not a deployment definition. */
export interface ReactionReference {
  readonly id: string;
  /** Absolute browser-reachable HTTP(S) URL. Path/query trailing slashes are significant and preserved. */
  readonly endpoint: string;
}

/** Explicit legacy adapter for unidentified rows; routing remains application-owned. */
export type RouteUnidentified = (
  rows: ResultRow[],
  deliver: (outputId: string, rows: ResultRow[]) => void,
) => void;

/** Context for fresh per-request authentication, including each stream opening. */
export interface DrasiRequestContext {
  readonly url: string;
  readonly transport: 'rest' | 'sse';
  readonly signal: AbortSignal;
  readonly instanceId?: string;
}

/** Re-evaluated for every REST request and stream attempt. Never logged or cached as a token. */
export type DrasiHeadersProvider = (
  context: DrasiRequestContext,
) => HeadersInit | Promise<HeadersInit>;

export type DrasiHeaders = HeadersInit | DrasiHeadersProvider;

/** Passed to custom stream factories; each attempt receives its own headers and cancellation signal. */
export interface EventSourceOptions {
  readonly headers: Headers;
  readonly credentials: RequestCredentials;
  readonly signal: AbortSignal;
}

/** Defaults: ten retries after the first attempt, 1s exponential backoff capped at 30s, 10s open timeout. */
export interface ReconnectOptions {
  maxReconnectAttempts?: number;
  initialReconnectDelayMs?: number;
  maxReconnectDelayMs?: number;
  connectionTimeoutMs?: number;
}
