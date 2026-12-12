import axios from "axios";
import { instancePath } from "./paths";
import type { InstanceInfo, CreateInstanceRequest, QueryResultRow, RegistryPlugin } from "./types";
import { toApiError, type AppliedChange } from "./definition";

const api = axios.create({
  baseURL: "/api/v1",
  headers: { "Content-Type": "application/json" },
});

// Server wraps responses in { success, data, error } envelope
// eslint-disable-next-line @typescript-eslint/no-explicit-any
function unwrap<T>(response: { data: any }): T {
  const body = response.data;
  if (body && typeof body === "object" && "data" in body) {
    return body.data as T;
  }
  return body as T;
}

async function call<T>(request: Promise<{ data: unknown }>): Promise<T> {
  try {
    return unwrap<T>(await request);
  } catch (error) {
    throw toApiError(error);
  }
}

// Instances
export async function listInstances(): Promise<InstanceInfo[]> {
  return call(api.get("/instances"));
}

/** Creates and starts an instance from its graph definition. */
export async function createInstance(req: CreateInstanceRequest): Promise<void> {
  await call(api.post("/instances", req));
}

/** Merges `sourceInstanceId`'s definition into `targetInstanceId`. */
export async function cloneInstance(
  targetInstanceId: string,
  sourceInstanceId: string,
): Promise<AppliedChange> {
  return call(api.post(instancePath(targetInstanceId, "clone"), { sourceInstanceId }));
}

export async function getQueryResults(
  name: string,
  instanceId: string,
): Promise<QueryResultRow[]> {
  return call(api.get(instancePath(instanceId, "queries", name, "results")));
}

// Plugins

export async function searchRegistry(
  query = "*",
  registry?: string,
): Promise<RegistryPlugin[]> {
  const params = new URLSearchParams({ q: query });
  if (registry) params.set("registry", registry);
  const resp = await api.get(`/plugins/registry/search?${params}`);
  return resp.data as RegistryPlugin[];
}

export async function installPlugin(
  pluginRef: string,
  registry?: string,
): Promise<void> {
  await call(api.post("/plugins/install", { ref: pluginRef, registry }));
}
