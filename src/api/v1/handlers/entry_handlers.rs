// Copyright 2026 The Drasi Authors.
// Licensed under the Apache License, Version 2.0.

//! The components of an instance's definition, one component type at a time.
//!
//! Each component type of a definition has a collection: `sources`,
//! `continuous-models` (every continuous model, Continuous Queries
//! included), `reactions`, `bootstrap-providers` and `services`. A component's body is
//! its definition entry with its `name`: the same keys, in the same format,
//! as under its section of a definition. Creating or replacing a component
//! merges that one entry into the instance's definition, and removing one
//! applies the definition without it, so every edit is a configuration
//! change DrasiLib records in the instance's journal.

use std::sync::Arc;

use axum::{
    extract::{Extension, Path, Query},
    http::StatusCode,
    response::Json,
};
use drasi_contracts::configuration_change::{ConfigurationChange, Directive};
use drasi_lib::definition::{
    ComponentEntry, DefinitionError, ExportOptions, GraphDefinition, GraphDefinitionExt,
    RoleSection,
};
use drasi_lib::management::{ApplyMode, ApplyOptions};
use drasi_lib::{ComponentStatus, DrasiLib};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use super::{get_instance_or_error, require_writable, write_back, InstancePath, ResourcePath};
use crate::api::shared::error::{error_codes, ErrorResponse};
use crate::api::shared::extractor::ConfigBody;
use crate::api::shared::ApiResponse;
use crate::instance_registry::InstanceRegistry;
use crate::persistence::ConfigPersistence;

/// A collection of components: one component type of a definition.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Collection {
    Sources,
    ContinuousModels,
    Reactions,
    BootstrapProviders,
    Services,
}

impl Collection {
    fn section(self) -> RoleSection {
        match self {
            Self::Sources => RoleSection::Sources,
            Self::ContinuousModels => RoleSection::ContinuousModels,
            Self::Reactions => RoleSection::Reactions,
            Self::BootstrapProviders => RoleSection::BootstrapProviders,
            Self::Services => RoleSection::Services,
        }
    }

    fn segment(self) -> &'static str {
        match self {
            Self::Sources => "sources",
            Self::ContinuousModels => "continuous-models",
            Self::Reactions => "reactions",
            Self::BootstrapProviders => "bootstrap-providers",
            Self::Services => "services",
        }
    }

    fn noun(self) -> &'static str {
        match self {
            Self::Sources => "source",
            Self::ContinuousModels => "continuous model",
            Self::Reactions => "reaction",
            Self::BootstrapProviders => "bootstrap provider",
            Self::Services => "service",
        }
    }

    fn not_found(self, key: &str) -> ErrorResponse {
        let code = match self {
            Self::Sources => error_codes::SOURCE_NOT_FOUND,
            Self::ContinuousModels => error_codes::CONTINUOUS_MODEL_NOT_FOUND,
            Self::Reactions => error_codes::REACTION_NOT_FOUND,
            _ => error_codes::COMPONENT_NOT_FOUND,
        };
        ErrorResponse::new(code, format!("{} '{key}' not found", self.noun()))
    }
}

fn section_noun(section: RoleSection) -> &'static str {
    match section {
        RoleSection::Sources => "source",
        RoleSection::BootstrapProviders => "bootstrap provider",
        RoleSection::ContinuousModels => "continuous model",
        RoleSection::Reactions => "reaction",
        RoleSection::Services => "service",
    }
}

/// The options of a component read.
#[derive(Debug, Default, Deserialize, utoipa::IntoParams)]
#[into_params(parameter_in = Query)]
pub struct ComponentReadQuery {
    /// Also write each component's `id`.
    pub exact: Option<bool>,
}

/// The options of a component edit.
#[derive(Debug, Default, Deserialize, utoipa::IntoParams)]
#[serde(rename_all = "camelCase")]
#[into_params(parameter_in = Query)]
pub struct ComponentWriteQuery {
    /// The request's idempotency ID; a replayed request returns the original
    /// change. Generated when omitted.
    pub request_id: Option<String>,
    /// Refuse the request unless the configuration is at this revision.
    pub expected_revision: Option<u64>,
    /// Authorise retiring the recovery state of what the request removes or
    /// replaces (`retire`). Required to remove a component whose recovery
    /// state is kept in a durable store.
    pub retire: Option<bool>,
    /// Recreate the component even if the request leaves it unchanged
    /// (`replace`), for example to change the inputs of a component whose
    /// factory binds its own inputs. Not for a removal.
    pub replace: Option<bool>,
    /// Restart the component without reconstructing it (`restart`); a
    /// component that is not running is left as it is. Not for a removal.
    pub restart: Option<bool>,
}

