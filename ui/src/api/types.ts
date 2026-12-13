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

/** The kind of component an event or log message is about. */
export type ComponentType =
  | "source"
  | "continuousModel"
  | "continuousQuery"
  | "reaction"
  | "service"
  | "bootstrapProvider";

/** A lifecycle event; `componentId` is the component's UUID. */
export interface ComponentEvent {
  componentId: string;
  componentType: ComponentType;
  status: ComponentStatus;
  timestamp: string;
  message?: string;
}

export interface LogMessage {
  timestamp: string;
  level: "Trace" | "Debug" | "Info" | "Warn" | "Error";
  message: string;
  componentId?: string;
  componentType?: ComponentType;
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
