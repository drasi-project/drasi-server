// Copyright 2026 The Drasi Authors.
// Licensed under the Apache License, Version 2.0.

//! Live views of an instance's components, relayed from the Server's own
//! live-view reaction (`crate::live_view`) through the Server's API port.

use std::sync::OnceLock;
use std::time::Duration;

use axum::{
    body::{Body, Bytes},
    extract::{Extension, Path},
    http::{header, HeaderValue, StatusCode},
    response::Response,
};
use serde::Deserialize;

use super::get_instance_or_error;
use crate::api::shared::error::{error_codes, ErrorDetail, ErrorResponse};
use crate::instance_registry::InstanceRegistry;
use crate::live_view::{EventFilter, LiveView, LiveViews};

/// How long a view waits for the reaction's listener after its inputs change.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(30);

/// Path parameters of a live view.
#[derive(Debug, Deserialize)]
pub struct LiveViewPath {
    #[serde(rename = "instanceId")]
    pub instance_id: String,
    pub name: String,
}

fn client() -> Result<&'static reqwest::Client, ErrorResponse> {
    static CLIENT: OnceLock<Result<reqwest::Client, String>> = OnceLock::new();
    CLIENT
        .get_or_init(|| {
            reqwest::Client::builder()
                .redirect(reqwest::redirect::Policy::none())
                .no_proxy()
                .build()
                .map_err(|error| error.to_string())
        })
        .as_ref()
        .map_err(|error| unavailable("The live-view relay is unavailable", error.clone()))
}

fn unavailable(message: &str, details: String) -> ErrorResponse {
    ErrorResponse::new(error_codes::UPSTREAM_UNAVAILABLE, message).with_details(ErrorDetail {
        component_type: Some("reaction".into()),
        component_id: Some(crate::live_view::LIVE_VIEW_REACTION.into()),
        technical_details: Some(details),
    })
}

/// Opens a view of the component `path.name`: an author's component of the
/// instance, read by the live-view reaction while the view is open.
async fn open(
    registry: &InstanceRegistry,
    views: &LiveViews,
    path: &LiveViewPath,
) -> Result<LiveView, ErrorResponse> {
    let core = get_instance_or_error(registry, &path.instance_id).await?;
    let not_found = || {
        ErrorResponse::new(
            error_codes::COMPONENT_NOT_FOUND,
            format!("component '{}' not found", path.name),
        )
    };
    let name = drasi_lib::ComponentName::try_new(path.name.as_str()).map_err(|_| not_found())?;
    let id = core
        .component_by_name(&name)
        .map_err(|_| not_found())?
        .id()
        .clone();
    if core
        .desired_configuration()?
        .desired
        .configuration
        .owner(&id)
        .is_some()
    {
        return Err(not_found());
    }
    views
        .open(&path.instance_id, core, &path.name)
        .await
        .map_err(|error| unavailable("The live view could not be opened", format!("{error:#}")))
}

