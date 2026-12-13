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

//! API v1 route definitions.
//!
//! This module provides the route builder for API v1 endpoints.
//! All routes are designed to be nested under `/api/v1/`.

use axum::{
    extract::{Extension, Request, State},
    middleware::{self, Next},
    response::{IntoResponse, Response},
    routing::{get, post},
    Router,
};
use std::sync::Arc;

use super::handlers;
use crate::api::version::ApiVersion;
use crate::instance_host::InstanceHost;
use crate::instance_registry::InstanceRegistry;
use crate::persistence::ConfigPersistence;

/// Build the complete v1 API router with dynamic instance routing.
///
/// Uses the `:instanceId` path parameter for instance lookup at request time.
pub fn build_v1_router(
    registry: InstanceRegistry,
    read_only: Arc<bool>,
    config_persistence: Option<Arc<ConfigPersistence>>,
    host: InstanceHost,
) -> Router {
    let instance_routes = Router::new().route(
        "/instances",
        get(handlers::list_instances).post(handlers::create_instance),
    );

    Router::new()
        .merge(instance_routes)
        .nest("/instances/:instanceId", build_dynamic_instance_router())
        .layer(Extension(registry.clone()))
        .layer(Extension(read_only))
        .layer(Extension(config_persistence))
        .layer(Extension(crate::live_view::LiveViews::new(
            host.live_view_token(),
        )))
        .layer(Extension(host))
        .layer(Extension(handlers::ApiPrefix(
            ApiVersion::V1.path_prefix().to_string(),
        )))
        .layer(middleware::from_fn_with_state(
            registry.clone(),
            management_admission,
        ))
}

pub(crate) async fn management_admission(
    State(registry): State<InstanceRegistry>,
    request: Request,
    next: Next,
) -> Response {
    let Some(cleanup) = registry.cleanup_handle() else {
        return next.run(request).await;
    };
    let work = match cleanup.start_management(move || next.run(request)) {
        Ok(work) => work,
        Err(error) => return crate::api::shared::error::ErrorResponse::from(error).into_response(),
    };
    match work.finish().await {
        Ok(response) => response,
        Err(error) => crate::api::shared::error::ErrorResponse::new(
            crate::api::shared::error::error_codes::INTERNAL_ERROR,
            "Accepted management work did not return a response",
        )
        .with_details(crate::api::shared::error::ErrorDetail {
            component_type: None,
            component_id: None,
            technical_details: Some(error.to_string()),
        })
        .into_response(),
    }
}

