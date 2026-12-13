// Copyright 2026 The Drasi Authors.
// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at http://www.apache.org/licenses/LICENSE-2.0

import { createLegacyResultAdapter, sse034ResultAdapter } from '../src';
import type {
  DrasiClient, DrasiClientOptions, DrasiError, DrasiInitializeOptions, DrasiProviderProps, ReactionReference,
  OutputDelta, OutputSnapshot, OutputSubscriptionState, ResultAdapter, ResultChange,
  RowKey, UseDrasiQueryOptions,
} from '../src';

const reaction: ReactionReference = { id: 'events', endpoint: 'https://events.example/changes' };
const options: DrasiClientOptions = {
  serverUrl: 'https://drasi.example', instanceId: 'analytics', outputIds: ['readings'], reaction,
};
export const provider: DrasiProviderProps = { ...options, children: null };
export const explicitAdapter: DrasiClientOptions = {
  ...options, resultAdapter: sse034ResultAdapter, reconciliation: { maxPendingChanges: 10000 },
};
export const legacyAdapter: ResultAdapter = createLegacyResultAdapter({
  routeUnidentified: (rows, deliver) => deliver('readings', rows),
});
export const rowKey: RowKey = raw => {
  if (typeof raw.id !== 'string' || !raw.id) throw new Error('Missing reading identity');
  return raw.id;
};
export const rawOptions: UseDrasiQueryOptions = { getKey: rowKey, transform: raw => raw };
export const initial: DrasiInitializeOptions = { maxInitialReconnectAttempts: 1 };
export const initialize = (client: DrasiClient): Promise<void> => client.initialize(initial);
// @ts-expect-error Initial retry limits are numeric, not mutation/provisioning modes.
export const invalidInitial: DrasiInitializeOptions = { maxInitialReconnectAttempts: 'manage' };

// @ts-expect-error Instance identity must be explicitly resolved by the consumer.
export const missingInstance: DrasiClientOptions = { serverUrl: options.serverUrl, outputIds: ['readings'], reaction };
// @ts-expect-error Connection options do not accept deployment definitions.
export const deployment: DrasiClientOptions = { ...options, queries: [{ id: 'readings', query: 'MATCH (n) RETURN n', inputs: [] }] };
// @ts-expect-error A server bind port is not a browser endpoint reference.
export const bindSettings: ReactionReference = { id: 'events', port: 8081 };
// @ts-expect-error Legacy routing must be explicitly selected through resultAdapter.
export const topLevelRouting: DrasiClientOptions = { ...options, routeUnidentified() {} };
// @ts-expect-error Raw reads require getKey, not just an identity transform.
export const missingKey: UseDrasiQueryOptions = { transform: raw => raw };
// @ts-expect-error Raw reads require an explicit transform as well as a stable key.
export const missingTransform: UseDrasiQueryOptions = { getKey: rowKey };
// @ts-expect-error Unknown raw fields are not automatically string identities.
export const uncheckedKey: RowKey = raw => raw.id;
// @ts-expect-error Null is not a silently skipped identity.
export const nullKey: RowKey = () => null;
// @ts-expect-error Numeric identity needs an explicit domain string representation.
export const numberKey: RowKey = () => 1;

export const snapshot: OutputSnapshot = { kind: 'snapshot', outputId: 'readings', rows: [], receivedAt: 1 };
export const change: ResultChange = { kind: 'update', before: { id: 'old' }, after: { id: 'new' } };
export const delta: OutputDelta = { kind: 'delta', outputId: 'readings', changes: [change], receivedAt: 2 };
// @ts-expect-error A normalized update requires both sides.
export const missingBefore: ResultChange = { kind: 'update', after: { id: 'new' } };
// @ts-expect-error Deltas cannot masquerade as full snapshots.
export const deltaSnapshot: OutputSnapshot = delta;
export const state: OutputSubscriptionState = {
  status: 'resynchronizing', stale: false, error: null, errorScope: null,
};
// @ts-expect-error Only hooks can determine whether a projected view is empty.
export const emptyState: OutputSubscriptionState = { ...state, status: 'empty' };

export function handleError(error: DrasiError): string {
  const retryable: boolean = error.retryable;
  return error.code === 'CONTINUOUS_MODEL_NOT_FOUND' && !retryable ? error.resourceId ?? '' : error.message;
}
