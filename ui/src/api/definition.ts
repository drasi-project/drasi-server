import axios from "axios";
import { instancePath } from "./paths.ts";

/** The sections of a graph definition that hold components. */
export type Section = "sources" | "bootstrapProviders" | "transformers" | "reactions" | "services";

export const SECTIONS: Section[] = ["sources", "bootstrapProviders", "transformers", "reactions", "services"];

/** The Server's component collection of each section. */
export const COLLECTION: Record<Section, string> = {
  sources: "sources",
  bootstrapProviders: "bootstrap-providers",
  transformers: "transformers",
  reactions: "reactions",
  services: "services",
};

export const SECTION_NOUN: Record<Section, string> = {
  sources: "source",
  bootstrapProviders: "bootstrap provider",
  transformers: "transformer",
  reactions: "reaction",
  services: "service",
};

/** A producer's name (`name` or `name.port`) or an input with its settings. */
export type InputEntry = string | { from: string; port?: string; toPort?: string; as?: string; [setting: string]: unknown };

/** A component's entry in a graph definition. */
export interface ComponentEntry {
  kind: string;
  version?: string;
  id?: string;
  description?: string;
  config?: Record<string, unknown> | null;
  inputs?: InputEntry[];
  autoStart?: boolean;
  [field: string]: unknown;
}

/** A graph definition in normal form, as the Server exports it. */
export interface GraphDefinition {
  version: number;
  sources?: Record<string, ComponentEntry>;
  bootstrapProviders?: Record<string, ComponentEntry>;
  transformers?: Record<string, ComponentEntry>;
  reactions?: Record<string, ComponentEntry>;
  services?: Record<string, ComponentEntry>;
  [key: string]: unknown;
}

export type RuntimeStatus =
  | "Starting" | "Running" | "Stopping" | "Stopped" | "Error" | "Reconfiguring" | "Added" | "Removed";

export interface RuntimeComponent {
  name: string;
  id?: string;
  role?: string;
  /** Absent while the graph has not built the component yet. */
  status?: RuntimeStatus;
  errorMessage?: string;
}

export interface InstanceRuntime {
  instanceId: string;
  running: boolean;
  revision: number;
  converged: boolean;
  components: RuntimeComponent[];
}

export interface ChangeOperation {
  op: "added" | "updated" | "deleted" | string;
  record?: Record<string, unknown>;
  before?: Record<string, unknown>;
  after?: Record<string, unknown>;
}

/** One recorded configuration change. */
export interface ConfigurationChange {
  revision: number;
  fromRevision: number;
  requestId: string;
  operations: ChangeOperation[];
  [field: string]: unknown;
}

/** A problem of a refused definition or component, at its location in the definition. */
export interface Issue {
  location: string;
  message: string;
  /** The compatibility rule that refuses it (`M1.a` … `R7`), when one does. */
  rule?: string;
}

/** A refused request: the Server's code, message and located problems. */
export class DrasiApiError extends Error {
  readonly code?: string;
  readonly status?: number;
  readonly issues: Issue[];

  constructor(message: string, options: { code?: string; status?: number; issues?: Issue[] } = {}) {
    super(message);
    this.code = options.code;
    this.status = options.status;
    this.issues = options.issues ?? [];
  }
}

/** Converts a failed request into a `DrasiApiError` with the Server's problems. */
export function toApiError(error: unknown): DrasiApiError {
  if (error instanceof DrasiApiError) return error;
  if (axios.isAxiosError(error)) {
    const body = error.response?.data as { code?: string; message?: string; error?: string; issues?: Issue[] } | undefined;
    return new DrasiApiError(body?.message ?? body?.error ?? error.message, {
      code: body?.code,
      status: error.response?.status,
      issues: Array.isArray(body?.issues) ? body!.issues : [],
    });
  }
  return new DrasiApiError(error instanceof Error ? error.message : String(error));
}

const http = axios.create({ baseURL: "/api/v1" });

async function call<T>(request: Promise<{ data: unknown }>): Promise<T> {
  try {
    const { data } = await request;
    if (data && typeof data === "object" && "success" in data) {
      const envelope = data as { success: boolean; data?: T; error?: string };
      if (!envelope.success) throw new DrasiApiError(envelope.error ?? "Operation failed");
      return envelope.data as T;
    }
    return data as T;
  } catch (error) {
    throw toApiError(error);
  }
}

const YAML = { "Content-Type": "application/yaml" };

export function exportDefinition(instanceId: string): Promise<GraphDefinition> {
  return call(http.get(instancePath(instanceId, "definition")));
}

