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

//! The sources, queries and reactions of an instance: listing, status,
//! lifecycle, removal, events, logs and query results. Components are added
//! and changed through the instance's definition.

use axum::{
    extract::{Extension, Path, Query},
    response::{
        sse::{Event, Sse},
        Json,
    },
};
use drasi_lib::{ComponentName, DrasiLib};
use futures_util::{stream, Stream, StreamExt};
use serde::Deserialize;
use std::convert::Infallible;
use tokio::sync::broadcast;

use super::{get_instance_or_error, sse_event, sse_event_async, InstancePath, ResourcePath};
use crate::api::models::{ComponentEventDto, LogMessageDto};
use crate::api::shared::error::{error_codes, ErrorDetail, ErrorResponse};
use crate::api::shared::{ApiResponse, StatusResponse};
use crate::instance_registry::InstanceRegistry;

const DEFAULT_OBSERVABILITY_LIMIT: usize = 100;

/// The number of the most recent items to return.
#[derive(Debug, Deserialize, utoipa::IntoParams)]
#[into_params(parameter_in = Query)]
pub struct ObservabilityQuery {
    /// The most recent items to return (default 100).
    pub limit: Option<usize>,
}

fn apply_limit<T>(mut items: Vec<T>, limit: Option<usize>) -> Vec<T> {
    let limit = limit.unwrap_or(DEFAULT_OBSERVABILITY_LIMIT);
    if items.len() > limit {
        items = items.split_off(items.len() - limit);
    }
    items
}

/// The role a component route addresses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    Source,
    Query,
    Reaction,
}

impl Role {
    fn kind(self) -> &'static str {
        match self {
            Self::Source => "source",
            Self::Query => "query",
            Self::Reaction => "reaction",
        }
    }
}

/// Resolves a path segment that names a component, or gives its UUID.
async fn resolve_name(
    core: &DrasiLib,
    role: Role,
    value: &str,
) -> Result<ComponentName, ErrorResponse> {
    if let Ok(id) = drasi_lib::ComponentId::try_new(value) {
        let by_id = match role {
            Role::Source => core.get_source_info_by_id(&id).await.ok().map(|i| i.name),
            Role::Query => core.get_query_info_by_id(&id).await.ok().map(|i| i.name),
            Role::Reaction => core.get_reaction_info_by_id(&id).await.ok().map(|i| i.name),
        };
        if let Some(name) = by_id {
            return Ok(name);
        }
    }
    ComponentName::try_new(value).map_err(|error| {
        ErrorResponse::new(
            error_codes::INVALID_REQUEST,
            format!("Invalid {} name", role.kind()),
        )
        .with_details(ErrorDetail {
            component_type: Some(role.kind().to_string()),
            component_id: Some(value.to_string()),
            technical_details: Some(error.to_string()),
        })
    })
}

async fn start(
    registry: InstanceRegistry,
    path: ResourcePath,
    role: Role,
) -> Result<Json<ApiResponse<StatusResponse>>, ErrorResponse> {
    let core = get_instance_or_error(&registry, &path.instance_id).await?;
    let name = resolve_name(&core, role, &path.id).await?;
    match role {
        Role::Source => core.start_source_by_name(&name).await,
        Role::Query => core.start_query_by_name(&name).await,
        Role::Reaction => core.start_reaction_by_name(&name).await,
    }?;
    Ok(Json(ApiResponse::success(StatusResponse {
        message: format!("{} '{name}' started", role.kind()),
    })))
}

async fn stop(
    registry: InstanceRegistry,
    path: ResourcePath,
    role: Role,
) -> Result<Json<ApiResponse<StatusResponse>>, ErrorResponse> {
    let core = get_instance_or_error(&registry, &path.instance_id).await?;
    let name = resolve_name(&core, role, &path.id).await?;
    match role {
        Role::Source => core.stop_source_by_name(&name).await,
        Role::Query => core.stop_query_by_name(&name).await,
        Role::Reaction => core.stop_reaction_by_name(&name).await,
    }?;
    Ok(Json(ApiResponse::success(StatusResponse {
        message: format!("{} '{name}' stopped", role.kind()),
    })))
}

