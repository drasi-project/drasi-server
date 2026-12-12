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

//! Plugin management API handlers.
//!
//! These handlers implement the `/api/v1/plugins/` endpoints for listing,
//! inspecting, loading, and querying available plugin kinds.

use std::sync::Arc;

use axum::extract::{Extension, Path};
use axum::http::StatusCode;
use axum::response::IntoResponse;
use axum::Json;

use crate::api::shared::error::{error_codes, ErrorDetail, ErrorResponse};
use crate::api::shared::extractor::ConfigBody;
use crate::instance_registry::InstanceRegistry;
use crate::plugin_orchestrator::PluginOrchestrator;

// ---- Plugin API DTO types (for OpenAPI schema generation) ----

/// Response for GET /api/v1/plugins
#[derive(serde::Serialize, utoipa::ToSchema)]
pub struct PluginListResponse {
    pub plugins: Vec<PluginInfoDto>,
}

/// Plugin information DTO for OpenAPI documentation.
#[derive(serde::Serialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct PluginInfoDto {
    pub id: String,
    pub status: String,
    pub plugin_version: String,
    pub sdk_version: String,
    pub file_path: String,
    pub loaded_at: String,
    pub dependent_count: usize,
    pub kinds: Vec<PluginKindDto>,
}

/// A single kind provided by a plugin.
#[derive(serde::Serialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct PluginKindDto {
    pub category: String,
    pub kind: String,
    pub config_version: String,
}

/// A kind the registered plugins provide.
#[derive(serde::Serialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct KindDto {
    pub kind: String,
    pub config_version: String,
    pub config_schema_name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub display_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    /// An icon name, URL or data URI.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
}

/// The kinds the registered plugins provide, under the definition section
/// their entries are written in.
#[derive(Default, serde::Serialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct PluginKindsResponse {
    pub sources: Vec<KindDto>,
    pub transformers: Vec<KindDto>,
    pub reactions: Vec<KindDto>,
    pub bootstrap_providers: Vec<KindDto>,
    pub services: Vec<KindDto>,
    pub storage: Vec<KindDto>,
    pub secret_stores: Vec<KindDto>,
    pub identity_providers: Vec<KindDto>,
}

#[utoipa::path(
    get,
    path = "/api/v1/plugins",
    tag = "Plugins",
    responses(
        (status = 200, description = "Plugin list", body = PluginListResponse)
    )
)]
/// List all loaded plugins with their status, kinds, and metadata.
pub async fn list_plugins(
    Extension(orchestrator): Extension<Arc<PluginOrchestrator>>,
) -> impl IntoResponse {
    let plugins = orchestrator.list_plugins().await;
    (
        StatusCode::OK,
        Json(serde_json::json!({ "plugins": plugins })),
    )
}

#[utoipa::path(
    get,
    path = "/api/v1/plugins/{pluginId}",
    tag = "Plugins",
    params(
        ("pluginId" = String, Path, description = "Plugin identifier")
    ),
    responses(
        (status = 200, description = "Plugin details", body = PluginInfoDto),
        (status = 404, description = "Plugin not found")
    )
)]
/// Get details for a specific loaded plugin.
pub async fn get_plugin(
    Extension(orchestrator): Extension<Arc<PluginOrchestrator>>,
    Path(plugin_id): Path<String>,
) -> impl IntoResponse {
    match orchestrator.get_plugin_info(&plugin_id).await {
        Some(info) => (StatusCode::OK, Json(serde_json::json!(info))),
        None => ErrorResponse::new(
            error_codes::PLUGIN_NOT_FOUND,
            format!("Plugin '{plugin_id}' is not loaded"),
        )
        .into_json_response(),
    }
}

#[utoipa::path(
    get,
    path = "/api/v1/plugins/kinds",
    tag = "Plugins",
    responses(
        (status = 200, description = "Available kinds", body = PluginKindsResponse)
    )
)]
/// List every kind the registered plugins provide, grouped by the definition
/// section its entries are written in.
pub async fn list_kinds(
    Extension(orchestrator): Extension<Arc<PluginOrchestrator>>,
) -> impl IntoResponse {
    use drasi_host_sdk::PluginCategory;
    use drasi_lib::graph::ComponentRole;
    let registry = orchestrator.registry().read().await;
    let roles: std::collections::BTreeMap<String, ComponentRole> = registry
        .plugins()
        .flat_map(|plugin| plugin.factories().iter())
        .map(|factory| {
            let metadata = factory.metadata();
            (metadata.implementation.name.to_string(), metadata.role)
        })
        .collect();
    let mut response = PluginKindsResponse::default();
    for entry in registry.kinds() {
        let section = match entry.category {
            PluginCategory::Component => match roles.get(&entry.kind) {
                Some(ComponentRole::Source) => &mut response.sources,
                Some(ComponentRole::Transformer) => &mut response.transformers,
                Some(ComponentRole::Reaction) => &mut response.reactions,
                Some(ComponentRole::BootstrapProvider) => &mut response.bootstrap_providers,
                Some(ComponentRole::Service) => &mut response.services,
                None => continue,
            },
            PluginCategory::BootstrapProvider => &mut response.bootstrap_providers,
            PluginCategory::Index => &mut response.storage,
            PluginCategory::SecretStore => &mut response.secret_stores,
            PluginCategory::Identity => &mut response.identity_providers,
        };
        section.push(KindDto {
            kind: entry.kind,
            config_version: entry.config_version,
            config_schema_name: entry.config_schema_name,
            display_name: entry.display_name,
            description: entry.description,
            icon: entry.icon,
        });
    }
    (StatusCode::OK, Json(response))
}

