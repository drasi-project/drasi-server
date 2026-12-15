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

import axios, { AxiosInstance, isAxiosError } from 'axios';
import { Source, NewSource, Query, Reaction, QueryResult, DataEvent, ConnectionStatus } from '@/types';
import { DrasiSSEClient, toResultChange } from './SSEClient';

/** The playground's query kind: an indexed continuous query. */
const QUERY_KIND = 'drasi.continuous-model/query';
/** The playground streams each query through its own SSE reaction. */
const SSE_REACTION_KIND = 'drasi.reaction/sse';

interface Entry {
  name: string;
  kind: string;
  autoStart?: boolean;
  inputs?: Array<string | { from: string }>;
  config?: Record<string, any>;
}

interface RuntimeStatus {
  status?: Source['status'];
  errorMessage?: string;
}

/** A failed Server request: its HTTP status and the Server's message. */
export class DrasiRequestError extends Error {
  readonly status?: number;

  constructor(message: string, status?: number) {
    super(message);
    this.status = status;
  }
}

/** The Server's error message, with each located issue, instead of Axios' generic one. */
function serverError(error: unknown): Error {
  if (isAxiosError(error)) {
    const body = error.response?.data as { message?: string; issues?: Array<{ location: string; message: string }> } | undefined;
    const issues = (body?.issues ?? []).map(issue => `${issue.location}: ${issue.message}`);
    return new DrasiRequestError([body?.message ?? error.message, ...issues].join('\n'), error.response?.status);
  }
  return error instanceof Error ? error : new Error(String(error));
}

const inputNames = (entry: Entry) =>
  (entry.inputs ?? []).map(input => typeof input === 'string' ? input : input.from);

export class DrasiClient {
  private apiClient: AxiosInstance;
  private sseClient: DrasiSSEClient;
  private initialized = false;
  private readonly instanceApi: string;
  private sseReactionBasePort = 8381;
  private queryReactions: Map<string, string> = new Map(); // queryId -> reaction base URL

  constructor(baseUrl?: string, instanceId = 'playground-server') {
    if (!instanceId || instanceId === '.' || instanceId === '..') {
      throw new Error('A valid playground instance ID is required.');
    }
    this.instanceApi = `/api/v1/instances/${encodeURIComponent(instanceId)}`;
    const url = baseUrl || 'http://localhost:8380';
    this.apiClient = axios.create({
      baseURL: url,
      headers: { 'Content-Type': 'application/json' },
    });
    this.apiClient.interceptors.response.use(undefined, error => Promise.reject(serverError(error)));
    this.sseClient = new DrasiSSEClient(queryId => this.getQueryResults(queryId));
  }

  /**
   * Initialize connection to Drasi Server
   */
  async initialize(): Promise<void> {
    if (this.initialized) {
      return;
    }

    await this.healthCheck();
    const queries = await this.listQueries();

    // Each query streams through its own SSE reaction.
    for (const query of queries) {
      await this.ensureQuerySSEReaction(query.id);
    }

    // If no queries exist yet, mark as connected (server is healthy)
    if (queries.length === 0) {
      this.sseClient.setConnected();
    }

    this.initialized = true;
  }

  /**
   * Check if Drasi Server is healthy
   */
  async healthCheck(): Promise<void> {
    const response = await this.apiClient.get('/health');
    if (response.status !== 200) {
      throw new Error('Drasi Server is not healthy');
    }
  }

  // ========== Definition entries ==========

  private async entries(collection: 'sources' | 'continuous-models' | 'reactions'): Promise<Entry[]> {
    const response = await this.apiClient.get(`${this.instanceApi}/${collection}`);
    return response.data?.data ?? [];
  }

  private async entry(collection: 'sources' | 'continuous-models' | 'reactions', name: string): Promise<Entry> {
    const response = await this.apiClient.get(`${this.instanceApi}/${collection}/${encodeURIComponent(name)}`);
    return response.data.data;
  }

  /** Each component's status by name, from the instance's runtime. */
  private async statuses(): Promise<Map<string, RuntimeStatus>> {
    const response = await this.apiClient.get(`${this.instanceApi}/runtime`);
    const components: Array<{ name: string } & RuntimeStatus> = response.data?.data?.components ?? [];
    return new Map(components.map(component => [component.name, component]));
  }

  private async status(collection: 'sources' | 'continuous-models' | 'reactions', name: string): Promise<RuntimeStatus> {
    const response = await this.apiClient.get(`${this.instanceApi}/${collection}/${encodeURIComponent(name)}/status`);
    return response.data.data;
  }

  private async create(collection: 'sources' | 'continuous-models' | 'reactions', entry: Entry): Promise<void> {
    await this.apiClient.post(`${this.instanceApi}/${collection}`, entry);
  }

