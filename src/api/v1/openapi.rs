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

//! OpenAPI documentation for API v1.
//!
//! This module defines the OpenAPI specification for the v1 API.
//! The spec is available at `/api/v1/openapi.json` and the Swagger UI
//! is served at `/api/v1/docs/`.

use utoipa::OpenApi;

use crate::api::models::{
    ComponentEventDto, ComponentRoleDto, ComponentStatusDto, LogLevelDto, LogMessageDto,
};
use crate::api::shared::{
    ApiResponseSchema, ApiVersionsResponse, AppliedChange, ErrorDetail, ErrorResponse,
    HealthResponse, InstanceLinks, InstanceListItem, InstanceRuntimeInfo, ResourceRuntimeInfo,
    StatusResponse,
};
use crate::config::{DrasiLibInstanceConfig, DrasiServerConfig};

#[derive(OpenApi)]
#[openapi(
    paths(
        super::handlers::list_api_versions,
        super::handlers::health_check,
        super::handlers::list_instances,
        super::handlers::create_instance,
        super::handlers::get_instance_runtime,
        super::handlers::get_definition,
        super::handlers::apply_definition,
        super::handlers::preview_definition,
        super::handlers::get_definition_schema,
        super::handlers::list_configuration_changes,
        super::handlers::clone_instance,
        super::handlers::stream_all_component_events,
        super::handlers::list_sources,
        super::handlers::create_source,
        super::handlers::get_source,
        super::handlers::replace_source,
        super::handlers::update_source,
        super::handlers::delete_source,
        super::handlers::get_source_status,
        super::handlers::start_source,
        super::handlers::stop_source,
        super::handlers::push_source_data,
        super::handlers::get_source_events,
        super::handlers::stream_source_events,
        super::handlers::get_source_logs,
        super::handlers::stream_source_logs,
        super::handlers::list_continuous_models,
        super::handlers::create_continuous_model,
        super::handlers::get_continuous_model,
        super::handlers::replace_continuous_model,
        super::handlers::update_continuous_model,
        super::handlers::delete_continuous_model,
        super::handlers::get_continuous_model_status,
        super::handlers::start_continuous_model,
        super::handlers::stop_continuous_model,
        super::handlers::get_continuous_model_events,
        super::handlers::stream_continuous_model_events,
        super::handlers::get_continuous_model_logs,
        super::handlers::stream_continuous_model_logs,
        super::handlers::list_reactions,
        super::handlers::create_reaction,
        super::handlers::get_reaction,
        super::handlers::replace_reaction,
        super::handlers::update_reaction,
        super::handlers::delete_reaction,
        super::handlers::get_reaction_status,
        super::handlers::start_reaction,
        super::handlers::stop_reaction,
        super::handlers::get_reaction_events,
        super::handlers::stream_reaction_events,
        super::handlers::get_reaction_logs,
        super::handlers::stream_reaction_logs,
        super::handlers::stream_live_view,
        super::handlers::get_live_view_snapshot,
        super::handlers::list_bootstrap_providers,
        super::handlers::create_bootstrap_provider,
        super::handlers::get_bootstrap_provider,
        super::handlers::replace_bootstrap_provider,
        super::handlers::update_bootstrap_provider,
        super::handlers::delete_bootstrap_provider,
        super::handlers::get_bootstrap_provider_status,
        super::handlers::start_bootstrap_provider,
        super::handlers::stop_bootstrap_provider,
        super::handlers::get_bootstrap_provider_events,
        super::handlers::stream_bootstrap_provider_events,
        super::handlers::get_bootstrap_provider_logs,
        super::handlers::stream_bootstrap_provider_logs,
        super::handlers::list_services,
        super::handlers::create_service,
        super::handlers::get_service,
        super::handlers::replace_service,
        super::handlers::update_service,
        super::handlers::delete_service,
        super::handlers::get_service_status,
        super::handlers::start_service,
        super::handlers::stop_service,
        super::handlers::get_service_events,
        super::handlers::stream_service_events,
        super::handlers::get_service_logs,
        super::handlers::stream_service_logs,
        // Plugin management
        super::plugin_handlers::list_plugins,
        super::plugin_handlers::get_plugin,
        super::plugin_handlers::load_plugin,
        super::plugin_handlers::install_plugin,
        super::plugin_handlers::list_kinds,
        super::plugin_handlers::get_kind_schema,
        // Telemetry inspection (mounted only when enabled)
        super::telemetry_handlers::get_telemetry,
        super::telemetry_handlers::get_telemetry_metrics,
    ),
    components(
        schemas(
            HealthResponse,
            ApiResponseSchema,
            StatusResponse,
            AppliedChange,
            InstanceListItem,
            InstanceRuntimeInfo,
            ResourceRuntimeInfo,
            InstanceLinks,
            super::handlers::CloneInstanceRequest,
            super::handlers::ApplyModeParam,
            super::handlers::ComponentChange,
            super::handlers::ComponentRuntimeStatus,
            crate::api::shared::IssueDto,
            ApiVersionsResponse,
            ErrorResponse,
            ErrorDetail,
            ComponentRoleDto,
            ComponentStatusDto,
            LogLevelDto,
            ComponentEventDto,
            LogMessageDto,
            DrasiServerConfig,
            DrasiLibInstanceConfig,
            crate::config::telemetry::TelemetryConfig,
            crate::config::telemetry::InspectionConfig,
            crate::config::telemetry::TelemetryFilters,
            crate::config::telemetry::TracingConfig,
            crate::config::telemetry::TelemetryMetricsConfig,
            crate::config::telemetry::PrometheusConfig,
            crate::config::telemetry::OtlpMetricsConfig,
            crate::managed_configuration::ConfigurationStoreConfig,
            crate::config::PluginDependency,
            crate::config::TrustedIdentity,
            crate::telemetry::MetricsConfig,
            // Plugin DTOs
            super::plugin_handlers::PluginListResponse,
            super::plugin_handlers::PluginInfoDto,
            super::plugin_handlers::PluginKindDto,
            super::plugin_handlers::PluginKindsResponse,
            super::plugin_handlers::KindDto,
            super::plugin_handlers::KindCapabilitiesDto,
            super::plugin_handlers::ClaimDto,
            super::plugin_handlers::LoadPluginRequest,
            super::plugin_handlers::InstallPluginRequest,
            // Telemetry inspection DTOs
            super::telemetry_handlers::TelemetryInspectionResponse,
            super::telemetry_handlers::TracingInspection,
            super::telemetry_handlers::MetricsInspection,
            super::telemetry_handlers::LogsInspection,
            super::telemetry_handlers::InspectionProfile,
            super::telemetry_handlers::InspectionMetricsBackend,
        )
    ),
    tags(
        (name = "API", description = "API version information"),
        (name = "Health", description = "Health check endpoints"),
        (name = "Instances", description = "DrasiLib instance management"),
        (name = "Definition", description = "An instance's graph definition: export, apply, merge, preview and its configuration changes"),
        (name = "Sources", description = "Sources: their definition entries, status, lifecycle, observability and pushed data"),
        (name = "Continuous models", description = "Continuous models, Continuous Queries included: their definition entries, status, lifecycle and observability"),
        (name = "Reactions", description = "Reactions: their definition entries, status, lifecycle and observability"),
        (name = "Bootstrap providers", description = "Bootstrap providers: their definition entries, status and observability"),
        (name = "Services", description = "Services: their definition entries, status and observability"),
        (name = "Live views", description = "Live views of components, relayed from the Server's own SSE reaction"),
        (name = "Plugins", description = "Plugin management — load, install, and inspect plugins"),
        (name = "Telemetry", description = "Read-only telemetry inspection; routes exist only when telemetry.inspection.enabled is true"),
    ),
    info(
        title = "Drasi Server API",
        version = "1.0.0",
        description = "Drasi Server REST API v1.\n\nDrasi Server hosts DrasiLib instances. Each instance is described by one graph definition: its sources, bootstrap providers, continuous models (Continuous Queries included), reactions, services, stores and settings.\n\n## One component at a time\n\nEach component type has a collection: `sources`, `continuous-models`, `reactions`, `bootstrap-providers` and `services`. `GET` lists or reads components, `POST` creates one, `PUT` replaces one, `PATCH` updates one with a JSON merge patch and `DELETE` removes one. A component's body is its definition entry with its `name`: the keys it has under its section of a definition. Every edit is a configuration change: it takes `requestId` and `expectedRevision`, and returns the new revision and the change. A create, replace or update also takes the one-time directives `replace=true` (recreate the component even if unchanged) and `restart=true` (restart it without reconstruction). A removal deletes the component with everything it holds. Every collection also has `start`, `stop`, `events`, `events/stream`, `logs` and `logs/stream` for each component; DrasiLib starts and stops sources, continuous models and reactions, and refuses a start or stop of a bootstrap provider or service (`OPERATION_NOT_SUPPORTED`).\n\n## The whole definition\n\n- `GET /api/v1/instances/{instanceId}/definition` exports the instance's current definition.\n- `PUT /api/v1/instances/{instanceId}/definition` applies a definition as the whole desired state (`mode=replace`) or merges it (`mode=merge`), with the one-time directives `retire`, `replace` and `restart` (the last two repeated once per component name).\n- `POST /api/v1/instances/{instanceId}/definition/preview` shows the change an apply would make.\n- `GET /api/v1/instances/{instanceId}/changes?after=N` reads the recorded configuration changes.\n\nA refused definition or component returns `issues`, each problem at its location in the definition.",
        contact(
            name = "Drasi Project",
            url = "https://github.com/drasi-project/drasi-server"
        ),
        license(
            name = "Apache-2.0",
            url = "https://www.apache.org/licenses/LICENSE-2.0"
        )
    )
)]
pub struct ApiDocV1;