async fn events(
    registry: InstanceRegistry,
    path: ResourcePath,
    query: ObservabilityQuery,
    role: Role,
) -> Result<Json<ApiResponse<Vec<ComponentEventDto>>>, ErrorResponse> {
    let core = get_instance_or_error(&registry, &path.instance_id).await?;
    let name = resolve_name(&core, role, &path.id).await?;
    let (history, _) = subscribe_events(&core, role, &name).await?;
    let data = apply_limit(
        history.into_iter().map(ComponentEventDto::from).collect(),
        query.limit,
    );
    Ok(Json(ApiResponse::success(data)))
}

type EventSubscription = (
    Vec<drasi_lib::ComponentEvent>,
    broadcast::Receiver<drasi_lib::ComponentEvent>,
);
type LogSubscription = (
    Vec<drasi_lib::LogMessage>,
    broadcast::Receiver<drasi_lib::LogMessage>,
);

async fn subscribe_events(
    core: &DrasiLib,
    role: Role,
    name: &ComponentName,
) -> drasi_lib::Result<EventSubscription> {
    match role {
        Role::Source => core.subscribe_source_events_by_name(name).await,
        Role::Query => core.subscribe_query_events_by_name(name).await,
        Role::Reaction => core.subscribe_reaction_events_by_name(name).await,
    }
}

async fn subscribe_logs(
    core: &DrasiLib,
    role: Role,
    name: &ComponentName,
) -> drasi_lib::Result<LogSubscription> {
    match role {
        Role::Source => core.subscribe_source_logs_by_name(name).await,
        Role::Query => core.subscribe_query_logs_by_name(name).await,
        Role::Reaction => core.subscribe_reaction_logs_by_name(name).await,
    }
}

fn live<T: Clone + Send + 'static, D: serde::Serialize + From<T> + Send + 'static>(
    history: Vec<T>,
    receiver: broadcast::Receiver<T>,
) -> impl Stream<Item = Result<Event, Infallible>> {
    let history = stream::iter(history.into_iter().map(D::from)).filter_map(sse_event_async);
    let live = stream::unfold(receiver, |mut receiver| async move {
        loop {
            match receiver.recv().await {
                Ok(item) => return Some((D::from(item), receiver)),
                Err(broadcast::error::RecvError::Closed) => return None,
                Err(broadcast::error::RecvError::Lagged(_)) => continue,
            }
        }
    })
    .filter_map(sse_event_async);
    history.chain(live)
}

async fn stream_events(
    registry: InstanceRegistry,
    path: ResourcePath,
    role: Role,
) -> Result<Sse<impl Stream<Item = Result<Event, Infallible>>>, ErrorResponse> {
    let core = get_instance_or_error(&registry, &path.instance_id).await?;
    let name = resolve_name(&core, role, &path.id).await?;
    let (history, receiver) = subscribe_events(&core, role, &name).await?;
    Ok(Sse::new(live::<_, ComponentEventDto>(history, receiver)))
}

async fn logs(
    registry: InstanceRegistry,
    path: ResourcePath,
    query: ObservabilityQuery,
    role: Role,
) -> Result<Json<ApiResponse<Vec<LogMessageDto>>>, ErrorResponse> {
    let core = get_instance_or_error(&registry, &path.instance_id).await?;
    let name = resolve_name(&core, role, &path.id).await?;
    let (history, _) = subscribe_logs(&core, role, &name).await?;
    let data = apply_limit(
        history.into_iter().map(LogMessageDto::from).collect(),
        query.limit,
    );
    Ok(Json(ApiResponse::success(data)))
}

async fn stream_logs(
    registry: InstanceRegistry,
    path: ResourcePath,
    role: Role,
) -> Result<Sse<impl Stream<Item = Result<Event, Infallible>>>, ErrorResponse> {
    let core = get_instance_or_error(&registry, &path.instance_id).await?;
    let name = resolve_name(&core, role, &path.id).await?;
    let (history, receiver) = subscribe_logs(&core, role, &name).await?;
    let cleanup = registry.cleanup_handle();
    let stream = live::<_, LogMessageDto>(history, receiver).take_until(async move {
        match cleanup {
            Some(cleanup) => cleanup.admission_closed().await,
            None => std::future::pending::<()>().await,
        }
    });
    Ok(Sse::new(stream))
}