  private async remove(collection: 'sources' | 'continuous-models' | 'reactions', name: string): Promise<void> {
    await this.apiClient.delete(`${this.instanceApi}/${collection}/${encodeURIComponent(name)}`);
  }

  // ========== Source Management ==========

  private toSource(entry: Entry, status?: RuntimeStatus): Source {
    return {
      id: entry.name, kind: entry.kind, auto_start: entry.autoStart, config: entry.config ?? {},
      status: status?.status, error_message: status?.errorMessage,
    };
  }

  /**
   * List all sources
   */
  async listSources(): Promise<Source[]> {
    const [entries, statuses] = await Promise.all([this.entries('sources'), this.statuses()]);
    return entries.map(entry => this.toSource(entry, statuses.get(entry.name)));
  }

  /**
   * Get a specific source
   */
  async getSource(id: string): Promise<Source> {
    const [entry, status] = await Promise.all([this.entry('sources', id), this.status('sources', id)]);
    return this.toSource(entry, status);
  }

  /**
   * Add a source entry to the instance's definition
   */
  async createSource(source: NewSource): Promise<Source> {
    await this.create('sources', {
      name: source.id, kind: source.kind, config: source.config,
      ...(source.autoStart === undefined ? {} : { autoStart: source.autoStart }),
    });
    return this.getSource(source.id);
  }

  /**
   * Delete a source
   */
  async deleteSource(id: string): Promise<void> {
    await this.remove('sources', id);
  }

  /**
   * Start a source
   */
  async startSource(id: string): Promise<void> {
    await this.apiClient.post(`${this.instanceApi}/sources/${encodeURIComponent(id)}/start`);
  }

  /**
   * Stop a source
   */
  async stopSource(id: string): Promise<void> {
    await this.apiClient.post(`${this.instanceApi}/sources/${encodeURIComponent(id)}/stop`);
  }

  // ========== Query Management ==========

  private toQuery(entry: Entry, status?: RuntimeStatus): Query {
    return {
      id: entry.name,
      query: entry.config?.query ?? '',
      inputs: inputNames(entry),
      joins: entry.config?.joins,
      auto_start: entry.autoStart,
      status: status?.status,
      error_message: status?.errorMessage,
    };
  }

  /**
   * List all queries
   */
  async listQueries(): Promise<Query[]> {
    const [entries, statuses] = await Promise.all([this.entries('continuous-models'), this.statuses()]);
    return entries.map(entry => this.toQuery(entry, statuses.get(entry.name)));
  }

  /**
   * Get a specific query
   */
  async getQuery(id: string): Promise<Query> {
    const [entry, status] = await Promise.all([this.entry('continuous-models', id), this.status('continuous-models', id)]);
    return this.toQuery(entry, status);
  }

  /**
   * Add a query and the SSE reaction that streams it
   */
  async createQuery(query: Partial<Query>): Promise<Query> {
    await this.create('continuous-models', {
      name: query.id!,
      kind: QUERY_KIND,
      inputs: query.inputs ?? [],
      config: { query: query.query, ...(query.joins?.length ? { joins: query.joins } : {}) },
      ...(query.auto_start === undefined ? {} : { autoStart: query.auto_start }),
    });
    const createdQuery = await this.getQuery(query.id!);
    await this.ensureQuerySSEReaction(createdQuery.id);
    return createdQuery;
  }

  /**
   * Delete a query and the SSE reaction that streams it
   */
  async deleteQuery(id: string): Promise<void> {
    // The reaction reads the query, so it goes first.
    this.sseClient.close(id);
    this.queryReactions.delete(id);
    try {
      await this.deleteReaction(`sse-${id}`);
    } catch (error) {
      if (!(error instanceof DrasiRequestError && error.status === 404)) throw error;
    }
    await this.remove('continuous-models', id);
  }

  /**
   * Start a query
   */
  async startQuery(id: string): Promise<void> {
    await this.apiClient.post(`${this.instanceApi}/continuous-models/${encodeURIComponent(id)}/start`);
  }

  /**
   * Stop a query
   */
  async stopQuery(id: string): Promise<void> {
    await this.apiClient.post(`${this.instanceApi}/continuous-models/${encodeURIComponent(id)}/stop`);
  }

  /**
   * The query's current rows, from its SSE reaction's snapshot route
   */
  async getQueryResults(queryId: string): Promise<QueryResult> {
    const base = this.queryReactions.get(queryId);
    if (!base) throw new Error(`Query ${queryId} has no SSE reaction`);
    const response = await axios.get(`${base}/snapshot/${encodeURIComponent(queryId)}`);
    if (!Array.isArray(response.data)) throw new Error(`Invalid snapshot of ${queryId}`);
    return { query_id: queryId, snapshot: true, results: response.data.map(toResultChange) };
  }

