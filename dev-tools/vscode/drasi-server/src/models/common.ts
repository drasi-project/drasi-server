export interface ApiResponse<T> {
  success: boolean;
  data?: T;
  error?: string;
}

/** A problem of a refused definition, at its location. */
export interface DefinitionIssue {
  location: string;
  message: string;
  /** The compatibility rule that refuses it (`M1.a` … `R7`), when one does. */
  rule?: string;
}

/** A refused request: its code, message and, for a definition, each problem at its location. */
export interface ErrorBody {
  code?: string;
  message?: string;
  issues?: DefinitionIssue[];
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

export type ComponentType = 'source' | 'continuousModel' | 'continuousQuery' | 'reaction';

export type ComponentLogType = ComponentType
  | 'bootstrapProvider' | 'identityProvider' | 'service';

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