/// Build routes for dynamic instance resources.
fn build_dynamic_instance_router() -> Router {
    Router::new()
        .route("/runtime", get(handlers::get_instance_runtime))
        .route(
            "/definition",
            get(handlers::get_definition).put(handlers::apply_definition),
        )
        .route("/definition/preview", post(handlers::preview_definition))
        .route("/definition/schema", get(handlers::get_definition_schema))
        .route("/changes", get(handlers::list_configuration_changes))
        .route("/clone", post(handlers::clone_instance))
        .route("/events", get(handlers::stream_all_component_events))
        .route("/live/:name/events", get(handlers::stream_live_view))
        .route(
            "/live/:name/snapshot",
            get(handlers::get_live_view_snapshot),
        )
        // Sources
        .route(
            "/sources",
            get(handlers::list_sources).post(handlers::create_source),
        )
        .route(
            "/sources/:id",
            get(handlers::get_source)
                .put(handlers::replace_source)
                .patch(handlers::update_source)
                .delete(handlers::delete_source),
        )
        .route("/sources/:id/status", get(handlers::get_source_status))
        .route("/sources/:id/start", post(handlers::start_source))
        .route("/sources/:id/stop", post(handlers::stop_source))
        .route("/sources/:id/push", post(handlers::push_source_data))
        .route("/sources/:id/events", get(handlers::get_source_events))
        .route(
            "/sources/:id/events/stream",
            get(handlers::stream_source_events),
        )
        .route("/sources/:id/logs", get(handlers::get_source_logs))
        .route(
            "/sources/:id/logs/stream",
            get(handlers::stream_source_logs),
        )
        // Continuous models, Continuous Queries included
        .route(
            "/continuous-models",
            get(handlers::list_continuous_models).post(handlers::create_continuous_model),
        )
        .route(
            "/continuous-models/:id",
            get(handlers::get_continuous_model)
                .put(handlers::replace_continuous_model)
                .patch(handlers::update_continuous_model)
                .delete(handlers::delete_continuous_model),
        )
        .route(
            "/continuous-models/:id/status",
            get(handlers::get_continuous_model_status),
        )
        .route(
            "/continuous-models/:id/start",
            post(handlers::start_continuous_model),
        )
        .route(
            "/continuous-models/:id/stop",
            post(handlers::stop_continuous_model),
        )
        .route(
            "/continuous-models/:id/events",
            get(handlers::get_continuous_model_events),
        )
        .route(
            "/continuous-models/:id/events/stream",
            get(handlers::stream_continuous_model_events),
        )
        .route(
            "/continuous-models/:id/logs",
            get(handlers::get_continuous_model_logs),
        )
        .route(
            "/continuous-models/:id/logs/stream",
            get(handlers::stream_continuous_model_logs),
        )
        // Reactions
        .route(
            "/reactions",
            get(handlers::list_reactions).post(handlers::create_reaction),
        )
        .route(
            "/reactions/:id",
            get(handlers::get_reaction)
                .put(handlers::replace_reaction)
                .patch(handlers::update_reaction)
                .delete(handlers::delete_reaction),
        )
        .route("/reactions/:id/status", get(handlers::get_reaction_status))
        .route("/reactions/:id/start", post(handlers::start_reaction))
        .route("/reactions/:id/stop", post(handlers::stop_reaction))
        .route("/reactions/:id/events", get(handlers::get_reaction_events))
        .route(
            "/reactions/:id/events/stream",
            get(handlers::stream_reaction_events),
        )
        .route("/reactions/:id/logs", get(handlers::get_reaction_logs))
        .route(
            "/reactions/:id/logs/stream",
            get(handlers::stream_reaction_logs),
        )
        // Bootstrap providers
        .route(
            "/bootstrap-providers",
            get(handlers::list_bootstrap_providers).post(handlers::create_bootstrap_provider),
        )
        .route(
            "/bootstrap-providers/:id",
            get(handlers::get_bootstrap_provider)
                .put(handlers::replace_bootstrap_provider)
                .patch(handlers::update_bootstrap_provider)
                .delete(handlers::delete_bootstrap_provider),
        )
        .route(
            "/bootstrap-providers/:id/status",
            get(handlers::get_bootstrap_provider_status),
        )
        .route(
            "/bootstrap-providers/:id/start",
            post(handlers::start_bootstrap_provider),
        )
        .route(
            "/bootstrap-providers/:id/stop",
            post(handlers::stop_bootstrap_provider),
        )
        .route(
            "/bootstrap-providers/:id/events",
            get(handlers::get_bootstrap_provider_events),
        )
        .route(
            "/bootstrap-providers/:id/events/stream",
            get(handlers::stream_bootstrap_provider_events),
        )
        .route(
            "/bootstrap-providers/:id/logs",
            get(handlers::get_bootstrap_provider_logs),
        )
        .route(
            "/bootstrap-providers/:id/logs/stream",
            get(handlers::stream_bootstrap_provider_logs),
        )
        // Services
        .route(
            "/services",
            get(handlers::list_services).post(handlers::create_service),
        )
        .route(
            "/services/:id",
            get(handlers::get_service)
                .put(handlers::replace_service)
                .patch(handlers::update_service)
                .delete(handlers::delete_service),
        )
        .route("/services/:id/status", get(handlers::get_service_status))
        .route("/services/:id/start", post(handlers::start_service))
        .route("/services/:id/stop", post(handlers::stop_service))
        .route("/services/:id/events", get(handlers::get_service_events))
        .route(
            "/services/:id/events/stream",
            get(handlers::stream_service_events),
        )
        .route("/services/:id/logs", get(handlers::get_service_logs))
        .route(
            "/services/:id/logs/stream",
            get(handlers::stream_service_logs),
        )
}
