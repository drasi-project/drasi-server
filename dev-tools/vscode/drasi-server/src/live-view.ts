/**
 * Where a live view connects: its event stream and its snapshot, which the
 * Server relays from its own live-view reaction, and the alias the reaction
 * gives the query's frames.
 */
export interface LiveViewEndpoint {
  events: string;
  snapshot: string;
  alias: string;
}

function isRecord(value: unknown): value is Record<string, unknown> {
  return !!value && typeof value === 'object' && !Array.isArray(value);
}

/** The live view of `query` in instance `instanceId`, relayed through the Server's API at `apiBase`. */
export function liveViewEndpoint(serverUrl: string, apiBase: string, instanceId: string, query: string): LiveViewEndpoint {
  const path = `${serverUrl.replace(/\/+$/, '')}${apiBase}/instances/${encodeURIComponent(instanceId)}/live/${encodeURIComponent(query)}`;
  return { events: `${path}/events`, snapshot: `${path}/snapshot`, alias: query };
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
