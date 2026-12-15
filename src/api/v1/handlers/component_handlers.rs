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

//! The lifecycle, events and logs of an instance's components, for every
//! collection: sources, continuous models, reactions, bootstrap providers
//! and services. Components are added and changed through the instance's
//! definition (`entry_handlers`).

use axum::{
    extract::{Extension, Path, Query},
    response::{
        sse::{Event, Sse},
        Json,
    },
};
use drasi_lib::definition::{ExportOptions, RoleSection};
use drasi_lib::observability::ComponentLogKey;
use drasi_lib::{ComponentEvent, ComponentId, ComponentName, ComponentRole, DrasiLib};
use futures_util::{stream, Stream, StreamExt};
use serde::Deserialize;
use std::convert::Infallible;
use tokio::sync::broadcast;

use super::{get_instance_or_error, sse_event_async, InstancePath, ResourcePath};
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

/// The component collection a lifecycle or observability route addresses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Role {
    Source,
    /// Every continuous model, Continuous Queries included.
    ContinuousModel,
    Reaction,
    BootstrapProvider,
    Service,
}

impl Role {
    fn noun(self) -> &'static str {
        match self {
            Self::Source => "source",
            Self::ContinuousModel => "continuous model",
            Self::Reaction => "reaction",
            Self::BootstrapProvider => "bootstrap provider",
            Self::Service => "service",
        }
    }

    /// The role string DrasiLib uses for the collection.
    fn role(self) -> &'static str {
        match self {
            Self::Source => "source",
            Self::ContinuousModel => "continuousModel",
            Self::Reaction => "reaction",
            Self::BootstrapProvider => "bootstrapProvider",
            Self::Service => "service",
        }
    }

    /// The role of a component of a collection DrasiLib has no operations of
    /// its own for (bootstrap providers and services).
    fn defined_role(self) -> Option<ComponentRole> {
        match self {
            Self::BootstrapProvider => Some(ComponentRole::BootstrapProvider),
            Self::Service => Some(ComponentRole::Service),
            Self::Source | Self::ContinuousModel | Self::Reaction => None,
        }
    }
}

/// A component of the instance's definition, found by its name or UUID.
struct DefinedComponent {
    id: ComponentId,
    name: ComponentName,
    role: ComponentRole,
}

/// The bootstrap provider or service `value` (a name or a UUID) of the
/// instance's definition. DrasiLib's graph inspection reports neither, so
/// its identity is read from the definition with its IDs.
async fn defined_component(
    core: &DrasiLib,
    role: Role,
    component_role: ComponentRole,
    value: &str,
) -> Result<DefinedComponent, ErrorResponse> {
    let section = match role {
        Role::BootstrapProvider => RoleSection::BootstrapProviders,
        _ => RoleSection::Services,
    };
    let definition = core.export_definition(ExportOptions::exact()).await?;
    definition
        .section(section)
        .iter()
        .find(|(name, entry)| {
            name.as_str() == value || entry.id.as_ref().is_some_and(|id| id.to_string() == value)
        })
        .and_then(|(name, entry)| {
            Some(DefinedComponent {
                id: entry.id.clone()?,
                name: ComponentName::try_new(name.as_str()).ok()?,
                role: component_role,
            })
        })
        .ok_or_else(|| {
            ErrorResponse::new(
                error_codes::COMPONENT_NOT_FOUND,
                format!("{} '{value}' not found", role.noun()),
            )
        })
}