/// Start a source
#[utoipa::path(
    post,
    path = "/api/v1/instances/{instanceId}/sources/{id}/start",
    params(("instanceId" = String, Path, description = "DrasiLib instance ID"), ("id" = String, Path, description = "Source name or UUID")),
    responses((status = 200, description = "Started", body = ApiResponse)),
    tag = "Sources"
)]
pub async fn start_source(
    Extension(registry): Extension<InstanceRegistry>,
    Path(path): Path<ResourcePath>,
) -> Result<Json<ApiResponse<StatusResponse>>, ErrorResponse> {
    start(registry, path, Role::Source).await
}

/// Stop a source
#[utoipa::path(
    post,
    path = "/api/v1/instances/{instanceId}/sources/{id}/stop",
    params(("instanceId" = String, Path, description = "DrasiLib instance ID"), ("id" = String, Path, description = "Source name or UUID")),
    responses((status = 200, description = "Stopped", body = ApiResponse)),
    tag = "Sources"
)]
pub async fn stop_source(
    Extension(registry): Extension<InstanceRegistry>,
    Path(path): Path<ResourcePath>,
) -> Result<Json<ApiResponse<StatusResponse>>, ErrorResponse> {
    stop(registry, path, Role::Source).await
}

/// Get a source's lifecycle events
#[utoipa::path(
    get,
    path = "/api/v1/instances/{instanceId}/sources/{id}/events",
    params(("instanceId" = String, Path, description = "DrasiLib instance ID"), ("id" = String, Path, description = "Source name or UUID"), ObservabilityQuery),
    responses((status = 200, description = "Events", body = ApiResponse)),
    tag = "Sources"
)]
pub async fn get_source_events(
    Extension(registry): Extension<InstanceRegistry>,
    Path(path): Path<ResourcePath>,
    Query(query): Query<ObservabilityQuery>,
) -> Result<Json<ApiResponse<Vec<ComponentEventDto>>>, ErrorResponse> {
    events(registry, path, query, Role::Source).await
}

/// Stream a source's lifecycle events (SSE)
#[utoipa::path(
    get,
    path = "/api/v1/instances/{instanceId}/sources/{id}/events/stream",
    params(("instanceId" = String, Path, description = "DrasiLib instance ID"), ("id" = String, Path, description = "Source name or UUID")),
    responses((status = 200, description = "Event stream")),
    tag = "Sources"
)]
pub async fn stream_source_events(
    Extension(registry): Extension<InstanceRegistry>,
    Path(path): Path<ResourcePath>,
) -> Result<Sse<impl Stream<Item = Result<Event, Infallible>>>, ErrorResponse> {
    stream_events(registry, path, Role::Source).await
}

/// Get a source's logs
#[utoipa::path(
    get,
    path = "/api/v1/instances/{instanceId}/sources/{id}/logs",
    params(("instanceId" = String, Path, description = "DrasiLib instance ID"), ("id" = String, Path, description = "Source name or UUID"), ObservabilityQuery),
    responses((status = 200, description = "Logs", body = ApiResponse)),
    tag = "Sources"
)]
pub async fn get_source_logs(
    Extension(registry): Extension<InstanceRegistry>,
    Path(path): Path<ResourcePath>,
    Query(query): Query<ObservabilityQuery>,
) -> Result<Json<ApiResponse<Vec<LogMessageDto>>>, ErrorResponse> {
    logs(registry, path, query, Role::Source).await
}