impl ComponentWriteQuery {
    /// The apply options of a request on the component `name`.
    fn options(&self, mode: ApplyMode, expected_revision: Option<u64>, name: &str) -> ApplyOptions {
        let mut directives = Vec::new();
        if self.replace.unwrap_or(false) {
            directives.push(Directive::Replace(vec![name.to_owned()]));
        }
        if self.restart.unwrap_or(false) {
            directives.push(Directive::Restart(vec![name.to_owned()]));
        }
        if self.retire.unwrap_or(false) {
            directives.push(Directive::Retire);
        }
        ApplyOptions {
            mode,
            request_id: self.request_id.clone(),
            expected_revision,
            directives,
        }
    }
}

/// The outcome of a component edit.
#[derive(Debug, Serialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ComponentChange {
    /// The configuration revision after the request.
    pub revision: u64,
    /// The configuration change the request made, as the journal records it.
    #[schema(value_type = Object)]
    pub change: ConfigurationChange,
    /// The component as stored now, in the format it is written in; absent
    /// after a removal.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(value_type = Object)]
    pub component: Option<Value>,
    /// Set when the change was accepted but the Server configuration could
    /// not be written back.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub write_back_error: Option<String>,
}

/// A component's running state.
#[derive(Debug, Serialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct ComponentRuntimeStatus {
    /// The component's name.
    pub name: String,
    /// The component's UUID.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    /// Its graph role: `source`, `continuousModel`, `reaction`, `service`
    /// or `bootstrapProvider`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
    /// Its factory kind; null for an application component without a factory.
    pub kind: Option<String>,
    /// True only when the component's descriptor declares query behavior.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub continuous_query: bool,
    /// Its lifecycle status; absent while the graph has not built it yet.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<ComponentStatus>,
    /// The last error, for a component in error.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error_message: Option<String>,
    /// The host that owns the component, for a component a host added and
    /// the definition does not hold: `drasi-server` for the Server's
    /// live-view reaction.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub owner: Option<String>,
}

/// The resource of one component: its entry, with its name.
pub(crate) fn resource(name: &str, entry: &ComponentEntry, exact: bool) -> Value {
    let mut entry = entry.clone();
    if !exact {
        entry.id = None;
    }
    let mut fields = Map::new();
    fields.insert("name".into(), Value::String(name.to_string()));
    if let Ok(Value::Object(entry)) = serde_json::to_value(&entry) {
        fields.extend(entry);
    }
    Value::Object(fields)
}

fn refused(location: impl Into<String>, message: impl Into<String>) -> ErrorResponse {
    let error = DefinitionError::single(location, message);
    ErrorResponse::from_definition_error(crate::config::validation::describe(&error), &error)
}

async fn exported(core: &DrasiLib) -> Result<GraphDefinition, ErrorResponse> {
    Ok(core.export_definition(ExportOptions::exact()).await?)
}

/// The component `key` (a name or a UUID) of `collection`.
fn find(
    definition: &GraphDefinition,
    collection: Collection,
    key: &str,
) -> Option<(String, ComponentEntry)> {
    let entries = definition.section(collection.section());
    entries
        .get(key)
        .map(|entry| (key.to_string(), entry.clone()))
        .or_else(|| {
            entries
                .iter()
                .find(|(_, entry)| entry.id.as_ref().is_some_and(|id| id.to_string() == key))
                .map(|(name, entry)| (name.clone(), entry.clone()))
        })
}

/// The section that has a component named `name`.
fn owner(definition: &GraphDefinition, name: &str) -> Option<RoleSection> {
    RoleSection::ALL
        .into_iter()
        .find(|section| definition.section(*section).contains_key(name))
}

/// Splits a component body into its name and its entry's fields.
fn split_body(body: Value) -> Result<(Option<String>, Map<String, Value>), ErrorResponse> {
    let Value::Object(mut fields) = body else {
        return Err(refused(
            "",
            "the body is one component: its `name` and the keys of its definition entry (`kind`, `config`, `inputs`, ...)",
        ));
    };
    let name = match fields.remove("name") {
        None => None,
        Some(Value::String(name)) => Some(name),
        Some(_) => return Err(refused("name", "the name is a string")),
    };
    Ok((name, fields))
}

/// A definition with the one entry `fields` named `name` in `collection`'s
/// section, checked as a definition is: each problem at its location.
fn one_entry(
    collection: Collection,
    name: &str,
    fields: Map<String, Value>,
) -> Result<GraphDefinition, ErrorResponse> {
    let mut section = Map::new();
    section.insert(name.to_string(), Value::Object(fields));
    let mut document = Map::new();
    document.insert("version".into(), Value::from(1));
    document.insert(
        collection.section().key().to_string(),
        Value::Object(section),
    );
    let text = serde_json::to_string(&Value::Object(document)).map_err(|error| {
        ErrorResponse::new(
            error_codes::INVALID_REQUEST,
            format!("Invalid body: {error}"),
        )
    })?;
    GraphDefinition::from_yaml(&text).map_err(|error| {
        ErrorResponse::from_definition_error(crate::config::validation::describe(&error), &error)
    })
}