/// Resolves a path segment that names a component, or gives its UUID.
async fn resolve_name(
    core: &DrasiLib,
    role: Role,
    value: &str,
) -> Result<ComponentName, ErrorResponse> {
    if let Some(component_role) = role.defined_role() {
        return Ok(defined_component(core, role, component_role, value)
            .await?
            .name);
    }
    if let Ok(id) = ComponentId::try_new(value) {
        let by_id = match role {
            Role::Source => core.get_source_info_by_id(&id).await.ok().map(|i| i.name),
            Role::ContinuousModel => core
                .get_continuous_model_info_by_id(&id)
                .await
                .ok()
                .map(|i| i.name),
            Role::Reaction => core.get_reaction_info_by_id(&id).await.ok().map(|i| i.name),
            Role::BootstrapProvider | Role::Service => None,
        };
        if let Some(name) = by_id {
            return Ok(name);
        }
    }
    ComponentName::try_new(value).map_err(|error| {
        ErrorResponse::new(
            error_codes::INVALID_REQUEST,
            format!("Invalid {} name", role.noun()),
        )
        .with_details(ErrorDetail {
            role: Some(role.role().to_string()),
            component_id: Some(value.to_string()),
            technical_details: Some(error.to_string()),
        })
    })
}

/// DrasiLib starts and stops sources, continuous models and reactions; a
/// bootstrap provider or a service has no lifecycle operation of its own.
fn lifecycle_unsupported(role: Role, name: &ComponentName, operation: &str) -> ErrorResponse {
    ErrorResponse::new(
        error_codes::OPERATION_NOT_SUPPORTED,
        format!(
            "DrasiLib cannot {operation} {} '{name}' on its own; it runs while the instance runs",
            role.noun()
        ),
    )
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
        Role::ContinuousModel => core.start_continuous_model_by_name(&name).await,
        Role::Reaction => core.start_reaction_by_name(&name).await,
        Role::BootstrapProvider | Role::Service => {
            return Err(lifecycle_unsupported(role, &name, "start"))
        }
    }?;
    Ok(Json(ApiResponse::success(StatusResponse {
        message: format!("{} '{name}' started", role.noun()),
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
        Role::ContinuousModel => core.stop_continuous_model_by_name(&name).await,
        Role::Reaction => core.stop_reaction_by_name(&name).await,
        Role::BootstrapProvider | Role::Service => {
            return Err(lifecycle_unsupported(role, &name, "stop"))
        }
    }?;
    Ok(Json(ApiResponse::success(StatusResponse {
        message: format!("{} '{name}' stopped", role.noun()),
    })))
}

async fn events(
    registry: InstanceRegistry,
    path: ResourcePath,
    query: ObservabilityQuery,
    role: Role,
) -> Result<Json<ApiResponse<Vec<ComponentEventDto>>>, ErrorResponse> {
    let core = get_instance_or_error(&registry, &path.instance_id).await?;
    let (history, _) = subscribe_events(&core, role, &path.id).await?;
    let data = apply_limit(
        history.into_iter().map(ComponentEventDto::from).collect(),
        query.limit,
    );
    Ok(Json(ApiResponse::success(data)))
}

/// Retained events and the receiver of later ones; the receiver may also
/// carry other components' events, which [`EventSubscription::of`] drops.
struct EventSubscription {
    history: Vec<ComponentEvent>,
    receiver: broadcast::Receiver<ComponentEvent>,
    of: Option<ComponentId>,
}
type LogSubscription = (
    Vec<drasi_lib::LogMessage>,
    broadcast::Receiver<drasi_lib::LogMessage>,
);

async fn log_kind(core: &DrasiLib, value: &str) -> Result<Option<String>, ErrorResponse> {
    Ok(core
        .graph()
        .await?
        .nodes
        .iter()
        .find(|node| {
            node.name
                .as_ref()
                .is_some_and(|name| name.as_str() == value)
                || node
                    .id
                    .component_id()
                    .is_some_and(|id| id.as_str() == value)
        })
        .and_then(|node| node.kind.as_ref().map(ToString::to_string)))
}

async fn subscribe_events(
    core: &DrasiLib,
    role: Role,
    value: &str,
) -> Result<(Vec<ComponentEvent>, EventSubscription), ErrorResponse> {
    let subscription = if let Some(component_role) = role.defined_role() {
        let component = defined_component(core, role, component_role, value).await?;
        let receiver = core.subscribe_all_component_events();
        let history = core
            .component_graph()
            .get_events_by_id(&component.id)
            .await?;
        EventSubscription {
            history,
            receiver,
            of: Some(component.id),
        }
    } else {
        let name = resolve_name(core, role, value).await?;
        let (history, receiver) = match role {
            Role::Source => core.subscribe_source_events_by_name(&name).await,
            Role::ContinuousModel => core.subscribe_continuous_model_events_by_name(&name).await,
            Role::Reaction => core.subscribe_reaction_events_by_name(&name).await,
            Role::BootstrapProvider | Role::Service => {
                unreachable!("defined kinds are handled above")
            }
        }?;
        EventSubscription {
            history,
            receiver,
            of: None,
        }
    };
    Ok((subscription.history.clone(), subscription))
}

async fn subscribe_logs(
    core: &DrasiLib,
    role: Role,
    value: &str,
) -> Result<LogSubscription, ErrorResponse> {
    if let Some(component_role) = role.defined_role() {
        let component = defined_component(core, role, component_role, value).await?;
        let key = ComponentLogKey::new(core.config().id.clone(), component.role, component.id);
        return Ok(core.log_registry().subscribe_by_key(&key).await);
    }
    let name = resolve_name(core, role, value).await?;
    Ok(match role {
        Role::Source => core.subscribe_source_logs_by_name(&name).await,
        Role::ContinuousModel => core.subscribe_continuous_model_logs_by_name(&name).await,
        Role::Reaction => core.subscribe_reaction_logs_by_name(&name).await,
        Role::BootstrapProvider | Role::Service => unreachable!("defined kinds are handled above"),
    }?)
}

/// The history, then each later item `keep` accepts.
fn live<T, D>(
    history: Vec<T>,
    receiver: broadcast::Receiver<T>,
    keep: impl Fn(&T) -> bool + Send + 'static,
    convert: impl Fn(T) -> D + Clone + Send + Sync + 'static,
) -> impl Stream<Item = Result<Event, Infallible>>
where
    T: Clone + Send + 'static,
    D: serde::Serialize + Send + 'static,
{
    let history =
        stream::iter(history.into_iter().map(convert.clone())).filter_map(sse_event_async);
    let live = stream::unfold((receiver, keep), |(mut receiver, keep)| async move {
        loop {
            match receiver.recv().await {
                Ok(item) if keep(&item) => return Some((item, (receiver, keep))),
                Ok(_) | Err(broadcast::error::RecvError::Lagged(_)) => continue,
                Err(broadcast::error::RecvError::Closed) => return None,
            }
        }
    })
    .map(convert)
    .filter_map(sse_event_async);
    history.chain(live)
}

async fn stream_events(
    registry: InstanceRegistry,
    path: ResourcePath,
    role: Role,
) -> Result<Sse<impl Stream<Item = Result<Event, Infallible>>>, ErrorResponse> {
    let core = get_instance_or_error(&registry, &path.instance_id).await?;
    let (_, subscription) = subscribe_events(&core, role, &path.id).await?;
    let of = subscription.of;
    Ok(Sse::new(live::<_, ComponentEventDto>(
        subscription.history,
        subscription.receiver,
        move |event: &ComponentEvent| of.as_ref().is_none_or(|id| &event.component_id == id),
        ComponentEventDto::from,
    )))
}

async fn logs(
    registry: InstanceRegistry,
    path: ResourcePath,
    query: ObservabilityQuery,
    role: Role,
) -> Result<Json<ApiResponse<Vec<LogMessageDto>>>, ErrorResponse> {
    let core = get_instance_or_error(&registry, &path.instance_id).await?;
    let (history, _) = subscribe_logs(&core, role, &path.id).await?;
    let kind = log_kind(&core, &path.id).await?;
    let data = apply_limit(
        history
            .into_iter()
            .map(|message| {
                let mut dto = LogMessageDto::from(message);
                dto.kind = kind.clone();
                dto
            })
            .collect(),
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
    let (history, receiver) = subscribe_logs(&core, role, &path.id).await?;
    let kind = log_kind(&core, &path.id).await?;
    let cleanup = registry.cleanup_handle();
    let stream = live::<_, LogMessageDto>(
        history,
        receiver,
        |_| true,
        move |message| {
            let mut dto = LogMessageDto::from(message);
            dto.kind = kind.clone();
            dto
        },
    )
    .take_until(async move {
        match cleanup {
            Some(cleanup) => cleanup.admission_closed().await,
            None => std::future::pending::<()>().await,
        }
    });
    Ok(Sse::new(stream))
}

/// The start, stop, events and logs routes of one component collection.
macro_rules! lifecycle_routes {
    (
        role = $role:expr,
        tag = $tag:literal,
        noun = $noun:literal,
        base = $base:literal,
        start = $start:ident,
        stop = $stop:ident,
        events = $events:ident,
        stream_events = $stream_events:ident,
        logs = $logs:ident,
        stream_logs = $stream_logs:ident $(,)?
    ) => {
        #[doc = concat!("Start a ", $noun)]
        #[utoipa::path(
            post,
            path = concat!($base, "/start"),
            params(("instanceId" = String, Path, description = "DrasiLib instance ID"), ("id" = String, Path, description = "Name or UUID")),
            responses(
                (status = 200, description = "Started", body = ApiResponse),
                (status = 404, description = "Not found", body = ErrorResponse),
            ),
            tag = $tag
        )]
        pub async fn $start(
            Extension(registry): Extension<InstanceRegistry>,
            Path(path): Path<ResourcePath>,
        ) -> Result<Json<ApiResponse<StatusResponse>>, ErrorResponse> {
            start(registry, path, $role).await
        }

        #[doc = concat!("Stop a ", $noun)]
        #[utoipa::path(
            post,
            path = concat!($base, "/stop"),
            params(("instanceId" = String, Path, description = "DrasiLib instance ID"), ("id" = String, Path, description = "Name or UUID")),
            responses(
                (status = 200, description = "Stopped", body = ApiResponse),
                (status = 404, description = "Not found", body = ErrorResponse),
            ),
            tag = $tag
        )]
        pub async fn $stop(
            Extension(registry): Extension<InstanceRegistry>,
            Path(path): Path<ResourcePath>,
        ) -> Result<Json<ApiResponse<StatusResponse>>, ErrorResponse> {
            stop(registry, path, $role).await
        }

        #[doc = concat!("Get a ", $noun, "'s lifecycle events")]
        #[utoipa::path(
            get,
            path = concat!($base, "/events"),
            params(("instanceId" = String, Path, description = "DrasiLib instance ID"), ("id" = String, Path, description = "Name or UUID"), ObservabilityQuery),
            responses(
                (status = 200, description = "Events", body = ApiResponse),
                (status = 404, description = "Not found", body = ErrorResponse),
            ),
            tag = $tag
        )]
        pub async fn $events(
            Extension(registry): Extension<InstanceRegistry>,
            Path(path): Path<ResourcePath>,
            Query(query): Query<ObservabilityQuery>,
        ) -> Result<Json<ApiResponse<Vec<ComponentEventDto>>>, ErrorResponse> {
            events(registry, path, query, $role).await
        }

        #[doc = concat!("Stream a ", $noun, "'s lifecycle events (SSE)")]
        #[utoipa::path(
            get,
            path = concat!($base, "/events/stream"),
            params(("instanceId" = String, Path, description = "DrasiLib instance ID"), ("id" = String, Path, description = "Name or UUID")),
            responses(
                (status = 200, description = "Event stream"),
                (status = 404, description = "Not found", body = ErrorResponse),
            ),
            tag = $tag
        )]
        pub async fn $stream_events(
            Extension(registry): Extension<InstanceRegistry>,
            Path(path): Path<ResourcePath>,
        ) -> Result<Sse<impl Stream<Item = Result<Event, Infallible>>>, ErrorResponse> {
            stream_events(registry, path, $role).await
        }

        #[doc = concat!("Get a ", $noun, "'s logs")]
        #[utoipa::path(
            get,
            path = concat!($base, "/logs"),
            params(("instanceId" = String, Path, description = "DrasiLib instance ID"), ("id" = String, Path, description = "Name or UUID"), ObservabilityQuery),
            responses(
                (status = 200, description = "Logs", body = ApiResponse),
                (status = 404, description = "Not found", body = ErrorResponse),
            ),
            tag = $tag
        )]
        pub async fn $logs(
            Extension(registry): Extension<InstanceRegistry>,
            Path(path): Path<ResourcePath>,
            Query(query): Query<ObservabilityQuery>,
        ) -> Result<Json<ApiResponse<Vec<LogMessageDto>>>, ErrorResponse> {
            logs(registry, path, query, $role).await
        }

        #[doc = concat!("Stream a ", $noun, "'s logs (SSE)")]
        #[utoipa::path(
            get,
            path = concat!($base, "/logs/stream"),
            params(("instanceId" = String, Path, description = "DrasiLib instance ID"), ("id" = String, Path, description = "Name or UUID")),
            responses(
                (status = 200, description = "Log stream"),
                (status = 404, description = "Not found", body = ErrorResponse),
            ),
            tag = $tag
        )]
        pub async fn $stream_logs(
            Extension(registry): Extension<InstanceRegistry>,
            Path(path): Path<ResourcePath>,
        ) -> Result<Sse<impl Stream<Item = Result<Event, Infallible>>>, ErrorResponse> {
            stream_logs(registry, path, $role).await
        }
    };
}