export function exportDefinitionYaml(instanceId: string): Promise<string> {
  return call(http.get(instancePath(instanceId, "definition"), {
    headers: { Accept: "application/yaml" },
    responseType: "text",
    transformResponse: (text) => text,
  }));
}

export type ApplyMode = "merge" | "replace";

/**
 * The one-time directives that name components: `replace` recreates each
 * even if unchanged, `restart` restarts each without reconstruction.
 */
export interface NamedDirectives {
  replace?: string[];
  restart?: string[];
}

/** Each list parameter repeated once per name: `restart=a&restart=b`. */
const REPEATED = { indexes: null } as const;

/** The change applying `definition` (YAML or JSON text) would make. */
export function previewDefinition(
  instanceId: string,
  definition: string,
  mode: ApplyMode,
  directives: NamedDirectives = {},
): Promise<ConfigurationChange> {
  return call(http.post(instancePath(instanceId, "definition", "preview"), definition, {
    params: { mode, ...directives },
    paramsSerializer: REPEATED,
    headers: YAML,
  }));
}

export interface AppliedChange {
  change: ConfigurationChange;
  writeBackError?: string;
}

/**
 * Applies `definition`, refused unless the instance is still at
 * `expectedRevision`. A component the definition omits is deleted with
 * everything it holds; `retire` authorises retiring the recovery state the
 * change removes; `replace` and `restart` name the components to recreate
 * or restart.
 */
export function applyDefinition(
  instanceId: string,
  definition: string,
  options: { mode: ApplyMode; expectedRevision?: number; retire?: boolean } & NamedDirectives,
): Promise<AppliedChange> {
  return call(http.put(instancePath(instanceId, "definition"), definition, {
    params: options,
    paramsSerializer: REPEATED,
    headers: YAML,
  }));
}

export function getDefinitionSchema(instanceId: string): Promise<Record<string, unknown>> {
  return call(http.get(instancePath(instanceId, "definition", "schema")));
}

export function getRuntime(instanceId: string): Promise<InstanceRuntime> {
  return call(http.get(instancePath(instanceId, "runtime")));
}

export function listChanges(instanceId: string, after = 0): Promise<ConfigurationChange[]> {
  return call(http.get(instancePath(instanceId, "changes"), { params: { after } }));
}

/** The names of the instance's transformers that are queries. */
export async function listQueryNames(instanceId: string): Promise<string[]> {
  const queries = await call<{ name: string }[]>(http.get(instancePath(instanceId, "queries")));
  return queries.map((query) => query.name);
}

export interface ComponentChange {
  revision: number;
  change: ConfigurationChange;
  component?: Record<string, unknown>;
  writeBackError?: string;
}

/** Creates a component: its name and definition entry. */
export function createComponent(instanceId: string, section: Section, name: string, entry: ComponentEntry): Promise<ComponentChange> {
  return call(http.post(instancePath(instanceId, COLLECTION[section]), { name, ...entry }));
}

/**
 * Replaces a component's whole entry. `replace` recreates the component even
 * if the entry is unchanged (for example to change the inputs of a component
 * that binds its own inputs); `restart` restarts it without reconstruction.
 */
export function replaceComponent(
  instanceId: string,
  section: Section,
  name: string,
  entry: ComponentEntry,
  options: { expectedRevision?: number; replace?: boolean; restart?: boolean } = {},
): Promise<ComponentChange> {
  return call(http.put(instancePath(instanceId, COLLECTION[section], name), entry, { params: options }));
}

/** Removes a component, erasing everything it holds. */
export function removeComponent(
  instanceId: string,
  section: Section,
  name: string,
  options: { retire?: boolean } = {},
): Promise<ComponentChange> {
  return call(http.delete(instancePath(instanceId, COLLECTION[section], name), { params: options }));
}

/** The collections whose components can be started and stopped. */
export function lifecycleCollection(section: Section, query: boolean): string | undefined {
  if (section === "sources") return "sources";
  if (section === "reactions") return "reactions";
  if (section === "transformers" && query) return "queries";
  return undefined;
}

export function startComponent(instanceId: string, collection: string, name: string): Promise<void> {
  return call(http.post(instancePath(instanceId, collection, name, "start")));
}

export function stopComponent(instanceId: string, collection: string, name: string): Promise<void> {
  return call(http.post(instancePath(instanceId, collection, name, "stop")));
}

/** A capability a kind provides or requires, at a site of its components. */
export interface Claim {
  /** The capability with its grade, for example `persistence` or `outputIdentity(durable)`. */
  capability: string;
  /** What it is asked of: a connected producer and the connection, a bound resource, or the scope. */
  dimension: "connection" | "binding" | "scope";
  site: "component" | "output" | "input" | "anyOutput" | "anyInput" | "slot";
  /** The port or slot of an `output`, `input` or `slot` site. */
  name?: string;
}