/// The change a request ID already made, for a replayed request.
async fn replayed(
    core: &DrasiLib,
    query: &ComponentWriteQuery,
) -> Result<Option<ConfigurationChange>, ErrorResponse> {
    let Some(request_id) = &query.request_id else {
        return Ok(None);
    };
    Ok(core
        .configuration_changes(0)
        .await
        .ok()
        .and_then(|changes| {
            changes
                .into_iter()
                .find(|change| &change.request_id == request_id)
        }))
}

async fn outcome(
    core: &DrasiLib,
    collection: Collection,
    name: &str,
    change: ConfigurationChange,
    config_persistence: &Option<Arc<ConfigPersistence>>,
    removed: bool,
) -> Result<ComponentChange, ErrorResponse> {
    let component = if removed {
        None
    } else {
        exported(core)
            .await?
            .section(collection.section())
            .get(name)
            .map(|entry| resource(name, entry, false))
    };
    Ok(ComponentChange {
        revision: change.revision,
        change,
        component,
        write_back_error: write_back(config_persistence).await,
    })
}

async fn merge_entry(
    core: &DrasiLib,
    collection: Collection,
    name: &str,
    fields: Map<String, Value>,
    query: &ComponentWriteQuery,
) -> Result<ConfigurationChange, ErrorResponse> {
    let definition = one_entry(collection, name, fields)?;
    let outcome = core
        .apply_definition(
            &definition,
            query.options(ApplyMode::Merge, query.expected_revision, name),
        )
        .await?;
    Ok(outcome.change)
}

/// The services a handler uses.
pub struct Context {
    registry: InstanceRegistry,
    read_only: bool,
    config_persistence: Option<Arc<ConfigPersistence>>,
}

impl Context {
    pub fn new(
        registry: InstanceRegistry,
        read_only: bool,
        config_persistence: Option<Arc<ConfigPersistence>>,
    ) -> Self {
        Self {
            registry,
            read_only,
            config_persistence,
        }
    }
}

pub(crate) async fn list(
    registry: &InstanceRegistry,
    instance_id: &str,
    collection: Collection,
    read: ComponentReadQuery,
) -> Result<Json<ApiResponse<Vec<Value>>>, ErrorResponse> {
    let core = get_instance_or_error(registry, instance_id).await?;
    let definition = exported(&core).await?;
    let exact = read.exact.unwrap_or(false);
    let items = definition
        .section(collection.section())
        .iter()
        .map(|(name, entry)| resource(name, entry, exact))
        .collect();
    Ok(Json(ApiResponse::success(items)))
}

pub(crate) async fn get(
    registry: &InstanceRegistry,
    path: ResourcePath,
    collection: Collection,
    read: ComponentReadQuery,
) -> Result<Json<ApiResponse<Value>>, ErrorResponse> {
    let core = get_instance_or_error(registry, &path.instance_id).await?;
    let definition = exported(&core).await?;
    let (name, entry) =
        find(&definition, collection, &path.id).ok_or_else(|| collection.not_found(&path.id))?;
    Ok(Json(ApiResponse::success(resource(
        &name,
        &entry,
        read.exact.unwrap_or(false),
    ))))
}

pub(crate) async fn create(
    context: Context,
    instance_id: &str,
    collection: Collection,
    query: ComponentWriteQuery,
    body: Value,
) -> Result<(StatusCode, Json<ApiResponse<ComponentChange>>), ErrorResponse> {
    require_writable(
        context.read_only,
        &format!("create {}", collection.segment()),
    )?;
    let core = get_instance_or_error(&context.registry, instance_id).await?;
    let (name, fields) = split_body(body)?;
    let name = name.ok_or_else(|| refused("name", "a new component needs a `name`"))?;
    if let Some(change) = replayed(&core, &query).await? {
        let outcome = outcome(
            &core,
            collection,
            &name,
            change,
            &context.config_persistence,
            false,
        )
        .await?;
        return Ok((StatusCode::CREATED, Json(ApiResponse::success(outcome))));
    }
    let current = exported(&core).await?;
    match owner(&current, &name) {
        Some(section) if section == collection.section() => {
            return Err(ErrorResponse::new(
                error_codes::DUPLICATE_RESOURCE,
                format!(
                    "{} '{name}' already exists; replace it with PUT .../{}/{name}",
                    section_noun(section),
                    collection.segment()
                ),
            ))
        }
        Some(section) => {
            return Err(ErrorResponse::new(
                error_codes::DUPLICATE_RESOURCE,
                format!(
                    "the name '{name}' is already used by {} '{name}'; component names are unique across all component types",
                    section_noun(section)
                ),
            ))
        }
        None => {}
    }
    let change = merge_entry(&core, collection, &name, fields, &query).await?;
    let outcome = outcome(
        &core,
        collection,
        &name,
        change,
        &context.config_persistence,
        false,
    )
    .await?;
    Ok((StatusCode::CREATED, Json(ApiResponse::success(outcome))))
}