lifecycle_routes!(
    role = Role::Source,
    tag = "Sources",
    noun = "source",
    base = "/api/v1/instances/{instanceId}/sources/{id}",
    start = start_source,
    stop = stop_source,
    events = get_source_events,
    stream_events = stream_source_events,
    logs = get_source_logs,
    stream_logs = stream_source_logs,
);

lifecycle_routes!(
    role = Role::ContinuousModel,
    tag = "Continuous models",
    noun = "continuous model",
    base = "/api/v1/instances/{instanceId}/continuous-models/{id}",
    start = start_continuous_model,
    stop = stop_continuous_model,
    events = get_continuous_model_events,
    stream_events = stream_continuous_model_events,
    logs = get_continuous_model_logs,
    stream_logs = stream_continuous_model_logs,
);

lifecycle_routes!(
    role = Role::Reaction,
    tag = "Reactions",
    noun = "reaction",
    base = "/api/v1/instances/{instanceId}/reactions/{id}",
    start = start_reaction,
    stop = stop_reaction,
    events = get_reaction_events,
    stream_events = stream_reaction_events,
    logs = get_reaction_logs,
    stream_logs = stream_reaction_logs,
);

lifecycle_routes!(
    role = Role::BootstrapProvider,
    tag = "Bootstrap providers",
    noun = "bootstrap provider",
    base = "/api/v1/instances/{instanceId}/bootstrap-providers/{id}",
    start = start_bootstrap_provider,
    stop = stop_bootstrap_provider,
    events = get_bootstrap_provider_events,
    stream_events = stream_bootstrap_provider_events,
    logs = get_bootstrap_provider_logs,
    stream_logs = stream_bootstrap_provider_logs,
);

lifecycle_routes!(
    role = Role::Service,
    tag = "Services",
    noun = "service",
    base = "/api/v1/instances/{instanceId}/services/{id}",
    start = start_service,
    stop = stop_service,
    events = get_service_events,
    stream_events = stream_service_events,
    logs = get_service_logs,
    stream_logs = stream_service_logs,
);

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
    Ok(Sse::new(live::<_, ComponentEventDto>(
        Vec::new(),
        receiver,
        |_| true,
        ComponentEventDto::from,
    )))
}
