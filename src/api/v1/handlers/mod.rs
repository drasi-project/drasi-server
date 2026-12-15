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

//! API v1 handlers.
//!
//! Each instance's configuration is its graph definition. The definition
//! endpoints export, apply, merge and preview it whole through DrasiLib, and
//! read the instance's journal of configuration changes. The entry endpoints
//! list, create, replace, update and remove one component at a time, in the
//! format of its definition entry. The component endpoints observe and
//! operate the running components.

mod component_handlers;
mod definition_handlers;
mod entry_handlers;
mod live_view_handlers;
mod source_push;

pub use component_handlers::*;
pub use definition_handlers::*;
pub use entry_handlers::*;
pub use live_view_handlers::*;
pub use source_push::*;

use axum::{
    extract::{Extension, Path},
    response::{sse::Event, Json},
};
use serde::{Deserialize, Serialize};
use std::convert::Infallible;
use std::sync::Arc;

use crate::api::shared::error::{error_codes, ErrorDetail, ErrorResponse};
use crate::api::shared::extractor::ConfigBody;
use crate::api::shared::{
    ApiResponse, ApiVersionsResponse, HealthResponse, InstanceLinks, InstanceListItem,
    InstanceRuntimeInfo, StatusResponse,
};
use crate::config::DrasiLibInstanceConfig;
use crate::instance_host::InstanceHost;
use crate::instance_registry::InstanceRegistry;
use crate::persistence::ConfigPersistence;
use drasi_lib::DrasiLib;

/// The URL path prefix of the API version, for links.
#[derive(Debug, Clone)]
pub struct ApiPrefix(pub String);

/// Path parameter for instance-specific routes.
#[derive(Debug, Deserialize)]
pub struct InstancePath {
    #[serde(rename = "instanceId")]
    pub instance_id: String,
}

/// Path parameters for component-specific routes.
#[derive(Debug, Deserialize)]
pub struct ResourcePath {
    #[serde(rename = "instanceId")]
    pub instance_id: String,
    pub id: String,
}

/// The instance `instance_id`, or a not-found error.
pub async fn get_instance_or_error(
    registry: &InstanceRegistry,
    instance_id: &str,
) -> Result<Arc<DrasiLib>, ErrorResponse> {
    registry.get(instance_id).await.ok_or_else(|| {
        ErrorResponse::new(
            error_codes::INSTANCE_NOT_FOUND,
            format!("Instance '{instance_id}' not found"),
        )
    })
}

pub(crate) fn require_writable(read_only: bool, action: &str) -> Result<(), ErrorResponse> {
    if read_only {
        return Err(ErrorResponse::new(
            error_codes::CONFIG_READ_ONLY,
            format!("Server is in read-only mode. Cannot {action}."),
        ));
    }
    Ok(())
}

pub(crate) fn sse_event<T: Serialize>(payload: T) -> Option<Result<Event, Infallible>> {
    match Event::default().json_data(payload) {
        Ok(event) => Some(Ok(event)),
        Err(e) => {
            log::warn!("Failed to serialize SSE payload: {e}");
            None
        }
    }
}

pub(crate) async fn sse_event_async<T: Serialize>(payload: T) -> Option<Result<Event, Infallible>> {
    sse_event(payload)
}

/// Writes the Server configuration back after an accepted change. A failure
/// does not undo the change; it is reported to the caller.
pub(crate) async fn write_back(
    config_persistence: &Option<Arc<ConfigPersistence>>,
) -> Option<String> {
    match config_persistence {
        Some(persistence) => persistence.write_back().await.err(),
        None => None,
    }
}

pub(crate) fn persistence_error(operation: &str, error: String) -> ErrorResponse {
    ErrorResponse::new(
        error_codes::PERSISTENCE_FAILED,
        format!(
            "The {operation} was applied, but the Server configuration could not be written back. \
             Retry the operation or restart the server after fixing the underlying issue."
        ),
    )
    .with_details(ErrorDetail {
        role: None,
        component_id: None,
        technical_details: Some(error),
    })
}

