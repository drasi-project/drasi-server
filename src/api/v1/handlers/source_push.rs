// Copyright 2026 The Drasi Authors.
// Licensed under the Apache License, Version 2.0.

//! Pushing data to an HTTP source through the Server, so that a browser can
//! send changes without cross-origin access to the source's own listener.

use std::sync::OnceLock;

use axum::{
    extract::{Extension, Path},
    http::{HeaderMap, HeaderValue},
    response::Json,
};
use drasi_lib::definition::ExportOptions;
use serde_json::Value;

use super::{get_instance_or_error, ResourcePath};
use crate::api::shared::error::{error_codes, ErrorDetail, ErrorResponse};
use crate::api::shared::ApiResponse;
use crate::instance_registry::InstanceRegistry;

/// The kind whose listener the proxy forwards to.
pub const HTTP_SOURCE_KIND: &str = "drasi.network/http-source";

const MAX_TRACE_HEADER_BYTES: usize = 512;
const MAX_TRACE_STATE_MEMBERS: usize = 32;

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
        .map_err(|error| {
            ErrorResponse::new(error_codes::INTERNAL_ERROR, "Source proxy unavailable")
                .with_details(ErrorDetail {
                    component_type: None,
                    component_id: None,
                    technical_details: Some(error.clone()),
                })
        })
}

fn is_lower_hex(value: &str, length: usize) -> bool {
    value.len() == length
        && value
            .bytes()
            .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

/// A W3C `traceparent`: version, trace ID, parent ID and flags, with
/// non-zero IDs. A future version may append fields.
fn valid_traceparent(value: &str) -> bool {
    let mut parts = value.split('-');
    let (Some(version), Some(trace), Some(parent), Some(flags)) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return false;
    };
    if !is_lower_hex(version, 2) || version == "ff" || (version == "00" && parts.next().is_some()) {
        return false;
    }
    is_lower_hex(trace, 32)
        && is_lower_hex(parent, 16)
        && is_lower_hex(flags, 2)
        && trace.bytes().any(|b| b != b'0')
        && parent.bytes().any(|b| b != b'0')
}

/// The W3C trace headers of `headers` the proxy forwards: one valid
/// `traceparent` of at most 512 bytes and its `tracestate` of at most 512
/// bytes and 32 members. Invalid trace metadata is dropped, not refused;
/// nothing else is forwarded.
pub(crate) fn validated_trace_headers(headers: &HeaderMap) -> HeaderMap {
    let mut forwarded = HeaderMap::new();
    let mut parents = headers.get_all("traceparent").iter();
    let (Some(parent), None) = (parents.next(), parents.next()) else {
        return forwarded;
    };
    let Ok(parent_text) = parent.to_str() else {
        return forwarded;
    };
    if parent.len() > MAX_TRACE_HEADER_BYTES || !valid_traceparent(parent_text) {
        log::debug!("Ignoring an invalid traceparent on a source push");
        return forwarded;
    }
    let mut state = Vec::new();
    for value in headers.get_all("tracestate") {
        let Ok(value) = value.to_str() else {
            return forwarded;
        };
        state.push(value.trim().to_string());
    }
    let state = state.join(",");
    if state.len() > MAX_TRACE_HEADER_BYTES
        || state
            .split(',')
            .filter(|member| !member.trim().is_empty())
            .count()
            > MAX_TRACE_STATE_MEMBERS
    {
        return forwarded;
    }
    forwarded.insert("traceparent", parent.clone());
    if !state.is_empty() {
        if let Ok(value) = HeaderValue::from_str(&state) {
            forwarded.insert("tracestate", value);
        }
    }
    forwarded
}

fn unavailable(name: &str, message: String) -> ErrorResponse {
    ErrorResponse::new(error_codes::INVALID_REQUEST, message).with_details(ErrorDetail {
        component_type: Some("source".into()),
        component_id: Some(name.to_string()),
        technical_details: None,
    })
}