#[utoipa::path(
    post,
    path = "/api/v1/plugins/load",
    tag = "Plugins",
    request_body = LoadPluginRequest,
    responses(
        (status = 200, description = "Plugin loaded", body = PluginInfoDto),
        (status = 400, description = "Invalid path"),
        (status = 403, description = "Server is in read-only mode"),
        (status = 404, description = "File not found"),
        (status = 500, description = "Load failed")
    )
)]
/// Load a plugin shared library from the plugins directory by filename.
pub async fn load_plugin(
    Extension(read_only): Extension<Arc<bool>>,
    Extension(orchestrator): Extension<Arc<PluginOrchestrator>>,
    ConfigBody(body): ConfigBody<LoadPluginRequest>,
) -> impl IntoResponse {
    if *read_only {
        return ErrorResponse::new(
            error_codes::CONFIG_READ_ONLY,
            "Server is in read-only mode. Cannot load plugins.",
        )
        .into_json_response();
    }
    let plugins_dir = match orchestrator.plugins_dir() {
        Some(dir) => dir.to_path_buf(),
        None => {
            return ErrorResponse::new(
                error_codes::PLUGIN_NO_DIRECTORY,
                "Server was not started with a plugins directory",
            )
            .into_json_response();
        }
    };

    let path = plugins_dir.join(&body.filename);

    // Security: prevent path traversal — resolve to canonical path and verify containment
    let canonical_dir = match plugins_dir.canonicalize() {
        Ok(d) => d,
        Err(e) => {
            return plugin_operation_error(
                error_codes::INTERNAL_ERROR,
                "Cannot resolve plugins directory",
                e,
            )
            .into_json_response();
        }
    };
    let canonical_path = match path.canonicalize() {
        Ok(p) => p,
        Err(_) => {
            return ErrorResponse::new(
                error_codes::PLUGIN_FILE_NOT_FOUND,
                format!(
                    "Plugin file '{}' not found in plugins directory",
                    body.filename
                ),
            )
            .into_json_response();
        }
    };
    if !canonical_path.starts_with(&canonical_dir) {
        return ErrorResponse::new(
            error_codes::PLUGIN_INVALID_PATH,
            "Filename must refer to a file within the plugins directory",
        )
        .into_json_response();
    }

    match orchestrator.load_plugin_locked(&canonical_path).await {
        Ok(info) => (StatusCode::OK, Json(serde_json::json!(info))),
        Err(e) => plugin_work_error(error_codes::PLUGIN_LOAD_FAILED, "Plugin loading failed", e)
            .into_json_response(),
    }
}

#[utoipa::path(
    post,
    path = "/api/v1/plugins/install",
    tag = "Plugins",
    request_body = InstallPluginRequest,
    responses(
        (status = 201, description = "Plugin installed and loaded", body = PluginInfoDto),
        (status = 403, description = "Server is in read-only mode"),
        (status = 500, description = "Install or load failed")
    )
)]
/// Download and load a plugin from an OCI registry.
pub async fn install_plugin(
    Extension(read_only): Extension<Arc<bool>>,
    Extension(orchestrator): Extension<Arc<PluginOrchestrator>>,
    ConfigBody(body): ConfigBody<InstallPluginRequest>,
) -> impl IntoResponse {
    if *read_only {
        return ErrorResponse::new(
            error_codes::CONFIG_READ_ONLY,
            "Server is in read-only mode. Cannot install plugins.",
        )
        .into_json_response();
    }
    // Atomic install + verify + load via the orchestrator
    match orchestrator
        .install_and_load(&body.plugin_ref, body.registry.as_deref())
        .await
    {
        Ok(info) => (StatusCode::CREATED, Json(serde_json::json!(info))),
        Err(e) => plugin_work_error(
            error_codes::PLUGIN_INSTALL_FAILED,
            "Plugin installation or loading failed",
            e,
        )
        .into_json_response(),
    }
}

