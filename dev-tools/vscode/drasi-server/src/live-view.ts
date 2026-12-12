/** The reaction kind a live view reads: it serves its inputs' changes and current rows over HTTP. */
export const SSE_REACTION_KIND = 'drasi.network/sse-reaction';

/** Where a live view connects: the reaction's event stream and its snapshot of one input. */
export interface LiveViewEndpoint {
  events: string;
  snapshot: string;
  alias: string;
}

type Entry = Record<string, unknown>;
type Defaults = (setting: string) => unknown;

const UNSPECIFIED_ADDRESSES = new Set(['0.0.0.0', '::', '[::]']);

function isRecord(value: unknown): value is Record<string, unknown> {
  return !!value && typeof value === 'object' && !Array.isArray(value);
}

function producer(input: unknown): string | undefined {
  if (typeof input === 'string') {return input;}
  return isRecord(input) && typeof input.from === 'string' ? input.from : undefined;
}

/** Whether `entry` is an SSE reaction that reads `query` (directly, or a port of it). */
export function readsQuery(entry: Entry, query: string): boolean {
  return entry.kind === SSE_REACTION_KIND && Array.isArray(entry.inputs) &&
    entry.inputs.some((input) => {
      const from = producer(input);
      return from === query || from?.startsWith(`${query}.`) === true;
    });
}

/**
 * How the extension reaches `entry`'s stream of `query`, or why it cannot.
 * Settings the entry omits take the defaults the kind's schema publishes; an
 * unspecified listener address is reached at the Server's host.
 */
export function liveViewEndpoint(
  entry: Entry,
  query: string,
  serverUrl: string,
  defaults: Defaults,
): LiveViewEndpoint | string {
  const config = isRecord(entry.config) ? entry.config : {};
  const setting = (key: string) => (key in config ? config[key] : defaults(key));
  for (const key of ['host', 'port', 'ssePath']) {
    if (typeof config[key] === 'string' && (config[key] as string).includes('${')) {
      return `its ${key} is a configuration reference, which the extension cannot resolve`;
    }
  }
  if (config.authToken !== undefined) {return 'it requires a token';}
  let alias = query;
  if (isRecord(config.outputs)) {
    for (const [name, output] of Object.entries(config.outputs)) {
      if (isRecord(output) && output.component === query) {alias = name;}
    }
  }
  const routes = isRecord(config.routes) ? config.routes : {};
  if (config.defaultTemplate !== undefined || routes[alias] !== undefined || routes[alias.slice(alias.lastIndexOf('.') + 1)] !== undefined) {
    return 'its templates reformat the changes';
  }
  const host = setting('host');
  const port = setting('port');
  const path = setting('ssePath');
  if (typeof host !== 'string' || typeof port !== 'number' || typeof path !== 'string') {
    return 'its host, port or ssePath is not set';
  }
  const hostname = UNSPECIFIED_ADDRESSES.has(host) ? new URL(serverUrl).hostname : host;
  const protocol = config.tlsCertificatePem !== undefined ? 'https' : 'http';
  const origin = `${protocol}://${hostname.includes(':') && !hostname.startsWith('[') ? `[${hostname}]` : hostname}:${port}`;
  return {
    events: new URL(path, origin).toString(),
    snapshot: new URL(`/snapshot/${encodeURIComponent(alias)}`, origin).toString(),
    alias,
  };
}

export type LiveRow = Record<string, unknown>;

function changeKey(value: unknown): { key: string; change: Record<string, any> } {
  if (!isRecord(value) || !['ADD', 'REPLACE', 'PATCH', 'DELETE'].includes(String(value.operation)) ||
      !isRecord(value.identity) || typeof value.identity.namespace !== 'string' || typeof value.identity.id !== 'string' ||
      (value.after !== undefined && !isRecord(value.after))) {
    throw new Error('A change is not a graph change');
  }
  const { namespace, id } = value.identity;
  return { key: `${namespace.length}:${namespace}${id}`, change: value };
}

/** Applies one graph change to rows keyed by canonical identity. */
export function applyChange(rows: Map<string, LiveRow>, value: unknown): void {
  const { key, change } = changeKey(value);
  switch (change.operation) {
    case 'ADD':
    case 'REPLACE':
      if (!change.after) {throw new Error(`${change.operation} has no after image`);}
      rows.set(key, change.after);
      break;
    case 'PATCH': {
      const base = rows.get(key);
      if (!base) {throw new Error('A patch arrived for a row the view does not have');}
      const next: LiveRow = { ...base, ...(change.after ?? {}) };
      for (const removed of Array.isArray(change.removedProperties) ? change.removedProperties : []) {delete next[removed];}
      rows.set(key, next);
      break;
    }
    case 'DELETE':
      rows.delete(key);
      break;
  }
}

/** The rows of a snapshot: an array of `ADD` changes. */
export function readSnapshot(value: unknown): Map<string, LiveRow> {
  if (!Array.isArray(value)) {throw new Error('The snapshot is not an array of changes');}
  const rows = new Map<string, LiveRow>();
  for (const item of value) {
    if (changeKey(item).change.operation !== 'ADD') {throw new Error('A snapshot change is not an ADD');}
    applyChange(rows, item);
  }
  return rows;
}

/** The changes of a data frame for `alias`; undefined for heartbeats and other inputs' frames. */
export function frameChanges(data: string, alias: string): unknown[] | undefined {
  if (!data.trim()) {return undefined;}
  const frame: unknown = JSON.parse(data);
  if (!isRecord(frame) || frame.type === 'heartbeat') {return undefined;}
  if (!isRecord(frame.output) || frame.output.alias !== alias) {return undefined;}
  if (!Array.isArray(frame.changes)) {throw new Error('A frame has no changes');}
  return frame.changes;
}
