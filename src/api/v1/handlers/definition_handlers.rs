// Copyright 2026 The Drasi Authors.
// Licensed under the Apache License, Version 2.0.

//! An instance's graph definition: export, apply, merge, preview, its
//! schema and the journal of its configuration changes.

use axum::{
    extract::{Extension, Path, Query},
    http::{header, HeaderMap},
    response::{IntoResponse, Json, Response},
};
use drasi_contracts::configuration_change::{ConfigurationChange, DataTarget, Directive};
use drasi_lib::definition::{ExportOptions, GraphDefinition, GraphDefinitionExt};
use drasi_lib::management::{ApplyMode, ApplyOptions};
use serde::Deserialize;
use std::sync::Arc;

use super::{get_instance_or_error, require_writable, write_back, InstancePath};
use crate::api::shared::error::ErrorResponse;
use crate::api::shared::extractor::ConfigBody;
use crate::api::shared::{ApiResponse, AppliedChange};
use crate::instance_registry::InstanceRegistry;
use crate::persistence::ConfigPersistence;

/// How a definition is applied.
#[derive(Debug, Default, Clone, Copy, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub enum ApplyModeParam {
    /// The definition is the whole graph: what it omits is removed.
    #[default]
    Replace,
    /// The definition adds and updates; nothing is removed.
    Merge,
}

/// The options of an apply or preview.
#[derive(Debug, Default, Deserialize, utoipa::IntoParams)]
#[serde(rename_all = "camelCase")]
#[into_params(parameter_in = Query)]
pub struct ApplyQuery {
    /// `replace` (default) or `merge`.
    pub mode: Option<ApplyModeParam>,
    /// The request's idempotency ID; a replayed request returns the original
    /// receipt and change. Generated when omitted.
    pub request_id: Option<String>,
    /// Refuse the request unless the configuration is at this revision.
    pub expected_revision: Option<u64>,
    /// Comma-separated names of removed components whose durable data is
    /// erased (`eraseData`).
    pub erase_data: Option<String>,
    /// Comma-separated names of removed components whose durable data is
    /// kept (`keepData`).
    pub keep_data: Option<String>,
    /// Authorise retiring the recovery state the request removes (`retire`).
    pub retire: Option<bool>,
}

fn data_targets(names: &Option<String>) -> Option<Vec<DataTarget>> {
    let targets: Vec<_> = names
        .iter()
        .flat_map(|names| names.split(','))
        .map(str::trim)
        .filter(|name| !name.is_empty())
        .map(|name| DataTarget::Component(name.to_string()))
        .collect();
    (!targets.is_empty()).then_some(targets)
}

impl ApplyQuery {
    fn options(self) -> ApplyOptions {
        let directives = data_targets(&self.erase_data)
            .map(Directive::EraseData)
            .into_iter()
            .chain(data_targets(&self.keep_data).map(Directive::KeepData))
            .chain(self.retire.unwrap_or(false).then_some(Directive::Retire))
            .collect();
        ApplyOptions {
            mode: match self.mode.unwrap_or_default() {
                ApplyModeParam::Replace => ApplyMode::Replace,
                ApplyModeParam::Merge => ApplyMode::Merge,
            },
            request_id: self.request_id,
            expected_revision: self.expected_revision,
            directives,
        }
    }
}

/// The options of an export.
#[derive(Debug, Default, Deserialize, utoipa::IntoParams)]
#[into_params(parameter_in = Query)]
pub struct ExportQuery {
    /// Also write every component's and the instance's ID, so that the
    /// document reproduces the instance exactly.
    pub exact: Option<bool>,
}

/// The revision after which changes are read.
#[derive(Debug, Deserialize, utoipa::IntoParams)]
#[into_params(parameter_in = Query)]
pub struct ChangesQuery {
    /// Return the changes after this revision; `0` returns every retained
    /// change.
    pub after: u64,
}

/// The instance whose definition is copied by a clone.
#[derive(Debug, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct CloneInstanceRequest {
    /// The instance whose exported definition is merged into this one.
    pub source_instance_id: String,
}

