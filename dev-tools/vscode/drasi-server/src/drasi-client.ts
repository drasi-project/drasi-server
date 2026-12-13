import axios, { AxiosResponse } from 'axios';
import {
  ApiResponse, ComponentEvent, ComponentListItem, ComponentStatus, ConfigurationChange, CreateInstanceRequest, DefinitionIssue, ErrorBody,
  InstanceListItem, LogMessage,
} from './models/common';
import { ConnectionRegistry } from './sdk/config';
import { liveViewEndpoint, type LiveViewEndpoint } from './live-view';

const CONTENT_TYPE = 'Content-Type';
const ACCEPT = 'Accept';

export class DrasiClient {
  private registry: ConnectionRegistry;
  private readonly timeout = 10000;
  private _apiVersion: string = 'v1';

  constructor(registry: ConnectionRegistry) {
    this.registry = registry;
  }

  get apiVersion(): string {
    return this._apiVersion;
  }

  set apiVersion(version: string) {
    this._apiVersion = version;
  }

  private get apiBase(): string {
    return `/api/${this._apiVersion}`;
  }

  private get baseUrl(): string {
    return this.registry.getCurrentConnection().url;
  }

  private async get<T>(path: string): Promise<AxiosResponse<T>> {
    return axios.get<T>(`${this.baseUrl}${path}`, {
      validateStatus: () => true,
      timeout: this.timeout,
    });
  }

  private async post<T>(path: string, data?: any): Promise<AxiosResponse<T>> {
    return axios.post<T>(`${this.baseUrl}${path}`, data, {
      validateStatus: () => true,
      timeout: this.timeout,
    });
  }

  private async put<T>(path: string, data?: any, contentType?: string): Promise<AxiosResponse<T>> {
    return axios.put<T>(`${this.baseUrl}${path}`, data, {
      validateStatus: () => true,
      timeout: this.timeout,
      headers: contentType ? { [CONTENT_TYPE]: contentType } : undefined,
    });
  }

  private async delete<T>(path: string): Promise<AxiosResponse<T>> {
    return axios.delete<T>(`${this.baseUrl}${path}`, {
      validateStatus: () => true,
      timeout: this.timeout,
    });
  }

  async listInstances(): Promise<InstanceListItem[]> {
    const res = await this.get<ApiResponse<InstanceListItem[]>>(`${this.apiBase}/instances`);
    if (!res.data?.success) {
      throw failure(res);
    }
    return res.data.data ?? [];
  }

  async createInstance(request: CreateInstanceRequest): Promise<void> {
    const res = await this.post<ApiResponse<any>>(`${this.apiBase}/instances`, request);
    if (!res.data?.success) {
      throw failure(res);
    }
  }

  async checkHealth(): Promise<boolean> {
    return DrasiClient.checkHealthForUrl(this.baseUrl);
  }

  static async checkHealthForUrl(baseUrl: string): Promise<boolean> {
    try {
      const res = await axios.get(`${baseUrl}/health`, {
        validateStatus: () => true,
        timeout: 3000,
      });
      return res.status === 200;
    } catch {
      return false;
    }
  }

  async getCurrentInstanceId(): Promise<string> {
    const connection = this.registry.getCurrentConnection();
    if (connection.instanceId) {
      return connection.instanceId;
    }
    throw new Error('No instance selected. Select or create an instance before operating on components.');
  }

  private instancePath(instanceId: string, ...segments: string[]) {
    return [`${this.apiBase}/instances/${encodeURIComponent(instanceId)}`, ...segments.map(encodeURIComponent)].join('/');
  }

  /** The components of one collection, each with its status from the instance's runtime. */
  async listComponents(collection: string): Promise<ComponentListItem[]> {
    const instanceId = await this.getCurrentInstanceId();
    const [entries, runtime] = await Promise.all([
      this.get<ApiResponse<Record<string, unknown>[]>>(this.instancePath(instanceId, collection)),
      this.get<ApiResponse<{ components: { name: string; status?: ComponentStatus }[] }>>(
        this.instancePath(instanceId, 'runtime'),
      ),
    ]);
    if (!entries.data?.success) {
      throw failure(entries);
    }
    const statuses = new Map((runtime.data?.data?.components ?? []).map((component) => [component.name, component.status]));
    return (entries.data.data ?? []).map((entry) => ({
      id: String(entry.name),
      status: statuses.get(String(entry.name)),
      entry,
    }));
  }