/// Stream a source's logs (SSE)
#[utoipa::path(
    get,
    path = "/api/v1/instances/{instanceId}/sources/{id}/logs/stream",
    params(("instanceId" = String, Path, description = "DrasiLib instance ID"), ("id" = String, Path, description = "Source name or UUID")),
    responses((status = 200, description = "Log stream")),
    tag = "Sources"
)]
pub async fn stream_source_logs(
    Extension(registry): Extension<InstanceRegistry>,
    Path(path): Path<ResourcePath>,
) -> Result<Sse<impl Stream<Item = Result<Event, Infallible>>>, ErrorResponse> {
    stream_logs(registry, path, Role::Source).await
}

/// Start a query
#[utoipa::path(
    post,
    path = "/api/v1/instances/{instanceId}/queries/{id}/start",
    params(("instanceId" = String, Path, description = "DrasiLib instance ID"), ("id" = String, Path, description = "Query name or UUID")),
    responses((status = 200, description = "Started", body = ApiResponse)),
    tag = "Queries"
)]
pub async fn start_query(
    Extension(registry): Extension<InstanceRegistry>,
    Path(path): Path<ResourcePath>,
) -> Result<Json<ApiResponse<StatusResponse>>, ErrorResponse> {
    start(registry, path, Role::Query).await
}

/// Stop a query
#[utoipa::path(
    post,
    path = "/api/v1/instances/{instanceId}/queries/{id}/stop",
    params(("instanceId" = String, Path, description = "DrasiLib instance ID"), ("id" = String, Path, description = "Query name or UUID")),
    responses((status = 200, description = "Stopped", body = ApiResponse)),
    tag = "Queries"
)]
pub async fn stop_query(
    Extension(registry): Extension<InstanceRegistry>,
    Path(path): Path<ResourcePath>,
) -> Result<Json<ApiResponse<StatusResponse>>, ErrorResponse> {
    stop(registry, path, Role::Query).await
}

/// Get a query's lifecycle events
#[utoipa::path(
    get,
    path = "/api/v1/instances/{instanceId}/queries/{id}/events",
    params(("instanceId" = String, Path, description = "DrasiLib instance ID"), ("id" = String, Path, description = "Query name or UUID"), ObservabilityQuery),
    responses((status = 200, description = "Events", body = ApiResponse)),
    tag = "Queries"
)]
pub async fn get_query_events(
    Extension(registry): Extension<InstanceRegistry>,
    Path(path): Path<ResourcePath>,
    Query(query): Query<ObservabilityQuery>,
) -> Result<Json<ApiResponse<Vec<ComponentEventDto>>>, ErrorResponse> {
    events(registry, path, query, Role::Query).await
}

/// Stream a query's lifecycle events (SSE)
#[utoipa::path(
    get,
    path = "/api/v1/instances/{instanceId}/queries/{id}/events/stream",
    params(("instanceId" = String, Path, description = "DrasiLib instance ID"), ("id" = String, Path, description = "Query name or UUID")),
    responses((status = 200, description = "Event stream")),
    tag = "Queries"
)]
pub async fn stream_query_events(
    Extension(registry): Extension<InstanceRegistry>,
    Path(path): Path<ResourcePath>,
) -> Result<Sse<impl Stream<Item = Result<Event, Infallible>>>, ErrorResponse> {
    stream_events(registry, path, Role::Query).await
}

/// Get a query's logs
#[utoipa::path(
    get,
    path = "/api/v1/instances/{instanceId}/queries/{id}/logs",
    params(("instanceId" = String, Path, description = "DrasiLib instance ID"), ("id" = String, Path, description = "Query name or UUID"), ObservabilityQuery),
    responses((status = 200, description = "Logs", body = ApiResponse)),
    tag = "Queries"
)]
pub async fn get_query_logs(
    Extension(registry): Extension<InstanceRegistry>,
    Path(path): Path<ResourcePath>,
    Query(query): Query<ObservabilityQuery>,
) -> Result<Json<ApiResponse<Vec<LogMessageDto>>>, ErrorResponse> {
    logs(registry, path, query, Role::Query).await
}