/// List available API versions
#[utoipa::path(
    get,
    path = "/api/versions",
    responses(
        (status = 200, description = "List of available API versions", body = ApiVersionsResponse),
    ),
    tag = "API"
)]
pub async fn list_api_versions() -> Json<ApiVersionsResponse> {
    Json(ApiVersionsResponse {
        versions: vec!["v1".to_string()],
        current: "v1".to_string(),
    })
}

/// Check server health
///
/// `ok` once the hosted instances have started. While they start, the rest
/// of the API already serves (each component's status shows its progress or
/// failure) and this answers 503 with `starting`.
#[utoipa::path(
    get,
    path = "/health",
    responses(
        (status = 200, description = "Server is healthy", body = HealthResponse),
        (status = 503, description = "The hosted instances are still starting", body = HealthResponse),
    ),
    tag = "Health"
)]
pub async fn health_check(
    cleanup: crate::server::ServerCleanupHandle,
) -> (axum::http::StatusCode, Json<HealthResponse>) {
    use crate::server::CleanupPhase;
    let (code, status) = match cleanup.status().phase {
        CleanupPhase::Preparing | CleanupPhase::Prepared => {
            (axum::http::StatusCode::SERVICE_UNAVAILABLE, "starting")
        }
        _ => (axum::http::StatusCode::OK, "ok"),
    };
    (
        code,
        Json(HealthResponse {
            status: status.to_string(),
            timestamp: chrono::Utc::now(),
        }),
    )
}

/// List the DrasiLib instances the Server hosts
#[utoipa::path(
    get,
    path = "/api/v1/instances",
    responses(
        (status = 200, description = "List of DrasiLib instances", body = ApiResponse),
    ),
    tag = "Instances"
)]
pub async fn list_instances(
    Extension(registry): Extension<InstanceRegistry>,
    Extension(api_prefix): Extension<ApiPrefix>,
) -> Json<ApiResponse<Vec<InstanceListItem>>> {
    let instances = registry.list().await;
    let mut data = Vec::with_capacity(instances.len());
    for (id, instance) in instances {
        let source_count = instance.list_sources().await.map(|v| v.len()).unwrap_or(0);
        let continuous_model_count = instance
            .list_continuous_models()
            .await
            .map(|v| v.len())
            .unwrap_or(0);
        let reaction_count = instance
            .list_reactions()
            .await
            .map(|v| v.len())
            .unwrap_or(0);
        let base_path = format!("{}/instances/{id}", api_prefix.0);
        data.push(InstanceListItem {
            id: id.clone(),
            source_count,
            continuous_model_count,
            reaction_count,
            links: InstanceLinks {
                self_link: base_path.clone(),
                definition: format!("{base_path}/definition"),
                changes: format!("{base_path}/changes"),
                runtime: format!("{base_path}/runtime"),
                sources: format!("{base_path}/sources"),
                continuous_models: format!("{base_path}/continuous-models"),
                reactions: format!("{base_path}/reactions"),
                bootstrap_providers: format!("{base_path}/bootstrap-providers"),
                services: format!("{base_path}/services"),
            },
        });
    }
    Json(ApiResponse::success(data))
}