/// Push data to an HTTP source
///
/// Forwards the body to the listener of a `drasi.network/http-source`
/// source of the instance: one event to its `events` route, or a JSON array
/// of events to its `events/batch` route. Only a valid W3C `traceparent` and
/// `tracestate` are forwarded with it; credentials are not, so a source that
/// requires a bearer token is pushed to directly.
#[utoipa::path(
    post,
    path = "/api/v1/instances/{instanceId}/sources/{id}/push",
    params(
        ("instanceId" = String, Path, description = "DrasiLib instance ID"),
        ("id" = String, Path, description = "Source name or UUID"),
        ("traceparent" = Option<String>, Header, description = "Optional W3C parent (at most 512 bytes)"),
        ("tracestate" = Option<String>, Header, description = "Optional W3C state (at most 512 bytes and 32 members)")
    ),
    request_body(content = Object, description = "One HTTP source event, or an array of them"),
    responses(
        (status = 200, description = "The source accepted the data", body = ApiResponse),
        (status = 400, description = "The source does not accept pushed data through the Server", body = ErrorResponse),
        (status = 404, description = "Instance or source not found", body = ErrorResponse),
        (status = 502, description = "The source refused the data or is unreachable", body = ErrorResponse),
    ),
    tag = "Sources"
)]
pub async fn push_source_data(
    Extension(registry): Extension<InstanceRegistry>,
    Path(path): Path<ResourcePath>,
    headers: HeaderMap,
    Json(body): Json<Value>,
) -> Result<Json<ApiResponse<Value>>, ErrorResponse> {
    let core = get_instance_or_error(&registry, &path.instance_id).await?;
    let definition = core
        .export_definition(ExportOptions { exact: true })
        .await?;
    let (name, entry) = definition
        .sources
        .iter()
        .find(|(name, entry)| {
            name.as_str() == path.id
                || entry
                    .id
                    .as_ref()
                    .is_some_and(|id| id.to_string() == path.id)
        })
        .ok_or_else(|| {
            ErrorResponse::new(
                error_codes::SOURCE_NOT_FOUND,
                format!("source '{}' not found", path.id),
            )
        })?;
    if entry.kind != HTTP_SOURCE_KIND {
        return Err(unavailable(
            name,
            format!(
                "source '{name}' is a `{}` source; only `{HTTP_SOURCE_KIND}` sources accept pushed data",
                entry.kind
            ),
        ));
    }
    let component = drasi_lib::ComponentName::try_new(name.as_str())
        .map_err(|error| ErrorResponse::new(error_codes::INVALID_REQUEST, error.to_string()))?;
    let info = core.get_source_info_by_name(&component).await?;
    let property = |key: &str| info.properties.get(key).cloned();
    if property("tlsCertificatePem").is_some_and(|value| !value.is_null()) {
        return Err(unavailable(
            name,
            format!("source '{name}' serves TLS; push to its listener directly"),
        ));
    }
    let port = match property("port").and_then(|value| value.as_u64()) {
        Some(0) | None => {
            return Err(unavailable(
                name,
                format!(
                    "source '{name}' listens on a port chosen when it starts (`port: 0`); give it a fixed `port` to push through the Server"
                ),
            ))
        }
        Some(port) => port,
    };
    let host = property("host")
        .and_then(|value| value.as_str().map(str::to_string))
        .unwrap_or_else(|| "127.0.0.1".into());
    // The listener is on this host; a wildcard address is reached locally.
    let host = match host.as_str() {
        "0.0.0.0" => "127.0.0.1".to_string(),
        "::" | "[::]" => "[::1]".to_string(),
        _ => host,
    };
    let (route, payload) = match body {
        Value::Array(events) => ("events/batch", serde_json::json!({ "events": events })),
        event => ("events", event),
    };
    let url = format!("http://{host}:{port}/sources/{}/events", info.id);
    let url = if route == "events" {
        url
    } else {
        format!("{url}/batch")
    };
    let response = client()?
        .post(&url)
        .headers(validated_trace_headers(&headers))
        .json(&payload)
        .send()
        .await
        .map_err(|error| {
            log::warn!("Source push to {url} failed: {error}");
            ErrorResponse::new(
                error_codes::UPSTREAM_UNAVAILABLE,
                format!("source '{name}' is unreachable"),
            )
        })?;
    let status = response.status();
    let text = response.text().await.unwrap_or_default();
    if !status.is_success() {
        return Err(ErrorResponse::new(
            error_codes::UPSTREAM_UNAVAILABLE,
            format!("source '{name}' refused the data ({status})"),
        )
        .with_details(ErrorDetail {
            component_type: Some("source".into()),
            component_id: Some(name.clone()),
            technical_details: Some(text),
        }));
    }
    let data = serde_json::from_str(&text).unwrap_or(Value::String(text));
    Ok(Json(ApiResponse::success(data)))
}

#[cfg(test)]
mod tests {
    use super::validated_trace_headers;
    use axum::http::{HeaderMap, HeaderValue};

    const PARENT: &str = "00-4bf92f3577b34da6a3ce929d0e0e4736-00f067aa0ba902b7-01";

    #[test]
    fn only_one_valid_bounded_trace_context_is_forwarded() {
        for parent in [
            "malformed".to_owned(),
            PARENT.replace("4bf92", "4BF92"),
            PARENT.replace(
                "4bf92f3577b34da6a3ce929d0e0e4736",
                "00000000000000000000000000000000",
            ),
            "x".repeat(513),
        ] {
            let mut headers = HeaderMap::new();
            headers.insert("traceparent", HeaderValue::from_str(&parent).unwrap());
            assert!(validated_trace_headers(&headers).is_empty(), "{parent}");
        }
        let mut headers = HeaderMap::new();
        headers.append("traceparent", HeaderValue::from_static(PARENT));
        headers.append("traceparent", HeaderValue::from_static(PARENT));
        assert!(validated_trace_headers(&headers).is_empty());

        let mut headers = HeaderMap::new();
        headers.insert("traceparent", HeaderValue::from_static(PARENT));
        headers.append("tracestate", HeaderValue::from_static("a=1"));
        headers.append("tracestate", HeaderValue::from_static("b=2"));
        headers.insert("authorization", HeaderValue::from_static("Bearer secret"));
        let forwarded = validated_trace_headers(&headers);
        assert_eq!(forwarded["traceparent"], PARENT);
        assert_eq!(forwarded["tracestate"], "a=1,b=2");
        assert!(forwarded.get("authorization").is_none());

        let members = (0..33).map(|i| format!("v{i}=x")).collect::<Vec<_>>();
        headers.insert(
            "tracestate",
            HeaderValue::from_str(&members.join(",")).unwrap(),
        );
        assert!(validated_trace_headers(&headers).is_empty());
    }
}
