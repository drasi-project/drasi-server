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
    pub role: String,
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
    /// What the kind's instances provide and require, before any instance
    /// exists.
    pub capabilities: KindCapabilitiesDto,
}

/// A kind's four lists: what every instance provides and requires, and what
/// an instance may provide or require depending on its configuration. A
/// component kind's lists include what their claims imply by the laws of the
/// capability set (for example a component that may keep persistent data may
/// require stable component IDs).
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct KindCapabilitiesDto {
    pub provides: Vec<ClaimDto>,
    pub may_provide: Vec<ClaimDto>,
    pub requires: Vec<ClaimDto>,
    pub may_require: Vec<ClaimDto>,
}

/// One capability, provided or required at a site of a component.
#[derive(Debug, Clone, PartialEq, serde::Serialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ClaimDto {
    /// The capability with its grade, for example `persistence` or
    /// `outputIdentity(durable)`.
    pub capability: String,
    /// What it is asked of: `connection` (a connected producer's output and
    /// the connection), `binding` (the resource bound to a slot) or `scope`
    /// (any provider in the component's scope).
    pub dimension: String,
    /// Where it is claimed: `component`, `output`, `input`, `anyOutput`,
    /// `anyInput` or `slot`.
    pub site: String,
    /// The port or slot of an `output`, `input` or `slot` site.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}

impl ClaimDto {
    fn of(claim: &drasi_contracts::Claim) -> Self {
        use drasi_contracts::{Dimension, Site};
        let (site, name) = match &claim.site {
            Site::Component => ("component", None),
            Site::Output(port) => ("output", Some(port.to_string())),
            Site::Input(port) => ("input", Some(port.to_string())),
            Site::AnyOutput => ("anyOutput", None),
            Site::AnyInput => ("anyInput", None),
            Site::Slot(slot) => ("slot", Some(slot.clone())),
        };
        Self {
            capability: claim.capability.to_string(),
            dimension: match claim.capability.dimension() {
                Dimension::Connection => "connection",
                Dimension::Binding => "binding",
                Dimension::Scope => "scope",
            }
            .into(),
            site: site.into(),
            name,
        }
    }
}

impl From<&drasi_contracts::KindCapabilities> for KindCapabilitiesDto {
    fn from(lists: &drasi_contracts::KindCapabilities) -> Self {
        let claims = |claims: &[drasi_contracts::Claim]| claims.iter().map(ClaimDto::of).collect();
        Self {
            provides: claims(&lists.provides),
            may_provide: claims(&lists.may_provide),
            requires: claims(&lists.requires),
            may_require: claims(&lists.may_require),
        }
    }
}