/// Create a DrasiLib instance from its definition
///
/// The body is an instance of the Server configuration's `instances` list:
/// its `definition` (or `definitionFile`), the parameter values of the run,
/// its temporary directory and its configuration store. The instance is
/// seeded from the definition and started.
#[utoipa::path(
    post,
    path = "/api/v1/instances",
    request_body(content = DrasiLibInstanceConfig),
    responses(
        (status = 200, description = "Instance created successfully", body = ApiResponse),
        (status = 400, description = "Invalid instance configuration", body = ErrorResponse),
        (status = 409, description = "Instance already exists"),
    ),
    tag = "Instances"
)]
pub async fn create_instance(
    Extension(registry): Extension<InstanceRegistry>,
    Extension(read_only): Extension<Arc<bool>>,
    Extension(config_persistence): Extension<Option<Arc<ConfigPersistence>>>,
    Extension(host): Extension<InstanceHost>,
    ConfigBody(config): ConfigBody<DrasiLibInstanceConfig>,
) -> Result<Json<ApiResponse<StatusResponse>>, ErrorResponse> {
    require_writable(*read_only, "create instances")?;
    let invalid = |error: anyhow::Error| {
        ErrorResponse::new(
            error_codes::INSTANCE_CREATE_FAILED,
            "Failed to create the instance",
        )
        .with_details(ErrorDetail {
            role: None,
            component_id: None,
            technical_details: Some(format!("{error:#}")),
        })
    };
    if let Some(id) = config.declared_id().map_err(invalid)? {
        if registry.contains(&id).await {
            return Err(ErrorResponse::new(
                error_codes::DUPLICATE_RESOURCE,
                format!("Instance '{id}' already exists"),
            ));
        }
    }
    let core = host
        .build(&config, |builder| registry.bind_builder(builder))
        .await
        .map_err(invalid)?;
    let id = core.config().id.clone();
    let core = Arc::new(core);
    if let Some(cleanup) = registry.cleanup_handle() {
        cleanup.retain_core(core.clone())?;
    }
    if let Err(error) = registry.publish_instance(id.clone(), core.clone()).await {
        let retired = match registry.cleanup_handle() {
            Some(cleanup) => cleanup.retire_core(&core).await,
            None => core.shutdown().await.map_err(Into::into),
        };
        if let Err(shutdown) = retired {
            log::warn!("Failed to shut down unpublished instance '{id}': {shutdown}");
        }
        return Err(ErrorResponse::new(
            error_codes::DUPLICATE_RESOURCE,
            format!("Instance '{id}' could not be published: {error}"),
        ));
    }
    crate::managed_configuration::start_instance(&core)
        .await
        .map_err(invalid)?;
    if let Some(persistence) = &config_persistence {
        persistence.register_instance(id.clone(), config).await;
    }
    if let Some(error) = write_back(&config_persistence).await {
        return Err(persistence_error("instance creation", error));
    }
    Ok(Json(ApiResponse::success(StatusResponse {
        message: format!("Instance '{id}' created"),
    })))
}

/// Inspect the instance's running state
///
/// Whether the instance runs, its configuration revision, and the status of
/// each of its components.
#[utoipa::path(
    get,
    path = "/api/v1/instances/{instanceId}/runtime",
    params(("instanceId" = String, Path, description = "DrasiLib instance ID")),
    responses(
        (status = 200, description = "Live runtime information", body = ApiResponse),
        (status = 404, description = "Instance not found", body = ErrorResponse),
    ),
    tag = "Instances"
)]
pub async fn get_instance_runtime(
    Extension(registry): Extension<InstanceRegistry>,
    Path(InstancePath { instance_id }): Path<InstancePath>,
) -> Result<Json<ApiResponse<InstanceRuntimeInfo>>, ErrorResponse> {
    let core = get_instance_or_error(&registry, &instance_id).await?;
    let management = core.management_status().await?;
    Ok(Json(ApiResponse::success(InstanceRuntimeInfo {
        instance_id,
        runtime: "computationGraph",
        running: core.is_running().await,
        revision: management.revision,
        converged: management.converged(),
        components: runtime_status(&core).await?,
        resources: core
            .desired_configuration()?
            .desired
            .providers
            .into_iter()
            .map(
                |provider| crate::api::shared::responses::ResourceRuntimeInfo {
                    name: provider.name,
                    role: provider.role.as_str().to_string(),
                    kind: provider.kind,
                },
            )
            .collect(),
    })))
}
