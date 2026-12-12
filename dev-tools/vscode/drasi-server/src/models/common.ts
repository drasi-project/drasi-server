export interface ApiResponse<T> {
  success: boolean;
  data?: T;
  error?: string;
}

/** A refused request: its code, message and, for a definition, each problem at its location. */
export interface ErrorBody {
  code?: string;
  message?: string;
  issues?: { location: string; message: string }[];
}

/** A component: its name, its definition entry and its running state. */
export interface ComponentListItem {
  /** The component's name. */
  id: string;
  status?: ComponentStatus;
  errorMessage?: string;
  entry: Record<string, unknown>;
}

export interface InstanceListItem {
  id: string;
}

/** An `instances` entry of the Server configuration: the instance's graph definition. */
export interface CreateInstanceRequest {
  definition: Record<string, unknown>;
}

/** The configuration change an apply makes or a preview shows, as the journal records it. */
export interface ConfigurationChange {
  revision: number;
  fromRevision: number;
  requestId: string;
  operations: { op: string; record?: Record<string, unknown>; before?: Record<string, unknown> }[];
  [field: string]: unknown;
}

export type ComponentType = 'Source' | 'Query' | 'Reaction';

export type ComponentLogType = ComponentType
  | 'BootstrapProvider' | 'IdentityProvider' | 'Transformer' | 'Service';

export type ComponentStatus =
  | 'Stopped'
  | 'Starting'
  | 'Running'
  | 'Stopping'
  | 'Error'
  | 'Reconfiguring'
  | 'Added'
  | 'Removed';

export type LogLevel = 'Trace' | 'Debug' | 'Info' | 'Warn' | 'Error';

export interface ComponentEvent {
  componentId: string;
  componentType: ComponentType;
  status: ComponentStatus;
  timestamp: string;
  message?: string;
}

export interface LogMessage {
  timestamp: string;
  level: LogLevel;
  message: string;
  componentId: string;
  componentType: ComponentLogType;
}