#[cfg(test)]
mod tests {
    use utoipa::OpenApi;

    fn references<'a>(value: &'a serde_json::Value, found: &mut Vec<&'a str>) {
        match value {
            serde_json::Value::Object(object) => {
                for (key, value) in object {
                    match (key.as_str(), value) {
                        ("$ref", serde_json::Value::String(reference)) => found.push(reference),
                        _ => references(value, found),
                    }
                }
            }
            serde_json::Value::Array(values) => {
                values.iter().for_each(|value| references(value, found))
            }
            _ => {}
        }
    }

    /// Clients and editors build their schemas from this document (the
    /// Server configuration file's included), so every reference in it must
    /// name a schema it has.
    #[test]
    fn every_reference_names_a_schema_the_document_has() {
        let document = serde_json::to_value(super::ApiDocV1::openapi()).unwrap();
        let schemas = &document["components"]["schemas"];
        let mut found = Vec::new();
        references(&document, &mut found);
        assert!(found.contains(&"#/components/schemas/ConfigurationStoreConfig"));
        let mut dangling: Vec<&str> = found
            .into_iter()
            .filter(|reference| {
                reference
                    .strip_prefix("#/components/schemas/")
                    .is_none_or(|name| !schemas[name].is_object())
            })
            .collect();
        dangling.sort_unstable();
        dangling.dedup();
        assert!(dangling.is_empty(), "dangling references: {dangling:?}");
    }
}