/// Stream a query's logs (SSE)
#[utoipa::path(
    get,
    path = "/api/v1/instances/{instanceId}/queries/{id}/logs/stream",
    params(("instanceId" = String, Path, description = "DrasiLib instance ID"), ("id" = String, Path, description = "Query name or UUID")),
    responses((status = 200, description = "Log stream")),
    tag = "Queries"
)]
pub async fn stream_query_logs(
    Extension(registry): Extension<InstanceRegistry>,
    Path(path): Path<ResourcePath>,
) -> Result<Sse<impl Stream<Item = Result<Event, Infallible>>>, ErrorResponse> {
    stream_logs(registry, path, Role::Query).await
}

/// Start a reaction
#[utoipa::path(
    post,
    path = "/api/v1/instances/{instanceId}/reactions/{id}/start",
    params(("instanceId" = String, Path, description = "DrasiLib instance ID"), ("id" = String, Path, description = "Reaction name or UUID")),
    responses((status = 200, description = "Started", body = ApiResponse)),
    tag = "Reactions"
)]
pub async fn start_reaction(
    Extension(registry): Extension<InstanceRegistry>,
    Path(path): Path<ResourcePath>,
) -> Result<Json<ApiResponse<StatusResponse>>, ErrorResponse> {
    start(registry, path, Role::Reaction).await
}

/// Stop a reaction
#[utoipa::path(
    post,
    path = "/api/v1/instances/{instanceId}/reactions/{id}/stop",
    params(("instanceId" = String, Path, description = "DrasiLib instance ID"), ("id" = String, Path, description = "Reaction name or UUID")),
    responses((status = 200, description = "Stopped", body = ApiResponse)),
    tag = "Reactions"
)]
pub async fn stop_reaction(
    Extension(registry): Extension<InstanceRegistry>,
    Path(path): Path<ResourcePath>,
) -> Result<Json<ApiResponse<StatusResponse>>, ErrorResponse> {
    stop(registry, path, Role::Reaction).await
}

/// Get a reaction's lifecycle events
#[utoipa::path(
    get,
    path = "/api/v1/instances/{instanceId}/reactions/{id}/events",
    params(("instanceId" = String, Path, description = "DrasiLib instance ID"), ("id" = String, Path, description = "Reaction name or UUID"), ObservabilityQuery),
    responses((status = 200, description = "Events", body = ApiResponse)),
    tag = "Reactions"
)]
pub async fn get_reaction_events(
    Extension(registry): Extension<InstanceRegistry>,
    Path(path): Path<ResourcePath>,
    Query(query): Query<ObservabilityQuery>,
) -> Result<Json<ApiResponse<Vec<ComponentEventDto>>>, ErrorResponse> {
    events(registry, path, query, Role::Reaction).await
}

/// Stream a reaction's lifecycle events (SSE)
#[utoipa::path(
    get,
    path = "/api/v1/instances/{instanceId}/reactions/{id}/events/stream",
    params(("instanceId" = String, Path, description = "DrasiLib instance ID"), ("id" = String, Path, description = "Reaction name or UUID")),
    responses((status = 200, description = "Event stream")),
    tag = "Reactions"
)]
pub async fn stream_reaction_events(
    Extension(registry): Extension<InstanceRegistry>,
    Path(path): Path<ResourcePath>,
) -> Result<Sse<impl Stream<Item = Result<Event, Infallible>>>, ErrorResponse> {
    stream_events(registry, path, Role::Reaction).await
}

/// Get a reaction's logs
#[utoipa::path(
    get,
    path = "/api/v1/instances/{instanceId}/reactions/{id}/logs",
    params(("instanceId" = String, Path, description = "DrasiLib instance ID"), ("id" = String, Path, description = "Reaction name or UUID"), ObservabilityQuery),
    responses((status = 200, description = "Logs", body = ApiResponse)),
    tag = "Reactions"
)]
pub async fn get_reaction_logs(
    Extension(registry): Extension<InstanceRegistry>,
    Path(path): Path<ResourcePath>,
    Query(query): Query<ObservabilityQuery>,
) -> Result<Json<ApiResponse<Vec<LogMessageDto>>>, ErrorResponse> {
    logs(registry, path, query, Role::Reaction).await
}

