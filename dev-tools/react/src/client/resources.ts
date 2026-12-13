// Copyright 2026 The Drasi Authors.
// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at http://www.apache.org/licenses/LICENSE-2.0

import type {
  Component, ComponentEntry, ComponentStatus, InputEntry, JsonValue, QueryEntry, ResultRow,
} from './types';
import { DrasiError, asDrasiError, type DrasiErrorDetails } from './errors';

export function isRecord(value: unknown): value is Record<string, unknown> {
  return value !== null && typeof value === 'object' && !Array.isArray(value);
}

function isJsonValue(value: unknown): value is JsonValue {
  return value === null || typeof value === 'string' || typeof value === 'boolean' ||
    (typeof value === 'number' && Number.isFinite(value)) ||
    (Array.isArray(value) && value.every(isJsonValue)) ||
    (isRecord(value) && Object.values(value).every(isJsonValue));
}

function isJsonObject(value: unknown): value is Record<string, JsonValue> {
  return isRecord(value) && Object.values(value).every(isJsonValue);
}

/** The raw row boundary is an object, not an assertion about application fields. */
export function readRows(value: unknown, details: DrasiErrorDetails): ResultRow[] {
  if (!Array.isArray(value) || !value.every(isJsonObject)) {
    throw new DrasiError('INVALID_PAYLOAD', details);
  }
  return value;
}

export function isIdentifier(value: unknown): value is string {
  if (typeof value !== 'string' || !value.trim() || value === '.' || value === '..') return false;
  try {
    encodeURIComponent(value);
    return true;
  } catch {
    return false;
  }
}

/** Validate and serialize without trimming meaningful path or query content. */
export function validateHttpUrl(value: string, details: DrasiErrorDetails): string {
  try {
    const url = new URL(value);
    if (!['http:', 'https:'].includes(url.protocol) || url.username || url.password ||
        url.hash || ['0.0.0.0', '[::]'].includes(url.hostname)) {
      throw new DrasiError('INVALID_CONFIGURATION', details);
    }
    return url.toString();
  } catch {
    throw new DrasiError('INVALID_CONFIGURATION', details);
  }
}

/** Normalize only the base used to append API/UI paths, never a stream endpoint. */
export function normalizeServerUrl(value: string, details: DrasiErrorDetails): string {
  const url = validateHttpUrl(value, details);
  if (new URL(url).search) throw new DrasiError('INVALID_CONFIGURATION', details);
  return url.replace(/\/$/, '');
}

/** Never use convenience routes: every read has the same explicit instance. */
export function instancePath(base: string, instanceId: string, ...segments: string[]): string {
  // URL parsers normalize dot segments even when percent-encoded. Reject them
  // rather than accidentally addressing another instance/convenience route.
  if (!isIdentifier(instanceId) || segments.some(segment => !isIdentifier(segment))) {
    throw new DrasiError('INVALID_CONFIGURATION', { instanceId });
  }
  return `${base}/api/v1/instances/${encodeURIComponent(instanceId)}/${segments.map(encodeURIComponent).join('/')}`;
}

const statuses: readonly ComponentStatus[] = [
  'Starting', 'Running', 'Stopping', 'Stopped', 'Error', 'Reconfiguring', 'Added', 'Removed',
];

/** The kind of the Server's SSE reaction plugin, the one reaction this client reads from. */
export const SSE_REACTION_KIND = 'drasi.network/sse-reaction';

function isOptionalString(value: unknown): boolean {
  return value === undefined || typeof value === 'string';
}

function isInput(value: unknown): value is InputEntry {
  if (isIdentifier(value)) return true;
  return isJsonObject(value) && isIdentifier(value.from) &&
    isOptionalString(value.port) && isOptionalString(value.toPort) && isOptionalString(value.as) &&
    (value.config === undefined || isJsonObject(value.config));
}

/**
 * A component read from `{collection}/{name}`: its `name` and definition
 * entry. The entry must be the one requested, by name or by UUID.
 */
export function readEntry(value: unknown, details: DrasiErrorDetails): ComponentEntry {
  if (!isJsonObject(value) || !isIdentifier(value.name) ||
      (value.name !== details.resourceId && value.id !== details.resourceId) ||
      typeof value.kind !== 'string' || !value.kind ||
      !isOptionalString(value.version) || !isOptionalString(value.id) ||
      !isOptionalString(value.description) ||
      (value.config !== undefined && !isJsonObject(value.config)) ||
      (value.inputs !== undefined && (!Array.isArray(value.inputs) || !value.inputs.every(isInput))) ||
      (value.autoStart !== undefined && typeof value.autoStart !== 'boolean')) {
    throw new DrasiError('INVALID_PAYLOAD', details);
  }
  return value as ComponentEntry;
}