fn plugin_operation_error(
    code: &str,
    message: &str,
    error: impl std::fmt::Display,
) -> ErrorResponse {
    log::error!("{message}: {error}");
    ErrorResponse::new(code, message).with_details(ErrorDetail {
        component_type: Some("plugin".to_string()),
        component_id: None,
        technical_details: Some(error.to_string()),
    })
}

fn plugin_work_error(code: &str, message: &str, error: anyhow::Error) -> ErrorResponse {
    if error.chain().any(|cause| {
        cause.is::<crate::server::lifecycle::ServerShuttingDown>()
            || cause.is::<crate::server::lifecycle::RequestAbandoned>()
    }) {
        ErrorResponse::from(error)
    } else {
        plugin_operation_error(code, message, error)
    }
}

#[utoipa::path(
    get,
    path = "/api/v1/plugins/kinds/{kind}/schema",
    tag = "Plugins",
    params(
        ("kind" = String, Path, description = "Component factory kind, for example drasi.query/indexed")
    ),
    responses(
        (status = 200, description = "Config schema of each registered version"),
        (status = 404, description = "Kind not found")
    )
)]
/// Return the JSON Schema of the `config` block of a component kind, for
/// each registered version.
pub async fn get_kind_schema(
    Extension(orchestrator): Extension<Arc<PluginOrchestrator>>,
    Path(kind): Path<String>,
) -> impl IntoResponse {
    let registry = orchestrator.registry().read().await;
    let versions: Vec<_> = registry
        .plugins()
        .flat_map(|plugin| plugin.factories().iter())
        .filter(|factory| factory.metadata().implementation.name.as_ref() == kind)
        .map(|factory| {
            serde_json::json!({
                "implementation": factory.metadata().implementation,
                "configVersion": factory.metadata().configuration_version,
                "schema": factory.configuration_schema(),
            })
        })
        .collect();
    if versions.is_empty() {
        return ErrorResponse::new(
            error_codes::PLUGIN_KIND_NOT_FOUND,
            format!("Kind '{kind}' is not registered"),
        )
        .into_json_response();
    }
    (
        StatusCode::OK,
        Json(serde_json::json!({ "kind": kind, "versions": versions })),
    )
}

/// Request body for POST /api/v1/plugins/load.
#[derive(Debug, serde::Deserialize, utoipa::ToSchema)]
pub struct LoadPluginRequest {
    pub filename: String,
}

/// Request body for POST /api/v1/plugins/install.
#[derive(Debug, serde::Deserialize, utoipa::ToSchema)]
pub struct InstallPluginRequest {
    /// Plugin reference, e.g. "source/postgres".
    #[serde(rename = "ref")]
    pub plugin_ref: String,
    /// OCI registry URL, e.g. "ghcr.io/drasi-project".
    pub registry: Option<String>,
}

/// Query parameters for GET /api/v1/plugins/registry/search.
#[derive(Debug, serde::Deserialize)]
pub struct SearchRegistryParams {
    /// Search query (default: "*" for all available plugins).
    #[serde(default = "default_search_query")]
    pub q: String,
    /// Optional registry override (OCI URL or local directory path).
    pub registry: Option<String>,
}

fn default_search_query() -> String {
    "*".to_string()
}

/// A plugin available in the registry (not yet installed).
#[derive(Debug, serde::Serialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct RegistryPluginDto {
    /// Short plugin reference, e.g. "source/postgres".
    pub reference: String,
    /// Full reference (OCI URL or file:// path).
    pub full_reference: String,
    /// Latest available version.
    pub version: String,
    /// Filename (populated for local sources).
    pub filename: String,
    /// Source kind: "local" or "oci".
    pub source: String,
}

/// Search a plugin registry for available plugins.
///
/// Queries the configured (or overridden) plugin registry and returns
/// a list of available plugins that match the search query.
#[utoipa::path(
    get,
    path = "/api/v1/plugins/registry/search",
    tag = "Plugins",
    params(
        ("q" = Option<String>, Query, description = "Search query (default: * for all)"),
        ("registry" = Option<String>, Query, description = "Registry override (OCI URL or local path)")
    ),
    responses(
        (status = 200, description = "Search results", body = Vec<RegistryPluginDto>),
        (status = 500, description = "Search failed")
    )
)]
pub async fn search_registry(
    Extension(orchestrator): Extension<Arc<PluginOrchestrator>>,
    axum::extract::Query(params): axum::extract::Query<SearchRegistryParams>,
) -> impl IntoResponse {
    let plugin_ops = match orchestrator.ops() {
        Some(ops) => ops,
        None => {
            return ErrorResponse::new(
                error_codes::PLUGIN_NO_DIRECTORY,
                "Server was not started with plugin operations configured",
            )
            .into_json_response();
        }
    };
    match plugin_ops
        .search_registry(&params.q, params.registry.as_deref())
        .await
    {
        Ok(results) => {
            let dtos: Vec<RegistryPluginDto> = results
                .into_iter()
                .map(|r| RegistryPluginDto {
                    reference: r.reference,
                    full_reference: r.full_reference,
                    version: r.version,
                    filename: r.filename,
                    source: r.source,
                })
                .collect();
            (StatusCode::OK, Json(serde_json::json!(dtos)))
        }
        Err(e) => ErrorResponse::new(error_codes::PLUGIN_SEARCH_FAILED, format!("{e}"))
            .into_json_response(),
    }
}

