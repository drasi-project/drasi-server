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

//! Common response types shared across API versions.

use serde::Serialize;
use utoipa::ToSchema;

use crate::api::v1::handlers::ComponentRuntimeStatus;

/// Health check response
#[derive(Serialize, ToSchema)]
pub struct HealthResponse {
    /// Health status of the server
    pub status: String,
    /// Current server timestamp
    pub timestamp: chrono::DateTime<chrono::Utc>,
}

/// Response listing a component with its status
#[derive(Serialize, ToSchema)]
pub struct InstanceListItem {
    /// ID of the DrasiLib instance
    pub id: String,
    /// Number of sources in this instance
    pub source_count: usize,
    /// Number of continuous models in this instance, Continuous Queries included
    pub continuous_model_count: usize,
    /// Number of reactions in this instance
    pub reaction_count: usize,
    /// HATEOAS links
    pub links: InstanceLinks,
}

/// Runtime facts read from the live DrasiLib instance, not configuration hints.
#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct InstanceRuntimeInfo {
    pub instance_id: String,
    /// Fixed informational runtime name, not a configurable execution mode.
    #[schema(example = "computationGraph")]
    pub runtime: &'static str,
    pub running: bool,
    /// The accepted configuration revision.
    pub revision: u64,
    /// Whether the running graph has converged on that revision.
    pub converged: bool,
    /// The running state of each component.
    pub components: Vec<ComponentRuntimeStatus>,
    /// Declared state stores, secret stores and identity providers.
    pub resources: Vec<ResourceRuntimeInfo>,
}

/// A declared runtime resource and the role and kind of its factory.
#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ResourceRuntimeInfo {
    pub name: String,
    pub role: String,
    pub kind: String,
}

/// HATEOAS links for an instance
#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct InstanceLinks {
    /// Link to this instance's resources
    #[serde(rename = "self")]
    pub self_link: String,
    /// Link to the instance's graph definition
    pub definition: String,
    /// Link to the instance's configuration changes
    pub changes: String,
    /// Link to the instance's running state
    pub runtime: String,
    /// Link to sources
    pub sources: String,
    /// Link to continuous models, Continuous Queries included
    pub continuous_models: String,
    /// Link to reactions
    pub reactions: String,
    /// Link to bootstrap providers
    pub bootstrap_providers: String,
    /// Link to services
    pub services: String,
}

/// Generic API response wrapper
#[derive(Serialize)]
pub struct ApiResponse<T> {
    /// Whether the request was successful
    pub success: bool,
    /// Response data if successful
    pub data: Option<T>,
    /// Error message if unsuccessful
    pub error: Option<String>,
}

/// Generic API Response schema for OpenAPI documentation
#[derive(Serialize, ToSchema)]
#[schema(as = ApiResponse)]
pub struct ApiResponseSchema {
    /// Whether the request was successful
    pub success: bool,
    /// Response data if successful
    pub data: Option<serde_json::Value>,
    /// Error message if unsuccessful
    pub error: Option<String>,
}

/// Simple status message response
#[derive(Serialize, ToSchema)]
pub struct StatusResponse {
    pub message: String,
}

/// An accepted configuration change: its receipt and the change, as
/// DrasiLib recorded it in the instance's journal.
#[derive(Debug, Clone, Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct AppliedChange {
    /// The receipt of the accepted request.
    #[schema(value_type = Object)]
    pub receipt: drasi_lib::management::AcceptanceReceipt,
    /// The change the request made.
    #[schema(value_type = Object)]
    pub change: drasi_contracts::configuration_change::ConfigurationChange,
    /// Set when the change was accepted but the Server configuration could
    /// not be written back.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub write_back_error: Option<String>,
}

#[derive(Serialize, ToSchema)]
pub struct ApiVersionsResponse {
    /// List of available API versions
    pub versions: Vec<String>,
    /// The current/latest API version
    pub current: String,
}

impl<T> ApiResponse<T> {
    /// Create a successful response with data
    pub fn success(data: T) -> Self {
        Self {
            success: true,
            data: Some(data),
            error: None,
        }
    }

    /// Create an error response
    pub fn error(message: String) -> Self {
        Self {
            success: false,
            data: None,
            error: Some(message),
        }
    }
}