/// Replaces (`patch` false) or updates (`patch` true) the component
/// `path.id`. A replacement of a component that does not exist creates it.
pub(crate) async fn replace(
    context: Context,
    path: ResourcePath,
    collection: Collection,
    query: ComponentWriteQuery,
    body: Value,
    patch: bool,
) -> Result<(StatusCode, Json<ApiResponse<ComponentChange>>), ErrorResponse> {
    require_writable(
        context.read_only,
        &format!("change {}", collection.segment()),
    )?;
    let core = get_instance_or_error(&context.registry, &path.instance_id).await?;
    let (body_name, fields) = split_body(body)?;
    let current = exported(&core).await?;
    let existing = find(&current, collection, &path.id);
    let name = existing
        .as_ref()
        .map(|(name, _)| name.clone())
        .unwrap_or_else(|| path.id.clone());
    if let Some(body_name) = body_name.filter(|body_name| body_name != &name) {
        return Err(refused(
            "name",
            format!("the body names `{body_name}`, the path `{name}`; rename a component by removing it and creating the new one"),
        ));
    }
    if let Some(change) = replayed(&core, &query).await? {
        let outcome = outcome(
            &core,
            collection,
            &name,
            change,
            &context.config_persistence,
            false,
        )
        .await?;
        return Ok((StatusCode::OK, Json(ApiResponse::success(outcome))));
    }
    if existing.is_none() {
        if let Some(section) = owner(&current, &name) {
            return Err(ErrorResponse::new(
                error_codes::DUPLICATE_RESOURCE,
                format!(
                    "the name '{name}' is used by {} '{name}'; component names are unique across all component types",
                    section_noun(section)
                ),
            ));
        }
    }
    let fields = if patch {
        let (_, entry) = existing
            .as_ref()
            .ok_or_else(|| collection.not_found(&path.id))?;
        let mut base = entry.clone();
        base.id = None;
        let mut merged = serde_json::to_value(&base)
            .map_err(|error| ErrorResponse::new(error_codes::INTERNAL_ERROR, error.to_string()))?;
        merge_patch(&mut merged, &Value::Object(fields));
        match merged {
            Value::Object(fields) => fields,
            _ => Map::new(),
        }
    } else {
        fields
    };
    let change = merge_entry(&core, collection, &name, fields, &query).await?;
    let status = if existing.is_some() {
        StatusCode::OK
    } else {
        StatusCode::CREATED
    };
    let outcome = outcome(
        &core,
        collection,
        &name,
        change,
        &context.config_persistence,
        false,
    )
    .await?;
    Ok((status, Json(ApiResponse::success(outcome))))
}

pub(crate) async fn remove(
    context: Context,
    path: ResourcePath,
    collection: Collection,
    query: ComponentWriteQuery,
) -> Result<Json<ApiResponse<ComponentChange>>, ErrorResponse> {
    require_writable(
        context.read_only,
        &format!("delete {}", collection.segment()),
    )?;
    if query.replace.unwrap_or(false) || query.restart.unwrap_or(false) {
        return Err(ErrorResponse::new(
            error_codes::INVALID_REQUEST,
            format!(
                "`replace` and `restart` name a component the request keeps; removing {} '{}' keeps none",
                collection.noun(),
                path.id
            ),
        ));
    }
    let core = get_instance_or_error(&context.registry, &path.instance_id).await?;
    if let Some(change) = replayed(&core, &query).await? {
        let outcome = outcome(
            &core,
            collection,
            &path.id,
            change,
            &context.config_persistence,
            true,
        )
        .await?;
        return Ok(Json(ApiResponse::success(outcome)));
    }
    // The definition without the component replaces the current one, at
    // the revision it was exported from.
    let revision = match query.expected_revision {
        Some(revision) => revision,
        None => core.management_status().await?.revision,
    };
    let current = exported(&core).await?;
    let (name, _) =
        find(&current, collection, &path.id).ok_or_else(|| collection.not_found(&path.id))?;
    // The applied definition writes only the IDs its author wrote; every
    // other component keeps its ID by its name. An exact one would make
    // every allocated ID an authored one.
    let mut definition = core
        .export_definition(ExportOptions::authored_ids())
        .await?;
    definition.section_mut(collection.section()).remove(&name);
    let applied = core
        .apply_definition(
            &definition,
            query.options(ApplyMode::Replace, Some(revision), &name),
        )
        .await
        .map_err(|error| {
            let mut response = ErrorResponse::from(error);
            if response.code == error_codes::CONFIGURATION_TRANSITION_REQUIRED {
                response.message = if query.retire.unwrap_or(false) {
                    format!(
                        "Removing {} '{name}' changes the recovery domain of its durable store, which DrasiLib retires only as a whole: the request must remove the store and every component that uses it, from a stopped instance with a durable configuration store. {}",
                        collection.noun(),
                        response.message
                    )
                } else {
                    format!(
                        "Removing {} '{name}' retires recovery state kept in a durable store: repeat the request with `?retire=true`. {}",
                        collection.noun(),
                        response.message
                    )
                };
            }
            response
        })?;
    let outcome = outcome(
        &core,
        collection,
        &name,
        applied.change,
        &context.config_persistence,
        true,
    )
    .await?;
    Ok(Json(ApiResponse::success(outcome)))
}