fn parse_definition(text: &str) -> Result<GraphDefinition, ErrorResponse> {
    GraphDefinition::from_yaml(text).map_err(|error| {
        ErrorResponse::from_definition_error(crate::config::validation::describe(&error), &error)
    })
}

fn wants_yaml(headers: &HeaderMap) -> bool {
    headers
        .get(header::ACCEPT)
        .and_then(|accept| accept.to_str().ok())
        .is_some_and(|accept| accept.contains("yaml"))
}

/// Export the instance's definition
///
/// Returns the instance's current configuration as a graph definition in
/// normal form: JSON in the response envelope, or YAML text when the request
/// accepts `application/yaml`.
#[utoipa::path(
    get,
    path = "/api/v1/instances/{instanceId}/definition",
    params(("instanceId" = String, Path, description = "DrasiLib instance ID"), ExportQuery),
    responses(
        (status = 200, description = "The instance's definition", body = ApiResponse),
        (status = 404, description = "Instance not found", body = ErrorResponse),
    ),
    tag = "Definition"
)]
pub async fn get_definition(
    Extension(registry): Extension<InstanceRegistry>,
    Path(InstancePath { instance_id }): Path<InstancePath>,
    Query(query): Query<ExportQuery>,
    headers: HeaderMap,
) -> Result<Response, ErrorResponse> {
    let core = get_instance_or_error(&registry, &instance_id).await?;
    let definition = core
        .export_definition(ExportOptions {
            exact: query.exact.unwrap_or(false),
        })
        .await?;
    if wants_yaml(&headers) {
        return Ok((
            [(header::CONTENT_TYPE, "application/yaml")],
            definition.to_yaml(),
        )
            .into_response());
    }
    Ok(Json(ApiResponse::success(definition)).into_response())
}

/// Apply a definition to the instance
///
/// The body is a graph definition, as YAML or JSON. With `mode=replace` (the
/// default) it is the instance's whole desired state: DrasiLib creates what
/// it adds, updates what differs and removes what it omits. With
/// `mode=merge` it only adds and updates. The change is recorded in the
/// instance's journal and returned with its receipt.
#[utoipa::path(
    put,
    path = "/api/v1/instances/{instanceId}/definition",
    params(("instanceId" = String, Path, description = "DrasiLib instance ID"), ApplyQuery),
    request_body(content = String, description = "Graph definition (YAML or JSON)"),
    responses(
        (status = 200, description = "The accepted change", body = ApiResponse),
        (status = 400, description = "Invalid definition", body = ErrorResponse),
        (status = 404, description = "Instance not found", body = ErrorResponse),
    ),
    tag = "Definition"
)]
pub async fn apply_definition(
    Extension(registry): Extension<InstanceRegistry>,
    Extension(read_only): Extension<Arc<bool>>,
    Extension(config_persistence): Extension<Option<Arc<ConfigPersistence>>>,
    Path(InstancePath { instance_id }): Path<InstancePath>,
    Query(query): Query<ApplyQuery>,
    body: String,
) -> Result<Json<ApiResponse<AppliedChange>>, ErrorResponse> {
    require_writable(*read_only, "apply definitions")?;
    let core = get_instance_or_error(&registry, &instance_id).await?;
    let definition = parse_definition(&body)?;
    let outcome = core.apply_definition(&definition, query.options()).await?;
    let write_back_error = write_back(&config_persistence).await;
    Ok(Json(ApiResponse::success(AppliedChange {
        receipt: outcome.receipt,
        change: outcome.change,
        write_back_error,
    })))
}

/// Preview applying a definition
///
/// Compiles and diffs the definition against the instance's configuration,
/// as an apply with the same options would, and commits nothing.
#[utoipa::path(
    post,
    path = "/api/v1/instances/{instanceId}/definition/preview",
    params(("instanceId" = String, Path, description = "DrasiLib instance ID"), ApplyQuery),
    request_body(content = String, description = "Graph definition (YAML or JSON)"),
    responses(
        (status = 200, description = "The change an apply would make", body = ApiResponse),
        (status = 400, description = "Invalid definition", body = ErrorResponse),
        (status = 404, description = "Instance not found", body = ErrorResponse),
    ),
    tag = "Definition"
)]
pub async fn preview_definition(
    Extension(registry): Extension<InstanceRegistry>,
    Path(InstancePath { instance_id }): Path<InstancePath>,
    Query(query): Query<ApplyQuery>,
    body: String,
) -> Result<Json<ApiResponse<ConfigurationChange>>, ErrorResponse> {
    let core = get_instance_or_error(&registry, &instance_id).await?;
    let definition = parse_definition(&body)?;
    let change = core
        .preview_definition(&definition, &query.options())
        .await?;
    Ok(Json(ApiResponse::success(change)))
}