/// The kinds the registered plugins provide, under the definition section
/// their entries are written in.
#[derive(Default, serde::Serialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct PluginKindsResponse {
    pub sources: Vec<KindDto>,
    pub continuous_models: Vec<KindDto>,
    pub reactions: Vec<KindDto>,
    pub bootstrap_providers: Vec<KindDto>,
    pub services: Vec<KindDto>,
    pub state_stores: Vec<KindDto>,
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
/// section its entries are written in, each with its four lists of
/// capabilities.
pub async fn list_kinds(
    Extension(orchestrator): Extension<Arc<PluginOrchestrator>>,
) -> Result<Json<PluginKindsResponse>, ErrorResponse> {
    use drasi_contracts::Role;
    let registry = orchestrator.registry().read().await;
    let lists_error = |error: anyhow::Error| {
        ErrorResponse::new(
            error_codes::INTERNAL_ERROR,
            "The kinds' capabilities could not be read",
        )
        .with_details(ErrorDetail {
            role: None,
            component_id: None,
            technical_details: Some(format!("{error:#}")),
        })
    };
    let components = registry.factory_registry().map_err(lists_error)?;
    let providers = registry
        .provider_registry()
        .and_then(|providers| providers.definition_registry())
        .map_err(lists_error)?;
    let mut lists: std::collections::BTreeMap<(bool, String), KindCapabilitiesDto> = components
        .kind_capabilities()
        .iter()
        .map(|(identity, lists)| {
            (
                (false, identity.name.to_string()),
                (&lists.with_laws()).into(),
            )
        })
        .collect();
    for descriptor in providers.descriptors() {
        lists.insert(
            (true, descriptor.implementation.name.to_string()),
            (&descriptor.kind_capabilities).into(),
        );
    }
    let mut response = PluginKindsResponse::default();
    for entry in registry.kinds() {
        let provider = matches!(
            entry.role,
            Role::StateStore | Role::SecretStore | Role::IdentityProvider
        );
        let capabilities = lists
            .get(&(provider, entry.kind.clone()))
            .cloned()
            .unwrap_or_default();
        let section = match entry.role {
            Role::Source => &mut response.sources,
            Role::ContinuousModel => &mut response.continuous_models,
            Role::Reaction => &mut response.reactions,
            Role::BootstrapProvider => &mut response.bootstrap_providers,
            Role::Service => &mut response.services,
            Role::StateStore => &mut response.state_stores,
            Role::SecretStore => &mut response.secret_stores,
            Role::IdentityProvider => &mut response.identity_providers,
        };
        section.push(KindDto {
            kind: entry.kind,
            config_version: entry.config_version,
            config_schema_name: entry.config_schema_name,
            display_name: entry.display_name,
            description: entry.description,
            icon: entry.icon,
            capabilities,
        });
    }
    Ok(Json(response))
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
        role: Some("plugin".to_string()),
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
        ("kind" = String, Path, description = "Component factory kind, for example drasi.continuous-model/query")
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
    /// Plugin reference, e.g. "plugin/source-postgres".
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
    /// Short plugin reference, e.g. "plugin/source-postgres".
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
    /// `GET /api/v1/plugins/kinds` over the test plugins.
    async fn kinds() -> serde_json::Value {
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
        serde_json::from_slice(&to_bytes(response.into_body(), usize::MAX).await.unwrap()).unwrap()
    }

    /// Each kind is listed under the definition section its entries are
    /// written in, so a client offers it there.
    #[tokio::test]
    async fn kinds_are_grouped_by_definition_section() {
        let body = kinds().await;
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
        assert_eq!(section("drasi.source/mock"), Some("sources"));
        assert_eq!(
            section("drasi.continuous-model/query"),
            Some("continuousModels")
        );
        assert_eq!(section("drasi.reaction/log"), Some("reactions"));
        assert_eq!(
            section("drasi.bootstrap-provider/mock"),
            Some("bootstrapProviders")
        );
        assert_eq!(section("drasi.state-store/rocksdb"), Some("stateStores"));
        assert_eq!(
            body.as_object()
                .unwrap()
                .keys()
                .map(String::as_str)
                .collect::<Vec<_>>(),
            [
                "bootstrapProviders",
                "continuousModels",
                "identityProviders",
                "reactions",
                "secretStores",
                "services",
                "sources",
                "stateStores",
            ]
        );
        assert!(body["sources"][0].get("role").is_none());
    }

    /// Each kind shows its four lists before any instance exists: a
    /// component kind's with what its claims imply by the laws of the
    /// capability set, a provider kind's as its plugin publishes them; a
    /// kind that claims nothing shows four empty lists.
    #[tokio::test]
    async fn each_kind_shows_its_four_lists() {
        let body = kinds().await;
        let lists = |section: &str, kind: &str| {
            let entry = body[section]
                .as_array()
                .unwrap()
                .iter()
                .find(|entry| entry["kind"] == kind)
                .unwrap_or_else(|| panic!("{kind} is listed under {section}"));
            let list = |name: &str| -> Vec<String> {
                entry["capabilities"][name]
                    .as_array()
                    .unwrap_or_else(|| panic!("{kind} shows {name}"))
                    .iter()
                    .map(|claim| {
                        let site = match claim.get("name").and_then(|name| name.as_str()) {
                            Some(name) => format!("{}:{name}", claim["site"].as_str().unwrap()),
                            None => claim["site"].as_str().unwrap().to_owned(),
                        };
                        format!(
                            "{} {} at {site}",
                            claim["dimension"].as_str().unwrap(),
                            claim["capability"].as_str().unwrap()
                        )
                    })
                    .collect()
            };
            [
                list("provides"),
                list("mayProvide"),
                list("requires"),
                list("mayRequire"),
            ]
        };
        let none: Vec<String> = Vec::new();
        let cases: [(&str, &str, [Vec<&str>; 4]); 4] = [
            (
                "continuousModels",
                "drasi.continuous-model/query",
                [
                    vec!["connection startingState at output:out"],
                    vec![
                        "connection restartableOutput at anyOutput",
                        "connection outputIdentity(volatile) at anyOutput",
                        "connection outputIdentity(durable) at anyOutput",
                        "connection replay at anyOutput",
                        "connection atomicCommit at anyOutput",
                        "binding persistence at component",
                    ],
                    vec![],
                    vec![
                        "connection restartableOutput at anyInput",
                        "binding persistence at slot:processing",
                        "binding indexedState at slot:indexes",
                        "binding indexedState at slot:processing",
                        // Persistent data needs stable component IDs (law).
                        "scope stableComponentIds at component",
                    ],
                ],
            ),
            (
                "sources",
                "drasi.source/http",
                [
                    vec!["connection outputIdentity(volatile) at anyOutput"],
                    vec![
                        "connection restartableOutput at anyOutput",
                        "connection outputIdentity(durable) at anyOutput",
                        "connection replay at anyOutput",
                        "binding persistence at component",
                    ],
                    vec![],
                    vec!["scope stableComponentIds at component"],
                ],
            ),
            (
                "stateStores",
                "drasi.state-store/rocksdb",
                [
                    vec![
                        "binding indexedState at component",
                        "binding keyValueState at component",
                    ],
                    vec!["binding persistence at component"],
                    vec![],
                    vec![
                        "scope stableComponentIds at component",
                        "scope temporaryStorage at component",
                    ],
                ],
            ),
            (
                "sources",
                "drasi.source/mock",
                [vec![], vec![], vec![], vec![]],
            ),
        ];
        for (section, kind, expected) in cases {
            assert_eq!(lists(section, kind), expected, "{kind}");
        }
        assert_eq!(
            lists("reactions", "drasi.reaction/log"),
            [
                none.clone(),
                none.clone(),
                none,
                vec!["binding keyValueState at slot:input_progress".to_owned()]
            ]
        );
    }
}