pub(crate) async fn status(
    registry: &InstanceRegistry,
    path: ResourcePath,
    collection: Collection,
) -> Result<Json<ApiResponse<ComponentRuntimeStatus>>, ErrorResponse> {
    let core = get_instance_or_error(registry, &path.instance_id).await?;
    let definition = exported(&core).await?;
    let (name, entry) =
        find(&definition, collection, &path.id).ok_or_else(|| collection.not_found(&path.id))?;
    let mut status = if let Some(status) = runtime_status(&core)
        .await?
        .into_iter()
        .find(|status| status.name == name)
    {
        status
    } else {
        let desired = core.desired_configuration()?.desired;
        ComponentRuntimeStatus {
            name: name.clone(),
            id: entry.id.as_ref().map(ToString::to_string),
            role: Some(collection.section().role().as_str().to_string()),
            kind: Some(entry.kind.clone()),
            continuous_query: desired.topology.components.iter().any(|component| {
                component.name.as_str() == name
                    && component.role == drasi_lib::ComponentRole::ContinuousModel
                    && component.descriptor.is_continuous_query()
            }),
            status: None,
            error_message: None,
            owner: None,
        }
    };
    if status.error_message.is_none() && matches!(status.status, Some(ComponentStatus::Error)) {
        if let Ok(component) = drasi_lib::ComponentName::try_new(name.as_str()) {
            status.error_message = match collection {
                Collection::Sources => core
                    .get_source_info_by_name(&component)
                    .await
                    .ok()
                    .and_then(|info| info.error_message),
                Collection::ContinuousModels => core
                    .get_continuous_model_info_by_name(&component)
                    .await
                    .ok()
                    .and_then(|info| info.error_message),
                Collection::Reactions => core
                    .get_reaction_info_by_name(&component)
                    .await
                    .ok()
                    .and_then(|info| info.error_message),
                _ => None,
            };
        }
    }
    Ok(Json(ApiResponse::success(status)))
}

/// The running state of every named component of the instance.
pub(crate) async fn runtime_status(
    core: &DrasiLib,
) -> Result<Vec<ComponentRuntimeStatus>, ErrorResponse> {
    let snapshot = core.graph().await?;
    let desired = core.desired_configuration()?.desired;
    let configuration = &desired.configuration;
    let mut statuses: Vec<_> = snapshot
        .nodes
        .iter()
        .filter_map(|node| {
            let name = node.name.as_ref()?;
            let id = match &node.id {
                drasi_lib::graph::GraphEntityId::Component(id) => Some(id),
                _ => None,
            };
            Some(ComponentRuntimeStatus {
                name: name.to_string(),
                id: id.map(ToString::to_string),
                role: node.role.map(|role| role.as_str().to_string()),
                kind: node.kind.as_ref().map(ToString::to_string),
                continuous_query: desired.topology.components.iter().any(|component| {
                    Some(component.descriptor.id()) == id
                        && component.role == drasi_lib::ComponentRole::ContinuousModel
                        && component.descriptor.is_continuous_query()
                }),
                status: Some(node.status),
                error_message: None,
                owner: id.and_then(|id| configuration.owner(id)).map(str::to_owned),
            })
        })
        .collect();
    statuses.sort_by(|left, right| left.name.cmp(&right.name));
    Ok(statuses)
}

