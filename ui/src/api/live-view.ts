import { inputProducer, type ComponentEntry } from "./definition.ts";

/** The reaction kind a live view reads: it serves its inputs' changes and current rows over HTTP. */
export const SSE_REACTION_KIND = "drasi.network/sse-reaction";

/** Where a live view connects: the reaction's event stream and its snapshot of one input. */
export interface LiveViewEndpoint {
  events: string;
  snapshot: string;
  alias: string;
}

/** An SSE reaction that reads a query, and how this page reaches it (or why it cannot). */
export interface LiveView {
  reaction: string;
  endpoint?: LiveViewEndpoint;
  problem?: string;
}

/** The page the Web UI runs in. */
export interface PageLocation {
  origin: string;
  hostname: string;
}

type Defaults = (setting: string) => unknown;

const UNSPECIFIED_ADDRESSES = new Set(["0.0.0.0", "::", "[::]"]);

function isReference(value: unknown): boolean {
  return typeof value === "string" && value.includes("${");
}

/** The name the reaction gives the query's output: an `outputs` alias naming it, else the query's name. */
function aliasOf(config: Record<string, unknown>, query: string): string {
  const outputs = config.outputs;
  if (outputs && typeof outputs === "object") {
    for (const [alias, output] of Object.entries(outputs as Record<string, unknown>)) {
      if (output && typeof output === "object" && (output as { component?: unknown }).component === query) return alias;
    }
  }
  return query;
}

function templated(config: Record<string, unknown>, alias: string): boolean {
  const routes = config.routes as Record<string, unknown> | undefined;
  const last = alias.slice(alias.lastIndexOf(".") + 1);
  return config.defaultTemplate !== undefined || !!routes?.[alias] || !!routes?.[last];
}

/**
 * How this page reaches `reaction`'s stream of `query`. Settings the entry
 * omits take the defaults the kind's schema publishes.
 */
export function liveViewOf(
  reaction: string,
  entry: ComponentEntry,
  query: string,
  page: PageLocation,
  defaults: Defaults,
): LiveView {
  const config = (entry.config ?? {}) as Record<string, unknown>;
  const setting = (key: string) => (key in config ? config[key] : defaults(key));
  const view = (problem: string): LiveView => ({ reaction, problem });
  for (const key of ["host", "port", "ssePath", "corsAllowedOrigins"]) {
    if (isReference(config[key]) || (Array.isArray(config[key]) && (config[key] as unknown[]).some(isReference))) {
      return view(`Its ${key} is a configuration reference, which this page cannot resolve.`);
    }
  }
  if (config.authToken !== undefined) return view("It requires a token, which this page does not have.");
  const alias = aliasOf(config, query);
  if (templated(config, alias)) return view("Its templates reformat the changes, so this page cannot apply them.");
  const host = setting("host");
  const port = setting("port");
  const path = setting("ssePath");
  if (typeof host !== "string" || typeof port !== "number" || typeof path !== "string") {
    return view("Its host, port or ssePath is not set.");
  }
  const hostname = UNSPECIFIED_ADDRESSES.has(host) ? page.hostname : host;
  const protocol = config.tlsCertificatePem !== undefined ? "https" : "http";
  const origin = `${protocol}://${hostname.includes(":") && !hostname.startsWith("[") ? `[${hostname}]` : hostname}:${port}`;
  const allowed = (setting("corsAllowedOrigins") ?? []) as unknown[];
  if (origin !== page.origin && !allowed.includes("*") && !allowed.includes(page.origin)) {
    return view(`Its corsAllowedOrigins does not include this page's origin (${page.origin}).`);
  }
  return {
    reaction,
    endpoint: {
      events: new URL(path, origin).toString(),
      snapshot: new URL(`/snapshot/${encodeURIComponent(alias)}`, origin).toString(),
      alias,
    },
  };
}

/** The SSE reactions of a definition that read `query`. */
export function liveViewsOf(
  reactions: Record<string, ComponentEntry>,
  query: string,
  names: Set<string>,
  page: PageLocation,
  defaults: Defaults,
): LiveView[] {
  return Object.entries(reactions)
    .filter(([, entry]) => entry.kind === SSE_REACTION_KIND &&
      (entry.inputs ?? []).some((input) => inputProducer(input, names).producer === query))
    .map(([name, entry]) => liveViewOf(name, entry, query, page, defaults));
}

/**
 * The entry the "add a live view" action proposes: an SSE reaction that reads
 * `query` and lets this page read it. Its port is left for the user to choose.
 */
export function liveViewEntry(query: string, page: PageLocation): ComponentEntry {
  return {
    kind: SSE_REACTION_KIND,
    description: `Live view of ${query} for the Web UI`,
    inputs: [query],
    config: { corsAllowedOrigins: [page.origin] },
  };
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
 * Follows one input of an SSE reaction: opens its event stream, then loads
 * the snapshot and applies the frames that arrived meanwhile and after it.
 * After a disconnect it loads a fresh snapshot.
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
          throw new Error(`the reaction answered ${response.status} for its snapshot of ${endpoint.alias}`);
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
    handlers.onStatus({ loading: true, streaming: false, error: "The live view's reaction is unreachable; reconnecting." });
  };

  return () => {
    active = false;
    if (retry) clearTimeout(retry);
    source.close();
  };
}