/** A kind's four lists: what every instance provides and requires, and what one may. */
export interface KindCapabilities {
  provides: Claim[];
  mayProvide: Claim[];
  requires: Claim[];
  mayRequire: Claim[];
}

/** A kind a plugin provides, with the definition section its entries are written in. */
export interface KindInfo {
  kind: string;
  /** The section, or another part of a definition (`storage`, `secretStores`, ...). */
  section: string;
  displayName?: string;
  description?: string;
  capabilities?: KindCapabilities;
}

/**
 * A kind's requirements in a line, for example `requires: secrets · may
 * require: persistence (slot processing), stableComponentIds`; empty when
 * the kind requires nothing.
 */
export function kindRequirements(capabilities: KindCapabilities | undefined): string {
  const names = (claims: Claim[] | undefined) =>
    [...new Set((claims ?? []).map((claim) =>
      claim.name ? `${claim.capability} (${claim.site} ${claim.name})` : claim.capability))].join(", ");
  return [
    ["requires", names(capabilities?.requires)],
    ["may require", names(capabilities?.mayRequire)],
  ]
    .filter(([, list]) => list)
    .map(([label, list]) => `${label}: ${list}`)
    .join(" · ");
}

/** Every registered kind; `GET /plugins/kinds` groups them by section. */
export async function listKinds(): Promise<KindInfo[]> {
  const body = await call<Record<string, Omit<KindInfo, "section">[]>>(http.get("/plugins/kinds"));
  return Object.entries(body ?? {}).flatMap(([section, kinds]) =>
    Array.isArray(kinds) ? kinds.map((kind) => ({ ...kind, section })) : [],
  );
}

/**
 * The producer an input reads and the port, if it names one. `a.b` is the
 * component `a.b` if there is one, otherwise port `b` of `a`.
 */
export function inputProducer(input: InputEntry, names: Set<string>): { producer: string; port?: string } {
  const from = typeof input === "string" ? input : input.from;
  const port = typeof input === "string" ? undefined : input.port;
  if (names.has(from)) return { producer: from, port };
  const dot = from.lastIndexOf(".");
  if (dot > 0 && names.has(from.slice(0, dot))) return { producer: from.slice(0, dot), port: from.slice(dot + 1) };
  return { producer: from, port };
}

/**
 * The field a problem points at, relative to the component's entry, for a
 * location of the form `<section>.<name>.<field>...`; undefined for a
 * problem that is not about this component.
 */
export function issueField(issue: Issue, section: Section, name: string): string | undefined {
  const prefix = `${section}.${name}`;
  if (issue.location === prefix) return "";
  if (issue.location.startsWith(`${prefix}.`) || issue.location.startsWith(`${prefix}[`)) {
    return issue.location.slice(prefix.length).replace(/^\./, "");
  }
  return undefined;
}

const VERBS: Record<string, string> = { added: "Added", updated: "Changed", deleted: "Removed" };

/**
 * One line per component and connection a change adds, changes or removes,
 * naming components by name. The resources DrasiLib derives for them are
 * counted, not listed.
 */
export function summarizeChange(change: ConfigurationChange, knownNames: Map<string, string> = new Map()): string[] {
  const names = new Map(knownNames);
  for (const operation of change.operations) {
    for (const record of [operation.record, operation.before, operation.after]) {
      if (record?.record === "component" && typeof record.id === "string" && typeof record.name === "string") {
        names.set(record.id, record.name);
      }
    }
  }
  const name = (id: unknown) => (typeof id === "string" ? names.get(id) ?? id : String(id));
  const lines: string[] = [];
  const derived: Record<string, number> = {};
  for (const operation of change.operations) {
    const record = operation.record ?? operation.after ?? operation.before;
    const verb = VERBS[operation.op] ?? operation.op;
    if (record?.record === "component") {
      const role = typeof record.role === "string" ? record.role.toLowerCase() : "component";
      lines.push(`${verb} ${role} ${String(record.name ?? record.id)} (${String(record.kind)})`);
    } else if (record?.record === "connection") {
      const link = `${name(record.producer)}.${String(record.outputPort)} → ${name(record.consumer)}.${String(record.inputPort)}`;
      lines.push(`${operation.op === "added" ? "Connected" : operation.op === "deleted" ? "Disconnected" : "Changed connection"} ${link}`);
    } else {
      derived[verb] = (derived[verb] ?? 0) + 1;
    }
  }
  for (const [verb, count] of Object.entries(derived)) {
    lines.push(`${verb} ${count} derived resource${count === 1 ? "" : "s"}`);
  }
  return lines;
}