/// Applies an RFC 7386 JSON merge patch: `null` removes a key, an object
/// merges, anything else replaces.
fn merge_patch(target: &mut Value, patch: &Value) {
    let Value::Object(patch) = patch else {
        *target = patch.clone();
        return;
    };
    if !target.is_object() {
        *target = Value::Object(Map::new());
    }
    if let Value::Object(target) = target {
        for (key, value) in patch {
            if value.is_null() {
                target.remove(key);
            } else {
                merge_patch(target.entry(key.clone()).or_insert(Value::Null), value);
            }
        }
    }
}

macro_rules! component_collection {
    (
        collection = $collection:expr,
        tag = $tag:literal,
        noun = $noun:literal,
        list_path = $list_path:literal,
        item_path = $item_path:literal,
        status_path = $status_path:literal,
        list = $list:ident,
        create = $create:ident,
        get = $get:ident,
        replace = $replace:ident,
        update = $update:ident,
        delete = $delete:ident,
        status = $status:ident $(,)?
    ) => {
        #[doc = concat!("List the instance's ", $noun, "s\n\nEach item is one ", $noun, ": its `name` and its definition entry, as written in a definition.")]
        #[utoipa::path(
            get,
            path = $list_path,
            params(("instanceId" = String, Path, description = "DrasiLib instance ID"), ComponentReadQuery),
            responses((status = 200, description = "The components", body = ApiResponse), (status = 404, description = "Instance not found", body = ErrorResponse)),
            tag = $tag
        )]
        pub async fn $list(
            Extension(registry): Extension<InstanceRegistry>,
            Path(InstancePath { instance_id }): Path<InstancePath>,
            Query(read): Query<ComponentReadQuery>,
        ) -> Result<Json<ApiResponse<Vec<Value>>>, ErrorResponse> {
            list(&registry, &instance_id, $collection, read).await
        }

        #[doc = concat!("Create a ", $noun, "\n\nThe body (JSON or YAML) is the new ", $noun, ": its `name` and its definition entry. It is merged into the instance's definition, so the instance records it as a configuration change; the response carries the revision, the change and the ", $noun, " as stored.")]
        #[utoipa::path(
            post,
            path = $list_path,
            params(("instanceId" = String, Path, description = "DrasiLib instance ID"), ComponentWriteQuery),
            request_body(content = Object, description = "The component: `name` and its definition entry"),
            responses(
                (status = 201, description = "Created", body = ApiResponse),
                (status = 400, description = "Invalid component; `issues` locates each problem", body = ErrorResponse),
                (status = 409, description = "The name is taken, or the revision is not the expected one", body = ErrorResponse),
            ),
            tag = $tag
        )]
        pub async fn $create(
            Extension(registry): Extension<InstanceRegistry>,
            Extension(read_only): Extension<Arc<bool>>,
            Extension(config_persistence): Extension<Option<Arc<ConfigPersistence>>>,
            Path(InstancePath { instance_id }): Path<InstancePath>,
            Query(query): Query<ComponentWriteQuery>,
            ConfigBody(body): ConfigBody<Value>,
        ) -> Result<(StatusCode, Json<ApiResponse<ComponentChange>>), ErrorResponse> {
            let context = Context::new(registry, *read_only, config_persistence);
            create(context, &instance_id, $collection, query, body).await
        }

        #[doc = concat!("Get a ", $noun, " by name or UUID\n\nReturns the ", $noun, "'s `name` and definition entry, in the format a create or replace takes.")]
        #[utoipa::path(
            get,
            path = $item_path,
            params(("instanceId" = String, Path, description = "DrasiLib instance ID"), ("id" = String, Path, description = "Name or UUID"), ComponentReadQuery),
            responses((status = 200, description = "The component", body = ApiResponse), (status = 404, description = "Not found", body = ErrorResponse)),
            tag = $tag
        )]
        pub async fn $get(
            Extension(registry): Extension<InstanceRegistry>,
            Path(path): Path<ResourcePath>,
            Query(read): Query<ComponentReadQuery>,
        ) -> Result<Json<ApiResponse<Value>>, ErrorResponse> {
            get(&registry, path, $collection, read).await
        }

        #[doc = concat!("Replace a ", $noun, "\n\nThe body is the ", $noun, "'s whole definition entry (its `name` is optional and must match the path): a field it omits takes its default. A ", $noun, " that does not exist is created. Changing `kind` replaces the component, erasing everything the old one held.")]
        #[utoipa::path(
            put,
            path = $item_path,
            params(("instanceId" = String, Path, description = "DrasiLib instance ID"), ("id" = String, Path, description = "Name or UUID"), ComponentWriteQuery),
            request_body(content = Object, description = "The component's definition entry"),
            responses(
                (status = 200, description = "Replaced", body = ApiResponse),
                (status = 201, description = "Created", body = ApiResponse),
                (status = 400, description = "Invalid component; `issues` locates each problem", body = ErrorResponse),
                (status = 409, description = "Revision or name conflict", body = ErrorResponse),
            ),
            tag = $tag
        )]
        pub async fn $replace(
            Extension(registry): Extension<InstanceRegistry>,
            Extension(read_only): Extension<Arc<bool>>,
            Extension(config_persistence): Extension<Option<Arc<ConfigPersistence>>>,
            Path(path): Path<ResourcePath>,
            Query(query): Query<ComponentWriteQuery>,
            ConfigBody(body): ConfigBody<Value>,
        ) -> Result<(StatusCode, Json<ApiResponse<ComponentChange>>), ErrorResponse> {
            let context = Context::new(registry, *read_only, config_persistence);
            replace(context, path, $collection, query, body, false).await
        }

        #[doc = concat!("Update a ", $noun, "\n\nThe body is a JSON merge patch (RFC 7386) of the ", $noun, "'s definition entry: the keys it gives replace the current ones, objects merge, and `null` removes a key. The result replaces the entry.")]
        #[utoipa::path(
            patch,
            path = $item_path,
            params(("instanceId" = String, Path, description = "DrasiLib instance ID"), ("id" = String, Path, description = "Name or UUID"), ComponentWriteQuery),
            request_body(content = Object, description = "A merge patch of the definition entry"),
            responses(
                (status = 200, description = "Updated", body = ApiResponse),
                (status = 400, description = "Invalid component; `issues` locates each problem", body = ErrorResponse),
                (status = 404, description = "Not found", body = ErrorResponse),
                (status = 409, description = "Revision conflict", body = ErrorResponse),
            ),
            tag = $tag
        )]
        pub async fn $update(
            Extension(registry): Extension<InstanceRegistry>,
            Extension(read_only): Extension<Arc<bool>>,
            Extension(config_persistence): Extension<Option<Arc<ConfigPersistence>>>,
            Path(path): Path<ResourcePath>,
            Query(query): Query<ComponentWriteQuery>,
            ConfigBody(body): ConfigBody<Value>,
        ) -> Result<(StatusCode, Json<ApiResponse<ComponentChange>>), ErrorResponse> {
            let context = Context::new(registry, *read_only, config_persistence);
            replace(context, path, $collection, query, body, true).await
        }

        #[doc = concat!("Remove a ", $noun, "\n\nApplies the instance's definition without the ", $noun, ", erasing everything it holds. A ", $noun, " whose recovery state is durable needs `retire=true`; without it the request is refused and says what is missing. A ", $noun, " other components read is refused, each reader listed.")]
        #[utoipa::path(
            delete,
            path = $item_path,
            params(("instanceId" = String, Path, description = "DrasiLib instance ID"), ("id" = String, Path, description = "Name or UUID"), ComponentWriteQuery),
            responses(
                (status = 200, description = "Removed", body = ApiResponse),
                (status = 400, description = "Refused; `issues` lists what needs a decision or still uses the component", body = ErrorResponse),
                (status = 404, description = "Not found", body = ErrorResponse),
                (status = 409, description = "Revision conflict", body = ErrorResponse),
            ),
            tag = $tag
        )]
        pub async fn $delete(
            Extension(registry): Extension<InstanceRegistry>,
            Extension(read_only): Extension<Arc<bool>>,
            Extension(config_persistence): Extension<Option<Arc<ConfigPersistence>>>,
            Path(path): Path<ResourcePath>,
            Query(query): Query<ComponentWriteQuery>,
        ) -> Result<Json<ApiResponse<ComponentChange>>, ErrorResponse> {
            let context = Context::new(registry, *read_only, config_persistence);
            remove(context, path, $collection, query).await
        }

        #[doc = concat!("Get a ", $noun, "'s running state")]
        #[utoipa::path(
            get,
            path = $status_path,
            params(("instanceId" = String, Path, description = "DrasiLib instance ID"), ("id" = String, Path, description = "Name or UUID")),
            responses((status = 200, description = "Its status", body = ApiResponse), (status = 404, description = "Not found", body = ErrorResponse)),
            tag = $tag
        )]
        pub async fn $status(
            Extension(registry): Extension<InstanceRegistry>,
            Path(path): Path<ResourcePath>,
        ) -> Result<Json<ApiResponse<ComponentRuntimeStatus>>, ErrorResponse> {
            status(&registry, path, $collection).await
        }
    };
}

