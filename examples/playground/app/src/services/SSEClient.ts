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

import { QueryResult, ConnectionStatus, ResultChange } from '@/types';

/** Unambiguous key for a canonical element identity. */
export function identityKey(identity: { namespace: string; id: string }): string {
  return `${identity.namespace.length}:${identity.namespace}${identity.id}`;
}

/** One graph change of an SSE reaction frame or snapshot, as a playground row change. */
export function toResultChange(change: any): ResultChange {
  const identity = change?.identity;
  if (!identity || typeof identity.namespace !== 'string' || typeof identity.id !== 'string') {
    throw new Error('Graph change without a canonical identity');
  }
  const key = identityKey(identity);
  switch (change.operation) {
    case 'ADD':
      return { type: 'ADD', key, data: change.after };
    case 'REPLACE':
      return { type: 'UPDATE', key, before: change.before, after: change.after };
    case 'PATCH':
      return { type: 'UPDATE', key, before: change.before, after: change.after, removed: change.removedProperties ?? [] };
    case 'DELETE':
      return { type: 'DELETE', key, before: change.before };
    default:
      throw new Error(`Unknown graph change operation ${change.operation}`);
  }
}

interface Stream {
  endpoint: string;
  source: EventSource | null;
  connected: boolean;
  attempts: number;
  timer?: ReturnType<typeof setTimeout>;
}

/**
 * Consumes the playground's SSE reactions: one stream per query. Each frame is
 * `{output: {alias, component, port}, sequence, publishedAt, changes}`, where
 * `alias` is the query's name. After a stream reconnects, the query's rows are
 * re-read from its reaction's snapshot, because the stream does not replay.
 */
export class DrasiSSEClient {
  private streams: Map<string, Stream> = new Map();
  private subscribers: Map<string, Set<(result: QueryResult) => void>> = new Map();
  private connectionStatus: ConnectionStatus = { connected: false };
  private statusListeners: Set<(status: ConnectionStatus) => void> = new Set();
  private maxReconnectAttempts = 10;
  private reconnectDelay = 1000;

  private readonly snapshot: (queryId: string) => Promise<QueryResult>;

  constructor(snapshot: (queryId: string) => Promise<QueryResult>) {
    this.snapshot = snapshot;
  }

  /** Open the stream of one query's reaction. */
  connect(queryId: string, endpoint: string): Promise<void> {
    this.close(queryId);
    const stream: Stream = { endpoint, source: null, connected: false, attempts: 0 };
    this.streams.set(queryId, stream);
    return new Promise((resolve, reject) => this.open(queryId, stream, resolve, reject));
  }

  private open(queryId: string, stream: Stream, resolve?: () => void, reject?: (error: Error) => void) {
    const source = new EventSource(stream.endpoint);
    stream.source = source;
    source.onopen = () => {
      const reconnected = stream.attempts > 0;
      stream.attempts = 0;
      stream.connected = true;
      this.refreshStatus();
      if (reconnected) void this.resync(queryId);
      resolve?.();
      resolve = undefined;
    };
    source.onmessage = (event) => {
      try {
        this.handleFrame(JSON.parse(event.data));
      } catch (error) {
        console.error('Failed to read SSE frame:', error);
      }
    };
    source.onerror = () => {
      source.close();
      stream.connected = false;
      if (this.streams.get(queryId) !== stream) return;
      if (stream.attempts >= this.maxReconnectAttempts) {
        this.updateConnectionStatus({ connected: false, error: `SSE stream for ${queryId} lost` });
        reject?.(new Error('Max reconnection attempts reached'));
        return;
      }
      stream.attempts += 1;
      const delay = Math.min(this.reconnectDelay * Math.pow(2, stream.attempts - 1), 30000);
      this.updateConnectionStatus({ connected: false, reconnecting: true });
      stream.timer = setTimeout(() => this.open(queryId, stream, resolve, reject), delay);
    };
  }

  private async resync(queryId: string) {
    try {
      this.deliver(await this.snapshot(queryId));
    } catch (error) {
      console.error(`Failed to re-read ${queryId} after reconnecting:`, error);
    }
  }

  private handleFrame(frame: any) {
    if (frame?.type === 'heartbeat') return;
    const queryId = frame?.output?.alias;
    if (typeof queryId !== 'string' || !Array.isArray(frame.changes)) {
      console.warn('Unrecognized SSE frame');
      return;
    }
    this.deliver({
      query_id: queryId,
      sequence: frame.sequence,
      timestamp: frame.publishedAt,
      results: frame.changes.map(toResultChange),
    });
  }

  private deliver(result: QueryResult) {
    this.subscribers.get(result.query_id)?.forEach((callback) => {
      try {
        callback(result);
      } catch (error) {
        console.error(`Error in subscriber callback for ${result.query_id}:`, error);
      }
    });
  }

  /** Subscribe to one query's changes. */
  subscribe(queryId: string, callback: (result: QueryResult) => void): () => void {
    if (!this.subscribers.has(queryId)) {
      this.subscribers.set(queryId, new Set());
    }
    this.subscribers.get(queryId)!.add(callback);
    return () => {
      const callbacks = this.subscribers.get(queryId);
      if (callbacks) {
        callbacks.delete(callback);
        if (callbacks.size === 0) {
          this.subscribers.delete(queryId);
        }
      }
    };
  }

  /** Close one query's stream. */
  close(queryId: string): void {
    const stream = this.streams.get(queryId);
    if (!stream) return;
    clearTimeout(stream.timer);
    stream.source?.close();
    this.streams.delete(queryId);
    this.refreshStatus();
  }

  getConnectionStatus(): ConnectionStatus {
    return { ...this.connectionStatus };
  }

  onConnectionStatusChange(callback: (status: ConnectionStatus) => void): () => void {
    this.statusListeners.add(callback);
    callback(this.connectionStatus);
    return () => {
      this.statusListeners.delete(callback);
    };
  }

  private refreshStatus() {
    const streams = [...this.streams.values()];
    this.updateConnectionStatus(streams.every(stream => stream.connected)
      ? { connected: true }
      : { connected: false, reconnecting: true });
  }

  private updateConnectionStatus(status: ConnectionStatus) {
    this.connectionStatus = status;
    this.statusListeners.forEach((listener) => {
      try {
        listener(status);
      } catch (error) {
        console.error('Error in status listener:', error);
      }
    });
  }

  /** Mark as connected without an SSE stream (e.g., when no queries exist yet). */
  setConnected(): void {
    this.updateConnectionStatus({ connected: true });
  }

  async disconnect(): Promise<void> {
    for (const queryId of [...this.streams.keys()]) this.close(queryId);
    this.updateConnectionStatus({ connected: false });
    this.subscribers.clear();
    this.statusListeners.clear();
  }

  isConnected(): boolean {
    return this.connectionStatus.connected;
  }
}
