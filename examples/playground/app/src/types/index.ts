// Copyright 2025 The Drasi Authors.
//
// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at
//
//     http://www.apache.org/licenses/LICENSE-2.0
//
// Unless required by applicable law or agreed to in writing, software
// distributed under the License is distributed on an "AS IS" BASIS,
// WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
// See the License for the specific language governing permissions and
// limitations under the License.

// Drasi Server Resource Types

export type ComponentStatus =
  | 'Starting' | 'Running' | 'Stopping' | 'Stopped'
  | 'Error' | 'Reconfiguring' | 'Added' | 'Removed';

/** A source as the playground shows it: its definition entry and its status. */
export interface Source {
  id: string;
  kind: string;
  /** The entry's `autoStart`; absent means the instance's default. */
  auto_start?: boolean;
  config: Record<string, any>;
  /** Absent while the instance has not built the source yet. */
  status?: ComponentStatus;
  error_message?: string;
}

/** The settings of a new source entry. */
export interface NewSource {
  id: string;
  kind: string;
  autoStart?: boolean;
  config: Record<string, any>;
}

export interface Join {
  id: string;
  keys: Array<{
    label: string;
    property: string;
  }>;
}

/** A Continuous Query (`drasi.continuous-model/query`) as the playground shows it. */
export interface Query {
  id: string;
  query: string;
  inputs: string[];
  joins?: Join[];
  auto_start?: boolean;
  status?: ComponentStatus;
  error_message?: string;
}

export interface Reaction {
  id: string;
  kind: string;
  inputs: string[];
  auto_start?: boolean;
  config: Record<string, any>;
  status?: ComponentStatus;
  error_message?: string;
}

/**
 * One change to a query's rows. `key` is the row's canonical element identity;
 * an `UPDATE` with `removed` is a patch: `after` holds only the changed
 * properties and `removed` the properties it deletes.
 */
export interface ResultChange {
  type: 'ADD' | 'UPDATE' | 'DELETE';
  key: string;
  data?: Record<string, any>;
  before?: Record<string, any>;
  after?: Record<string, any>;
  removed?: string[];
}

/** A frame of changes to one query's rows, or (`snapshot`) all its current rows. */
export interface QueryResult {
  query_id: string;
  sequence?: number;
  /** The reaction's publication time, in milliseconds. */
  timestamp?: number;
  snapshot?: boolean;
  results: ResultChange[];
}

// UI Form Types

export interface CreateQueryForm {
  id: string;
  query: string;
  inputs: string[];
  joins?: Join[];
  auto_start: boolean;
}

export interface EditDataForm {
  [key: string]: any;
}

// Data Injection Types

export interface DataEvent {
  operation: 'insert' | 'update' | 'delete';
  element: {
    type: 'node';
    id: string;
    labels: string[];
    properties: Record<string, any>;
    before?: Record<string, any>;  // For update/delete operations
    after?: Record<string, any>;   // For insert/update operations
  };
  timestamp?: number;
}

// Component Props Types

export interface DataTableProps {
  sourceId: string;
  typeLabel: string;
  sourceName?: string;
  client: any; // DrasiClient instance
}

export interface QueryResultsProps {
  queryId: string;
}

// Application State Types

export interface ConnectionStatus {
  connected: boolean;
  error?: string;
  reconnecting?: boolean;
}

export interface DrasiClientState {
  initialized: boolean;
  loading: boolean;
  error?: string;
}