  // ========== Reaction Management ==========

  private toReaction(entry: Entry, status?: RuntimeStatus): Reaction {
    return {
      id: entry.name, kind: entry.kind, inputs: inputNames(entry), auto_start: entry.autoStart,
      config: entry.config ?? {}, status: status?.status, error_message: status?.errorMessage,
    };
  }

  /**
   * List all reactions
   */
  async listReactions(): Promise<Reaction[]> {
    const [entries, statuses] = await Promise.all([this.entries('reactions'), this.statuses()]);
    return entries.map(entry => this.toReaction(entry, statuses.get(entry.name)));
  }

  /**
   * Get a specific reaction
   */
  async getReaction(id: string): Promise<Reaction> {
    const [entry, status] = await Promise.all([this.entry('reactions', id), this.status('reactions', id)]);
    return this.toReaction(entry, status);
  }

  /**
   * Delete a reaction
   */
  async deleteReaction(id: string): Promise<void> {
    await this.remove('reactions', id);
  }

  /**
   * Start a reaction
   */
  async startReaction(id: string): Promise<void> {
    await this.apiClient.post(`${this.instanceApi}/reactions/${encodeURIComponent(id)}/start`);
  }

  /**
   * Stop a reaction
   */
  async stopReaction(id: string): Promise<void> {
    await this.apiClient.post(`${this.instanceApi}/reactions/${encodeURIComponent(id)}/stop`);
  }

  // ========== Data Injection ==========

  /**
   * Inject data into a source through Server's push proxy
   */
  async injectData(sourceId: string, event: DataEvent): Promise<void> {
    // DELETE has different structure: { operation, id, labels }
    // INSERT/UPDATE have: { operation, element }
    let httpSourceEvent: any;
    if (event.operation?.toLowerCase() === 'delete') {
      httpSourceEvent = {
        operation: 'delete',
        id: (event as any).id,
        labels: (event as any).labels,
        timestamp: event.timestamp ?? Date.now() * 1000000,
      };
    } else {
      httpSourceEvent = {
        operation: event.operation?.toLowerCase() || 'insert',
        element: event.element
      };
    }

    await this.apiClient.post(`${this.instanceApi}/sources/${encodeURIComponent(sourceId)}/push`, httpSourceEvent);
  }

  // ========== SSE Management ==========

  /**
   * Ensure the query's SSE reaction exists and is running, then open its stream
   */
  private async ensureQuerySSEReaction(queryId: string): Promise<void> {
    if (this.queryReactions.has(queryId)) {
      return;
    }
    const reactionId = `sse-${queryId}`;
    let reaction: Reaction | null = null;
    try {
      reaction = await this.getReaction(reactionId);
    } catch (error) {
      if (!(error instanceof DrasiRequestError && error.status === 404)) throw error;
    }

    if (!reaction) {
      // Each query's reaction gets the next free port above the base.
      const used = new Set((await this.listReactions()).map(existing => Number(existing.config.port)));
      let port = this.sseReactionBasePort;
      while (used.has(port)) port += 1;
      await this.create('reactions', {
        name: reactionId,
        kind: SSE_REACTION_KIND,
        inputs: [queryId],
        // The SSE plugin refuses an unauthenticated listener on any other
        // address; the page reads it cross-origin.
        config: {
          host: '127.0.0.1', port, ssePath: '/events', heartbeatIntervalMs: 15000,
          corsAllowedOrigins: [location.origin],
        },
      });
      reaction = await this.getReaction(reactionId);
    } else if (reaction.status === 'Stopped') {
      await this.startReaction(reactionId);
    }

    if (reaction.kind !== SSE_REACTION_KIND || typeof reaction.config.ssePath !== 'string') {
      throw new Error(`Reaction ${reactionId} is not an SSE reaction with an ssePath`);
    }
    const base = `http://localhost:${reaction.config.port}`;
    this.queryReactions.set(queryId, base);
    await this.sseClient.connect(queryId, `${base}${reaction.config.ssePath}`);
  }

  /**
   * Subscribe to real-time query updates
   */
  subscribe(queryId: string, callback: (result: QueryResult) => void): () => void {
    return this.sseClient.subscribe(queryId, callback);
  }

  /**
   * Get connection status
   */
  getConnectionStatus(): ConnectionStatus {
    return this.sseClient.getConnectionStatus();
  }

  /**
   * Subscribe to connection status changes
   */
  onConnectionStatusChange(callback: (status: ConnectionStatus) => void): () => void {
    return this.sseClient.onConnectionStatusChange(callback);
  }

  /**
   * Disconnect from Drasi Server
   */
  async disconnect(): Promise<void> {
    await this.sseClient.disconnect();
    this.initialized = false;
  }
}