/// Sends `GET <origin><route>` to the live-view reaction, retrying while
/// its listener is not reachable or not yet serving, as while it is
/// recreated with new inputs.
async fn upstream(view: &LiveView, route: &str) -> Result<reqwest::Response, ErrorResponse> {
    let url = format!("{}{route}", view.origin());
    let deadline = tokio::time::Instant::now() + CONNECT_TIMEOUT;
    loop {
        let failure = match client()?.get(&url).bearer_auth(view.token()).send().await {
            Ok(response) if response.status() != StatusCode::SERVICE_UNAVAILABLE => {
                return Ok(response)
            }
            Ok(response) => format!("{url} answered {}", response.status()),
            Err(error) => format!("{url}: {error}"),
        };
        if tokio::time::Instant::now() >= deadline {
            return Err(unavailable(
                "The live-view reaction is not reachable",
                failure,
            ));
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
}

/// Follow a live view of a component
///
/// Opens a view of the component and streams, as server-sent events, the
/// frames of the Server's live-view reaction for it, with its heartbeats.
/// The Server's own SSE reaction (`drasi-server.live-view`, owned by the
/// Server and never part of the definition) reads the component while a
/// view is open. A change of what the reaction reads recreates it, which
/// ends every open stream: reconnect and read the snapshot again.
#[utoipa::path(
    get,
    path = "/api/v1/instances/{instanceId}/live/{name}/events",
    params(
        ("instanceId" = String, Path, description = "DrasiLib instance ID"),
        ("name" = String, Path, description = "The component's name")
    ),
    responses(
        (status = 200, description = "The view's event stream (text/event-stream)"),
        (status = 404, description = "Instance or component not found", body = ErrorResponse),
        (status = 502, description = "The live-view reaction is unavailable", body = ErrorResponse),
    ),
    tag = "Live views"
)]
pub async fn stream_live_view(
    Extension(registry): Extension<InstanceRegistry>,
    Extension(views): Extension<LiveViews>,
    Path(path): Path<LiveViewPath>,
) -> Result<Response, ErrorResponse> {
    let view = open(&registry, &views, &path).await?;
    let response = upstream(&view, "/events").await?;
    if !response.status().is_success() {
        let status = response.status();
        return Err(unavailable(
            "The live-view reaction refused the view",
            format!("its event stream answered {status}"),
        ));
    }
    let stream = futures::stream::unfold(
        (response, EventFilter::default(), view),
        |(mut response, mut filter, view)| async move {
            loop {
                match response.chunk().await {
                    Ok(Some(chunk)) => {
                        let kept = filter.push(&chunk, view.component());
                        if !kept.is_empty() {
                            return Some((
                                Ok::<_, std::io::Error>(Bytes::from(kept)),
                                (response, filter, view),
                            ));
                        }
                    }
                    Ok(None) | Err(_) => return None,
                }
            }
        },
    );
    Response::builder()
        .header(header::CONTENT_TYPE, "text/event-stream")
        .header(header::CACHE_CONTROL, "no-cache")
        .header("x-accel-buffering", "no")
        .body(Body::from_stream(stream))
        .map_err(|error| unavailable("The live view could not be relayed", error.to_string()))
}

/// Read the current results of a live view
///
/// The current contents of the component as the Server's live-view reaction
/// serves them: a JSON array of `ADD` changes, with the
/// `x-drasi-output-epoch` and `x-drasi-output-position` headers. Read it
/// after the view's event stream opens, and apply the frames that arrive
/// meanwhile. `503` while the reaction is not ready: retry.
#[utoipa::path(
    get,
    path = "/api/v1/instances/{instanceId}/live/{name}/snapshot",
    params(
        ("instanceId" = String, Path, description = "DrasiLib instance ID"),
        ("name" = String, Path, description = "The component's name")
    ),
    responses(
        (status = 200, description = "The component's current contents, as ADD changes"),
        (status = 404, description = "Instance or component not found", body = ErrorResponse),
        (status = 503, description = "The live-view reaction is not ready; retry"),
        (status = 502, description = "The live-view reaction is unavailable", body = ErrorResponse),
    ),
    tag = "Live views"
)]
pub async fn get_live_view_snapshot(
    Extension(registry): Extension<InstanceRegistry>,
    Extension(views): Extension<LiveViews>,
    Path(path): Path<LiveViewPath>,
) -> Result<Response, ErrorResponse> {
    let view = open(&registry, &views, &path).await?;
    let route = format!(
        "/snapshot/{}",
        percent_encoding::utf8_percent_encode(view.component(), percent_encoding::NON_ALPHANUMERIC)
    );
    let response = upstream(&view, &route).await?;
    let status = response.status();
    // The reaction does not know the component while it is being recreated
    // with its new inputs.
    let status = if status == StatusCode::NOT_FOUND || status == StatusCode::TOO_MANY_REQUESTS {
        StatusCode::SERVICE_UNAVAILABLE
    } else {
        status
    };
    let mut builder = Response::builder().status(status);
    for name in [
        header::CONTENT_TYPE.as_str(),
        "x-drasi-output-epoch",
        "x-drasi-output-position",
    ] {
        if let Some(value) = response.headers().get(name) {
            builder = builder.header(name, value.clone());
        }
    }
    if status == StatusCode::SERVICE_UNAVAILABLE {
        builder = builder.header(header::RETRY_AFTER, HeaderValue::from_static("1"));
    }
    let body = response
        .bytes()
        .await
        .map_err(|error| unavailable("The live view's snapshot was cut off", error.to_string()))?;
    builder
        .body(Body::from(body))
        .map_err(|error| unavailable("The live view could not be relayed", error.to_string()))
}