component_collection!(
    collection = Collection::Sources,
    tag = "Sources",
    noun = "source",
    list_path = "/api/v1/instances/{instanceId}/sources",
    item_path = "/api/v1/instances/{instanceId}/sources/{id}",
    status_path = "/api/v1/instances/{instanceId}/sources/{id}/status",
    list = list_sources,
    create = create_source,
    get = get_source,
    replace = replace_source,
    update = update_source,
    delete = delete_source,
    status = get_source_status,
);

component_collection!(
    collection = Collection::ContinuousModels,
    tag = "Continuous models",
    noun = "continuous model",
    list_path = "/api/v1/instances/{instanceId}/continuous-models",
    item_path = "/api/v1/instances/{instanceId}/continuous-models/{id}",
    status_path = "/api/v1/instances/{instanceId}/continuous-models/{id}/status",
    list = list_continuous_models,
    create = create_continuous_model,
    get = get_continuous_model,
    replace = replace_continuous_model,
    update = update_continuous_model,
    delete = delete_continuous_model,
    status = get_continuous_model_status,
);

component_collection!(
    collection = Collection::Reactions,
    tag = "Reactions",
    noun = "reaction",
    list_path = "/api/v1/instances/{instanceId}/reactions",
    item_path = "/api/v1/instances/{instanceId}/reactions/{id}",
    status_path = "/api/v1/instances/{instanceId}/reactions/{id}/status",
    list = list_reactions,
    create = create_reaction,
    get = get_reaction,
    replace = replace_reaction,
    update = update_reaction,
    delete = delete_reaction,
    status = get_reaction_status,
);