  async listSources(): Promise<ComponentListItem[]> {
    return this.listComponents('sources');
  }

  async listContinuousModels(): Promise<ComponentListItem[]> {
    return this.listComponents('continuous-models');
  }

  async listReactions(): Promise<ComponentListItem[]> {
    return this.listComponents('reactions');
  }

  async deleteSource(id: string) {
    const instanceId = await this.getCurrentInstanceId();
    const res = await this.delete<ApiResponse<any>>(`${this.apiBase}/instances/${instanceId}/sources/${id}`);
    if (!res.data?.success) {
      throw failure(res);
    }
  }

  async deleteContinuousModel(id: string) {
    const instanceId = await this.getCurrentInstanceId();
    const res = await this.delete<ApiResponse<any>>(`${this.apiBase}/instances/${instanceId}/continuous-models/${id}`);
    if (!res.data?.success) {
      throw failure(res);
    }
  }

  async deleteReaction(id: string) {
    const instanceId = await this.getCurrentInstanceId();
    const res = await this.delete<ApiResponse<any>>(`${this.apiBase}/instances/${instanceId}/reactions/${id}`);
    if (!res.data?.success) {
      throw failure(res);
    }
  }

  async startSource(id: string) {
    const instanceId = await this.getCurrentInstanceId();
    const res = await this.post<ApiResponse<any>>(`${this.apiBase}/instances/${instanceId}/sources/${id}/start`);
    if (!res.data?.success) {
      throw failure(res);
    }
  }

  async stopSource(id: string) {
    const instanceId = await this.getCurrentInstanceId();
    const res = await this.post<ApiResponse<any>>(`${this.apiBase}/instances/${instanceId}/sources/${id}/stop`);
    if (!res.data?.success) {
      throw failure(res);
    }
  }

  async startContinuousModel(id: string) {
    const instanceId = await this.getCurrentInstanceId();
    const res = await this.post<ApiResponse<any>>(`${this.apiBase}/instances/${instanceId}/continuous-models/${id}/start`);
    if (!res.data?.success) {
      throw failure(res);
    }
  }

  async stopContinuousModel(id: string) {
    const instanceId = await this.getCurrentInstanceId();
    const res = await this.post<ApiResponse<any>>(`${this.apiBase}/instances/${instanceId}/continuous-models/${id}/stop`);
    if (!res.data?.success) {
      throw failure(res);
    }
  }

  async startReaction(id: string) {
    const instanceId = await this.getCurrentInstanceId();
    const res = await this.post<ApiResponse<any>>(`${this.apiBase}/instances/${instanceId}/reactions/${id}/start`);
    if (!res.data?.success) {
      throw failure(res);
    }
  }

  async stopReaction(id: string) {
    const instanceId = await this.getCurrentInstanceId();
    const res = await this.post<ApiResponse<any>>(`${this.apiBase}/instances/${instanceId}/reactions/${id}/stop`);
    if (!res.data?.success) {
      throw failure(res);
    }
  }

  /** The live view of `query` in instance `instanceId`, relayed by the Server. */
  liveViewEndpoint(instanceId: string, query: string): LiveViewEndpoint {
    return liveViewEndpoint(this.baseUrl, this.apiBase, instanceId, query);
  }

  /** The Server's base URL. */
  get serverUrl(): string {
    return this.baseUrl;
  }

  async getSourceEvents(id: string, limit = 100): Promise<ComponentEvent[]> {
    const instanceId = await this.getCurrentInstanceId();
    const res = await this.get<ApiResponse<ComponentEvent[]>>(
      `${this.apiBase}/instances/${instanceId}/sources/${id}/events?limit=${limit}`
    );
    if (!res.data?.success) {
      throw failure(res);
    }
    return res.data.data ?? [];
  }