/** A Continuous Query's entry: a continuous model whose `config.query` is its query text. */
export function readQueryEntry(value: unknown, details: DrasiErrorDetails): QueryEntry {
  const entry = readEntry(value, details);
  if (!isRecord(entry.config) || typeof entry.config.query !== 'string') {
    throw new DrasiError('INVALID_PAYLOAD', details);
  }
  return entry as QueryEntry;
}

/** A component's running state from `{collection}/{name}/status`, joined to its entry. */
export function readComponent<T extends ComponentEntry>(
  entry: T,
  value: unknown,
  details: DrasiErrorDetails,
): Component<T> {
  if (!isRecord(value) || value.name !== entry.name || !isOptionalString(value.id) ||
      !isOptionalString(value.errorMessage) ||
      (value.status !== undefined && !statuses.includes(value.status as ComponentStatus))) {
    throw new DrasiError('INVALID_PAYLOAD', details);
  }
  return {
    name: entry.name,
    ...(typeof value.id === 'string' ? { id: value.id } : {}),
    ...(value.status === undefined ? {} : { status: value.status as ComponentStatus }),
    ...(typeof value.errorMessage === 'string' ? { errorMessage: value.errorMessage } : {}),
    entry,
  };
}

/** Whether `entry` reads `producer`: `producer`, one of its ports, or an input from either. */
export function readsFrom(entry: ComponentEntry, producer: string): boolean {
  return (entry.inputs ?? []).some(input => {
    const from = typeof input === 'string' ? input : input.from;
    return from === producer || from.startsWith(`${producer}.`);
  });
}

export function requireRunning(component: Component<ComponentEntry>, details: DrasiErrorDetails): void {
  if (component.status === 'Running') return;
  const code = component.status === undefined || component.status === 'Starting' ||
      component.status === 'Reconfiguring'
    ? 'RESOURCE_STARTING'
    : component.status === 'Stopped' || component.status === 'Added'
      ? 'RESOURCE_STOPPED'
      : 'RESOURCE_UNAVAILABLE';
  throw new DrasiError(code, {
    ...details, ...(component.status === undefined ? {} : { resourceStatus: component.status }),
  });
}

async function readJson(response: Response, details: DrasiErrorDetails): Promise<unknown> {
  try {
    return await response.json();
  } catch (error) {
    throw asDrasiError(error, details, error instanceof SyntaxError ? 'INVALID_PAYLOAD' : 'SERVER_UNAVAILABLE');
  }
}

export async function readResponse(response: Response, details: DrasiErrorDetails): Promise<unknown> {
  const errorDetails = { ...details, status: response.status };
  if (!response.ok) {
    if (response.status === 401) throw new DrasiError('UNAUTHENTICATED', errorDetails);
    if (response.status === 403) throw new DrasiError('FORBIDDEN', errorDetails);
    if (response.status === 404) {
      // Only a structured REST resource error establishes absence. HTML 404s
      // (for example a wrong proxy URL) must never authorize app provisioning.
      const body = await readJson(response, errorDetails);
      const code = isRecord(body) ? body.code : null;
      if (code === 'INSTANCE_NOT_FOUND') {
        throw new DrasiError(code, {
          ...errorDetails, resourceKind: 'instance', resourceId: details.instanceId,
        });
      }
      if ((code === 'CONTINUOUS_MODEL_NOT_FOUND' && details.resourceKind === 'query') ||
          (code === 'REACTION_NOT_FOUND' && details.resourceKind === 'reaction') ||
          (code === 'COMPONENT_NOT_FOUND' &&
            (details.resourceKind === 'query' || details.resourceKind === 'reaction'))) {
        throw new DrasiError(code, errorDetails);
      }
      throw new DrasiError('INVALID_PAYLOAD', errorDetails);
    }
    throw new DrasiError(
      response.status >= 500 || response.status === 408 || response.status === 429
        ? 'SERVER_UNAVAILABLE' : 'INCOMPATIBLE_RESOURCE',
      errorDetails,
    );
  }
  const body = await readJson(response, errorDetails);
  if (!isRecord(body) || body.success !== true || !('data' in body) ||
      (body.error !== undefined && body.error !== null)) {
    throw new DrasiError('INVALID_PAYLOAD', errorDetails);
  }
  return body.data;
}
