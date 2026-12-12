import { instancePath } from "./paths.ts";

/**
 * Where a live view connects: the view's event stream and its snapshot,
 * relayed by the Server from its own live-view reaction, and the alias the
 * reaction gives the component's frames.
 */
export interface LiveViewEndpoint {
  events: string;
  snapshot: string;
  alias: string;
}

/**
 * The live view of `component` in instance `instanceId`. The Server's own
 * SSE reaction reads the component while a view is open; the browser reaches
 * it only through the Server's API.
 */
export function liveViewEndpoint(instanceId: string, component: string, base = "/api/v1"): LiveViewEndpoint {
  const path = `${base}${instancePath(instanceId, "live", component)}`;
  return { events: `${path}/events`, snapshot: `${path}/snapshot`, alias: component };
}

export type LiveRow = Record<string, unknown>;

interface Change {
  operation: "ADD" | "REPLACE" | "PATCH" | "DELETE";
  identity: { namespace: string; id: string };
  after?: LiveRow;
  removedProperties?: string[];
}

function isRecord(value: unknown): value is Record<string, unknown> {
  return !!value && typeof value === "object" && !Array.isArray(value);
}

function readChange(value: unknown): Change {
  if (!isRecord(value) || !["ADD", "REPLACE", "PATCH", "DELETE"].includes(String(value.operation)) ||
      !isRecord(value.identity) || typeof value.identity.namespace !== "string" || typeof value.identity.id !== "string" ||
      (value.after !== undefined && !isRecord(value.after)) ||
      (value.removedProperties !== undefined && !Array.isArray(value.removedProperties))) {
    throw new Error("a change is not a graph change");
  }
  return value as unknown as Change;
}

const keyOf = (change: Change) => `${change.identity.namespace.length}:${change.identity.namespace}${change.identity.id}`;

/** Applies one graph change to rows keyed by canonical identity. */
export function applyChange(rows: Map<string, LiveRow>, value: unknown): void {
  const change = readChange(value);
  const key = keyOf(change);
  switch (change.operation) {
    case "ADD":
    case "REPLACE":
      if (!change.after) throw new Error(`${change.operation} has no after image`);
      rows.set(key, change.after);
      break;
    case "PATCH": {
      const base = rows.get(key);
      if (!base) throw new Error("a patch arrived for a row this view does not have");
      const next = { ...base, ...(change.after ?? {}) };
      for (const removed of change.removedProperties ?? []) delete next[removed];
      rows.set(key, next);
      break;
    }
    case "DELETE":
      rows.delete(key);
      break;
  }
}

/** The rows of a snapshot: an array of `ADD` changes. */
export function readSnapshot(value: unknown): Map<string, LiveRow> {
  if (!Array.isArray(value)) throw new Error("the snapshot is not an array of changes");
  const rows = new Map<string, LiveRow>();
  for (const item of value) {
    if (readChange(item).operation !== "ADD") throw new Error("a snapshot change is not an ADD");
    applyChange(rows, item);
  }
  return rows;
}

export interface LiveViewStatus {
  loading: boolean;
  streaming: boolean;
  error: string | null;
}

export interface LiveViewHandlers {
  onRows(rows: LiveRow[]): void;
  onStatus(status: LiveViewStatus): void;
}

/**
 * Follows a live view: opens its event stream, then loads the snapshot and
 * applies the frames that arrived meanwhile and after it. After a
 * disconnect (the Server's reaction is recreated whenever a view of another
 * component opens or closes) it loads a fresh snapshot.
 */
export function subscribeLiveView(
  endpoint: LiveViewEndpoint,
  handlers: LiveViewHandlers,
  fetcher: typeof fetch = (input, init) => fetch(input, init),
): () => void {
  const source = new EventSource(endpoint.events);
  let active = true;
  let generation = 0;
  let rows: Map<string, LiveRow> | null = null;
  let pending: unknown[][] = [];
  let retry: ReturnType<typeof setTimeout> | null = null;

  const publish = () => handlers.onRows([...(rows ?? new Map()).values()]);
  const fail = (error: unknown) => {
    active = false;
    source.close();
    if (retry) clearTimeout(retry);
    handlers.onStatus({ loading: false, streaming: false, error: `Invalid live view: ${error instanceof Error ? error.message : String(error)}` });
  };
  const load = () => {
    const current = ++generation;
    rows = null;
    pending = [];
    handlers.onStatus({ loading: true, streaming: false, error: null });
    fetcher(endpoint.snapshot)
      .then(async (response) => {
        if (!active || current !== generation) return;
        if (response.status === 503 || response.status === 429) {
          retry = setTimeout(load, 1000);
          return;
        }
        if (!response.ok) {
          throw new Error(`the Server answered ${response.status} for the snapshot of ${endpoint.alias}`);
        }
        const snapshot = readSnapshot(await response.json());
        if (!active || current !== generation) return;
        for (const changes of pending) changes.forEach((change) => applyChange(snapshot, change));
        rows = snapshot;
        pending = [];
        publish();
        handlers.onStatus({ loading: false, streaming: true, error: null });
      })
      .catch((error) => {
        if (active && current === generation) fail(error);
      });
  };

  source.onopen = () => {
    if (active) load();
  };
  source.onmessage = (event) => {
    if (!active) return;
    try {
      const frame = JSON.parse(event.data);
      if (!isRecord(frame) || frame.type === "heartbeat") return;
      if (!isRecord(frame.output) || frame.output.alias !== endpoint.alias) return;
      if (!Array.isArray(frame.changes)) throw new Error("a frame has no changes");
      if (rows) {
        frame.changes.forEach((change) => applyChange(rows!, change));
        publish();
      } else {
        pending.push(frame.changes);
      }
    } catch (error) {
      fail(error);
    }
  };
  source.onerror = () => {
    if (!active) return;
    generation++;
    rows = null;
    pending = [];
    handlers.onStatus({ loading: true, streaming: false, error: "The live view is reconnecting." });
  };

  return () => {
    active = false;
    if (retry) clearTimeout(retry);
    source.close();
  };
}