  async getContinuousModelEvents(id: string, limit = 100): Promise<ComponentEvent[]> {
    const instanceId = await this.getCurrentInstanceId();
    const res = await this.get<ApiResponse<ComponentEvent[]>>(
      `${this.apiBase}/instances/${instanceId}/continuous-models/${id}/events?limit=${limit}`
    );
    if (!res.data?.success) {
      throw failure(res);
    }
    return res.data.data ?? [];
  }

  async getReactionEvents(id: string, limit = 100): Promise<ComponentEvent[]> {
    const instanceId = await this.getCurrentInstanceId();
    const res = await this.get<ApiResponse<ComponentEvent[]>>(
      `${this.apiBase}/instances/${instanceId}/reactions/${id}/events?limit=${limit}`
    );
    if (!res.data?.success) {
      throw failure(res);
    }
    return res.data.data ?? [];
  }

  async getSourceLogs(id: string, limit = 100): Promise<LogMessage[]> {
    const instanceId = await this.getCurrentInstanceId();
    const res = await this.get<ApiResponse<LogMessage[]>>(
      `${this.apiBase}/instances/${instanceId}/sources/${id}/logs?limit=${limit}`
    );
    if (!res.data?.success) {
      throw failure(res);
    }
    return res.data.data ?? [];
  }

  async getContinuousModelLogs(id: string, limit = 100): Promise<LogMessage[]> {
    const instanceId = await this.getCurrentInstanceId();
    const res = await this.get<ApiResponse<LogMessage[]>>(
      `${this.apiBase}/instances/${instanceId}/continuous-models/${id}/logs?limit=${limit}`
    );
    if (!res.data?.success) {
      throw failure(res);
    }
    return res.data.data ?? [];
  }

  async getReactionLogs(id: string, limit = 100): Promise<LogMessage[]> {
    const instanceId = await this.getCurrentInstanceId();
    const res = await this.get<ApiResponse<LogMessage[]>>(
      `${this.apiBase}/instances/${instanceId}/reactions/${id}/logs?limit=${limit}`
    );
    if (!res.data?.success) {
      throw failure(res);
    }
    return res.data.data ?? [];
  }

  getSourceEventsStreamUrl(id: string): string {
    const instanceId = this.registry.getCurrentConnection().instanceId;
    if (!instanceId) {
      throw new Error('No instance selected for event stream');
    }
    return `${this.baseUrl}${this.apiBase}/instances/${instanceId}/sources/${id}/events/stream`;
  }

  getContinuousModelEventsStreamUrl(id: string): string {
    const instanceId = this.registry.getCurrentConnection().instanceId;
    if (!instanceId) {
      throw new Error('No instance selected for event stream');
    }
    return `${this.baseUrl}${this.apiBase}/instances/${instanceId}/continuous-models/${id}/events/stream`;
  }

  getReactionEventsStreamUrl(id: string): string {
    const instanceId = this.registry.getCurrentConnection().instanceId;
    if (!instanceId) {
      throw new Error('No instance selected for event stream');
    }
    return `${this.baseUrl}${this.apiBase}/instances/${instanceId}/reactions/${id}/events/stream`;
  }

  getSourceLogsStreamUrl(id: string): string {
    const instanceId = this.registry.getCurrentConnection().instanceId;
    if (!instanceId) {
      throw new Error('No instance selected for log stream');
    }
    return `${this.baseUrl}${this.apiBase}/instances/${instanceId}/sources/${id}/logs/stream`;
  }

  getContinuousModelLogsStreamUrl(id: string): string {
    const instanceId = this.registry.getCurrentConnection().instanceId;
    if (!instanceId) {
      throw new Error('No instance selected for log stream');
    }
    return `${this.baseUrl}${this.apiBase}/instances/${instanceId}/continuous-models/${id}/logs/stream`;
  }

  getReactionLogsStreamUrl(id: string): string {
    const instanceId = this.registry.getCurrentConnection().instanceId;
    if (!instanceId) {
      throw new Error('No instance selected for log stream');
    }
    return `${this.baseUrl}${this.apiBase}/instances/${instanceId}/reactions/${id}/logs/stream`;
  }