/// Stream a reaction's logs (SSE)
#[utoipa::path(
    get,
    path = "/api/v1/instances/{instanceId}/reactions/{id}/logs/stream",
    params(("instanceId" = String, Path, description = "DrasiLib instance ID"), ("id" = String, Path, description = "Reaction name or UUID")),
    responses((status = 200, description = "Log stream")),
    tag = "Reactions"
)]
pub async fn stream_reaction_logs(
    Extension(registry): Extension<InstanceRegistry>,
    Path(path): Path<ResourcePath>,
) -> Result<Sse<impl Stream<Item = Result<Event, Infallible>>>, ErrorResponse> {
    stream_logs(registry, path, Role::Reaction).await
}

/// Get a query's current results
#[utoipa::path(
    get,
    path = "/api/v1/instances/{instanceId}/queries/{id}/results",
    params(("instanceId" = String, Path, description = "DrasiLib instance ID"), ("id" = String, Path, description = "Query name or UUID")),
    responses((status = 200, description = "Current results", body = ApiResponse)),
    tag = "Queries"
)]
pub async fn get_query_results(
    Extension(registry): Extension<InstanceRegistry>,
    Path(path): Path<ResourcePath>,
) -> Result<Json<ApiResponse<Vec<serde_json::Value>>>, ErrorResponse> {
    let core = get_instance_or_error(&registry, &path.instance_id).await?;
    let name = resolve_name(&core, Role::Query, &path.id).await?;
    Ok(Json(ApiResponse::success(
        core.get_query_results_by_name(&name).await?,
    )))
}

/// Stream a query's results (SSE): a `snapshot` event, then each change
#[utoipa::path(
    get,
    path = "/api/v1/instances/{instanceId}/queries/{id}/attach",
    params(("instanceId" = String, Path, description = "DrasiLib instance ID"), ("id" = String, Path, description = "Query name or UUID")),
    responses((status = 200, description = "Result stream")),
    tag = "Queries"
)]
pub async fn attach_query_stream(
    Extension(registry): Extension<InstanceRegistry>,
    Path(path): Path<ResourcePath>,
) -> Result<Sse<impl Stream<Item = Result<Event, Infallible>>>, ErrorResponse> {
    let core = get_instance_or_error(&registry, &path.instance_id).await?;
    let name = resolve_name(&core, Role::Query, &path.id).await?;
    let subscription = core.subscribe_query_results_by_name(&name).await?;
    let snapshot = Event::default()
        .event("snapshot")
        .json_data(subscription.snapshot.to_vec())
        .map_err(|error| {
            ErrorResponse::new(
                error_codes::INTERNAL_ERROR,
                format!("Failed to serialize query snapshot: {error}"),
            )
        })?;
    let stream = subscription.stream;
    let id = path.id;
    let sse_stream = async_stream::stream! {
        yield Ok(snapshot);
        futures_util::pin_mut!(stream);
        while let Some(result) = stream.next().await {
            let result = match result {
                Ok(result) => result,
                Err(error) => {
                    log::warn!("Query '{id}' attachment ended: {error}");
                    break;
                }
            };
            match sse_event(result.as_ref()) {
                Some(event) => yield event,
                None => break,
            }
        }
    };
    Ok(Sse::new(sse_stream).keep_alive(
        axum::response::sse::KeepAlive::new()
            .interval(std::time::Duration::from_secs(15))
            .text("heartbeat"),
    ))
}

/// Stream every component's lifecycle events (SSE)
#[utoipa::path(
    get,
    path = "/api/v1/instances/{instanceId}/events",
    params(("instanceId" = String, Path, description = "DrasiLib instance ID")),
    responses((status = 200, description = "Event stream")),
    tag = "Instances"
)]
pub async fn stream_all_component_events(
    Extension(registry): Extension<InstanceRegistry>,
    Path(InstancePath { instance_id }): Path<InstancePath>,
) -> Result<Sse<impl Stream<Item = Result<Event, Infallible>>>, ErrorResponse> {
    let core = get_instance_or_error(&registry, &instance_id).await?;
    let receiver = core.subscribe_all_component_events();
    Ok(Sse::new(live::<_, ComponentEventDto>(Vec::new(), receiver)))
}
