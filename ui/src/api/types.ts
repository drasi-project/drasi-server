// Component status types matching the server API
export type ComponentStatus =
  | "Starting"
  | "Running"
  | "Stopping"
  | "Stopped"
  | "Error"
  | "Reconfiguring"
  | "Added"
  | "Removed";

/** The graph role of a component, including queries as continuous models. */
export type ComponentRole =
  | "source"
  | "continuousModel"
  | "reaction"
  | "service"
  | "bootstrapProvider";

/** A lifecycle event; `componentId` is the component's UUID. */
export interface ComponentEvent {
  componentId: string;
  role: ComponentRole;
  kind: string | null;
  status: ComponentStatus;
  timestamp: string;
  message?: string;
}

export interface LogMessage {
  timestamp: string;
  level: "Trace" | "Debug" | "Info" | "Warn" | "Error";
  message: string;
  componentId?: string;
  role?: ComponentRole;
  kind?: string | null;
}

export interface InstanceInfo {
  id: string;
  source_count: number;
  continuous_model_count: number;
  reaction_count: number;
}

/** An `instances` entry of the Server configuration: the instance's graph definition. */
export interface CreateInstanceRequest {
  definition: Record<string, unknown>;
}

// Plugin registry types

export interface RegistryPlugin {
  reference: string;
  fullReference: string;
  version: string;
  filename: string;
  source: "local" | "oci";
}

export interface InstallPluginRequest {
  ref: string;
  registry?: string;
}