  /** A component's `name` and definition entry, as a create or replace takes it. */
  async getComponentEntry(collection: string, name: string): Promise<Record<string, unknown>> {
    const instanceId = await this.getCurrentInstanceId();
    const res = await this.get<ApiResponse<Record<string, unknown>>>(this.instancePath(instanceId, collection, name));
    if (!res.data?.success) {
      throw failure(res);
    }
    return res.data.data ?? {};
  }

  /** Creates or replaces one component of `instanceId`'s definition. */
  async applyEntry(instanceId: string, collection: string, name: string, entry: Record<string, unknown>) {
    const res = await this.put<ApiResponse<{ change: ConfigurationChange }>>(
      this.instancePath(instanceId, collection, name),
      entry,
    );
    if (!res.data?.success) {
      throw failure(res);
    }
    return res.data.data?.change;
  }

  /** The instance's definition as YAML. */
  async exportDefinition(instanceId: string): Promise<string> {
    const res = await axios.get<string>(`${this.baseUrl}${this.instancePath(instanceId, 'definition')}`, {
      validateStatus: () => true,
      timeout: this.timeout,
      headers: { [ACCEPT]: 'application/yaml' },
      responseType: 'text',
      transformResponse: (data) => data,
    });
    if (res.status < 200 || res.status >= 300) {
      throw failure({ ...res, data: safeJson(res.data) });
    }
    return res.data;
  }

  /** The change applying `definition` (YAML text) would make. */
  async previewDefinition(instanceId: string, definition: string, mode: 'merge' | 'replace'): Promise<ConfigurationChange> {
    const res = await axios.post<ApiResponse<ConfigurationChange>>(
      `${this.baseUrl}${this.instancePath(instanceId, 'definition', 'preview')}?mode=${mode}`,
      definition,
      { validateStatus: () => true, timeout: this.timeout, headers: { [CONTENT_TYPE]: 'application/yaml' } },
    );
    if (!res.data?.success || !res.data.data) {
      throw failure(res);
    }
    return res.data.data;
  }

  /** Applies `definition` (YAML text) to the instance, at the revision its preview was made at. */
  async applyDefinition(
    instanceId: string,
    definition: string,
    mode: 'merge' | 'replace',
    expectedRevision?: number,
  ): Promise<ConfigurationChange | undefined> {
    const query = new URLSearchParams({ mode });
    if (expectedRevision !== undefined) {
      query.set('expectedRevision', String(expectedRevision));
    }
    const res = await this.put<ApiResponse<{ change: ConfigurationChange }>>(
      `${this.instancePath(instanceId, 'definition')}?${query}`,
      definition,
      'application/yaml',
    );
    if (!res.data?.success) {
      throw failure(res);
    }
    return res.data.data?.change;
  }

  /** The configuration changes after `after`. */
  async listChanges(instanceId: string, after = 0): Promise<ConfigurationChange[]> {
    const res = await this.get<ApiResponse<ConfigurationChange[]>>(`${this.instancePath(instanceId, 'changes')}?after=${after}`);
    if (!res.data?.success) {
      throw failure(res);
    }
    return res.data.data ?? [];
  }
}

/** A refused request, with the problems the Server located. */
export class DrasiRequestError extends Error {
  readonly issues: DefinitionIssue[];

  constructor(message: string, issues: DefinitionIssue[] = []) {
    super(issues.length > 0
      ? `${message}\n${issues.map((issue) => `${issue.location}: ${issue.message}`).join('\n')}`
      : message);
    this.issues = issues;
  }
}

function failure(res: { status: number; statusText: string; data?: unknown }): DrasiRequestError {
  const body = (res.data ?? {}) as ErrorBody & { error?: string };
  return new DrasiRequestError(body.message ?? body.error ?? `${res.status} ${res.statusText}`, body.issues ?? []);
}

function safeJson(text: unknown): unknown {
  try {
    return typeof text === 'string' ? JSON.parse(text) : text;
  } catch {
    return undefined;
  }
}