/// Build the plugin API router (without extensions).
///
/// Prefer [`build_plugin_router`] which wires the required extensions in the
/// same place as the routes. Callers using `plugin_routes()` directly must add
/// every extension that any plugin handler extracts, including
/// `Extension<Arc<PluginOrchestrator>>`, `Extension<InstanceRegistry>`, and
/// `Extension<Arc<bool>>` (the read-only flag used by `load_plugin` /
/// `install_plugin`).
pub fn plugin_routes() -> axum::Router {
    // Schema subrouter — needs to be separate to avoid {plugin_id} conflict
    let kinds_router = axum::Router::new()
        .route("/", axum::routing::get(list_kinds))
        .route("/*kind", axum::routing::get(kind_schema_route));

    axum::Router::new()
        .route("/", axum::routing::get(list_plugins))
        .nest("/kinds", kinds_router)
        .route("/load", axum::routing::post(load_plugin))
        .route("/install", axum::routing::post(install_plugin))
        .route("/registry/search", axum::routing::get(search_registry))
        .route("/:plugin_id", axum::routing::get(get_plugin))
}

/// Build the plugin API router with all required extensions layered.
///
/// This is the preferred constructor: it collocates the route definitions
/// with the extensions that the handlers extract so that adding a new
/// extension to a handler is caught here rather than at request time with a
/// `Missing request extension` error.
pub fn build_plugin_router(
    orchestrator: Arc<PluginOrchestrator>,
    instances: InstanceRegistry,
    read_only: Arc<bool>,
) -> axum::Router {
    plugin_routes()
        .layer(Extension(orchestrator))
        .layer(Extension(instances.clone()))
        .layer(Extension(read_only))
        .layer(axum::middleware::from_fn_with_state(
            instances,
            super::routes::management_admission,
        ))
}

/// A kind contains `/`, so the schema route matches the rest of the path
/// and requires it to end in `/schema`.
async fn kind_schema_route(
    orchestrator: Extension<Arc<PluginOrchestrator>>,
    Path(rest): Path<String>,
) -> axum::response::Response {
    match rest.strip_suffix("/schema") {
        Some(kind) => get_kind_schema(orchestrator, Path(kind.to_string()))
            .await
            .into_response(),
        None => StatusCode::NOT_FOUND.into_response(),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use axum::body::{to_bytes, Body};
    use axum::http::Request;
    use axum::Router;
    use drasi_host_sdk::lifecycle::PluginLifecycleManager;
    use tokio::sync::RwLock;
    use tower::ServiceExt;

    use super::build_plugin_router;
    use crate::instance_registry::InstanceRegistry;
    use crate::plugin_orchestrator::PluginOrchestrator;
    /// Each kind is listed under the definition section its entries are
    /// written in, so a client offers it there.
    #[tokio::test]
    async fn kinds_are_grouped_by_definition_section() {
        let plugins = crate::test_support::plugins();
        let lifecycle = Arc::new(PluginLifecycleManager::new(Arc::new(RwLock::new(plugins))));
        let orchestrator = Arc::new(PluginOrchestrator::new(lifecycle));
        let app = Router::new().nest(
            "/api/v1/plugins",
            build_plugin_router(orchestrator, InstanceRegistry::new(), Arc::new(false)),
        );

        let response = app
            .oneshot(
                Request::builder()
                    .uri("/api/v1/plugins/kinds")
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        let body: serde_json::Value =
            serde_json::from_slice(&to_bytes(response.into_body(), usize::MAX).await.unwrap())
                .unwrap();
        let section = |kind: &str| {
            body.as_object()
                .unwrap()
                .iter()
                .find(|(_, kinds)| {
                    kinds
                        .as_array()
                        .unwrap()
                        .iter()
                        .any(|entry| entry["kind"] == kind)
                })
                .map(|(section, _)| section.as_str())
        };
        assert_eq!(section("drasi.standard/mock"), Some("sources"));
        assert_eq!(section("drasi.query/indexed"), Some("transformers"));
        assert_eq!(section("drasi.standard/log"), Some("reactions"));
        assert_eq!(
            section("drasi.standard/mock-bootstrap"),
            Some("bootstrapProviders")
        );
        assert_eq!(section("drasi.rocksdb/indexes"), Some("storage"));
        assert!(body["sources"][0].get("role").is_none());
    }
}