/// The JSON Schema of the instance's definitions
///
/// Composed from the factories the Server has registered: one `config`
/// schema per kind.
#[utoipa::path(
    get,
    path = "/api/v1/instances/{instanceId}/definition/schema",
    params(("instanceId" = String, Path, description = "DrasiLib instance ID")),
    responses(
        (status = 200, description = "The definition schema", body = Object),
        (status = 404, description = "Instance not found", body = ErrorResponse),
    ),
    tag = "Definition"
)]
pub async fn get_definition_schema(
    Extension(registry): Extension<InstanceRegistry>,
    Path(InstancePath { instance_id }): Path<InstancePath>,
) -> Result<Json<serde_json::Value>, ErrorResponse> {
    let core = get_instance_or_error(&registry, &instance_id).await?;
    Ok(Json(core.definition_schema()))
}

/// Read the instance's configuration changes
///
/// Returns the recorded configuration changes after a revision, in order:
/// every apply, merge, removal and other accepted edit.
#[utoipa::path(
    get,
    path = "/api/v1/instances/{instanceId}/changes",
    params(("instanceId" = String, Path, description = "DrasiLib instance ID"), ChangesQuery),
    responses(
        (status = 200, description = "The configuration changes", body = ApiResponse),
        (status = 404, description = "Instance not found", body = ErrorResponse),
    ),
    tag = "Definition"
)]
pub async fn list_configuration_changes(
    Extension(registry): Extension<InstanceRegistry>,
    Path(InstancePath { instance_id }): Path<InstancePath>,
    Query(query): Query<ChangesQuery>,
) -> Result<Json<ApiResponse<Vec<ConfigurationChange>>>, ErrorResponse> {
    let core = get_instance_or_error(&registry, &instance_id).await?;
    let changes = core.configuration_changes(query.after).await?;
    Ok(Json(ApiResponse::success(changes)))
}

/// Merge another instance's definition into this instance
///
/// Exports the source instance's definition and merges it into this
/// instance: its components are added or updated here, and nothing is
/// removed.
#[utoipa::path(
    post,
    path = "/api/v1/instances/{instanceId}/clone",
    params(("instanceId" = String, Path, description = "The target instance ID")),
    request_body(content = CloneInstanceRequest),
    responses(
        (status = 200, description = "The accepted change", body = ApiResponse),
        (status = 404, description = "Instance not found", body = ErrorResponse),
    ),
    tag = "Definition"
)]
pub async fn clone_instance(
    Extension(registry): Extension<InstanceRegistry>,
    Extension(read_only): Extension<Arc<bool>>,
    Extension(config_persistence): Extension<Option<Arc<ConfigPersistence>>>,
    Path(InstancePath { instance_id }): Path<InstancePath>,
    ConfigBody(request): ConfigBody<CloneInstanceRequest>,
) -> Result<Json<ApiResponse<AppliedChange>>, ErrorResponse> {
    require_writable(*read_only, "clone instances")?;
    let target = get_instance_or_error(&registry, &instance_id).await?;
    let source = get_instance_or_error(&registry, &request.source_instance_id).await?;
    let mut definition = source.export_definition(ExportOptions::default()).await?;
    // The source's instance settings and defaults are its own.
    definition.instance = None;
    definition.defaults = None;
    let outcome = target
        .apply_definition(
            &definition,
            ApplyOptions {
                mode: ApplyMode::Merge,
                ..ApplyOptions::default()
            },
        )
        .await?;
    let write_back_error = write_back(&config_persistence).await;
    Ok(Json(ApiResponse::success(AppliedChange {
        receipt: outcome.receipt,
        change: outcome.change,
        write_back_error,
    })))
}