component_collection!(
    collection = Collection::BootstrapProviders,
    tag = "Bootstrap providers",
    noun = "bootstrap provider",
    list_path = "/api/v1/instances/{instanceId}/bootstrap-providers",
    item_path = "/api/v1/instances/{instanceId}/bootstrap-providers/{id}",
    status_path = "/api/v1/instances/{instanceId}/bootstrap-providers/{id}/status",
    list = list_bootstrap_providers,
    create = create_bootstrap_provider,
    get = get_bootstrap_provider,
    replace = replace_bootstrap_provider,
    update = update_bootstrap_provider,
    delete = delete_bootstrap_provider,
    status = get_bootstrap_provider_status,
);

component_collection!(
    collection = Collection::Services,
    tag = "Services",
    noun = "service",
    list_path = "/api/v1/instances/{instanceId}/services",
    item_path = "/api/v1/instances/{instanceId}/services/{id}",
    status_path = "/api/v1/instances/{instanceId}/services/{id}/status",
    list = list_services,
    create = create_service,
    get = get_service,
    replace = replace_service,
    update = update_service,
    delete = delete_service,
    status = get_service_status,
);

#[cfg(test)]
mod tests {
    use super::merge_patch;
    use serde_json::json;
    use utoipa::OpenApi;

    #[test]
    fn the_openapi_document_has_every_collection_route() {
        let document = serde_json::to_value(crate::api::ApiDocV1::openapi()).unwrap();
        for collection in [
            "sources",
            "continuous-models",
            "reactions",
            "bootstrap-providers",
            "services",
        ] {
            let base = format!("/api/v1/instances/{{instanceId}}/{collection}");
            let list = &document["paths"][&base];
            let item = &document["paths"][format!("{base}/{{id}}")];
            assert!(
                list["get"].is_object() && list["post"].is_object(),
                "{base}"
            );
            for method in ["get", "put", "patch", "delete"] {
                assert!(item[method].is_object(), "{method} {base}/{{id}}");
            }
            assert!(document["paths"][format!("{base}/{{id}}/status")]["get"].is_object());
            for action in ["start", "stop"] {
                assert!(
                    document["paths"][format!("{base}/{{id}}/{action}")]["post"].is_object(),
                    "{base}/{{id}}/{action}"
                );
            }
            for read in ["events", "events/stream", "logs", "logs/stream"] {
                assert!(
                    document["paths"][format!("{base}/{{id}}/{read}")]["get"].is_object(),
                    "{base}/{{id}}/{read}"
                );
            }
        }
        for removed in ["queries", "transformers"] {
            assert!(document["paths"]
                .as_object()
                .unwrap()
                .keys()
                .all(|path| !path.contains(&format!("/{removed}"))));
        }
        assert!(
            document["paths"]["/api/v1/instances/{instanceId}/sources/{id}/push"]["post"]
                .is_object()
        );
    }

    #[test]
    fn a_merge_patch_merges_objects_replaces_values_and_removes_nulls() {
        let mut entry = json!({"kind": "k", "config": {"a": 1, "b": {"c": 2}}, "inputs": ["x"]});
        merge_patch(
            &mut entry,
            &json!({"config": {"a": null, "b": {"d": 3}}, "inputs": ["y"]}),
        );
        assert_eq!(
            entry,
            json!({"kind": "k", "config": {"b": {"c": 2, "d": 3}}, "inputs": ["y"]})
        );
    }
}
