use anyhow::{ensure, Context, Result};
use axum::{
    extract::State,
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use drasi_host_sdk::{management::HostManagementResources, plugins::PluginLibrary};
use drasi_lib::definition::{GraphDefinition, GraphDefinitionExt};
use drasi_lib::graph::{ComponentId, ControlError, ControlNotification};
use drasi_lib::{ComponentName, ComponentStatus, DrasiLib};
use drasi_server::{instance_registry::InstanceRegistry, InstanceHost, PluginRegistry};
use gpu_native::{
    inputs::{
        self, BootstrapBoundary, QueryBootstrapRow, QueryBootstrapWatermark, DATABASE_QUERIES,
    },
    lifecycle::RUNTIME_OBSERVATION,
    RuntimeComponent, RuntimeObservation,
};
use serde::Deserialize;
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc,
    },
    time::Duration,
};
use tokio::sync::{watch, Mutex, RwLock};
use uuid::Uuid;

mod database;
mod diagnostics;
mod results;

use results::Results;

const INSTANCE: &str = "gpu-demo";
/// The lab's graph (`shared/gpu-demo.yaml`).
const DEFINITION: &str = include_str!("../../shared/gpu-demo.yaml");
/// The runtime's own reaction over the queries it reads.
const RESULTS: &str = "gpu-runtime-results";
/// The queries the runtime reads: the database query it bootstraps the
/// configuration from, the scheduling context and the readiness evidence.
const READ: [&str; 8] = [
    inputs::DATABASE_QUERY,
    "runtime-context",
    "ui-placements",
    "ui-policy",
    "ui-resilience",
    "ui-decisions",
    "ui-workloads",
    "ui-status",
];

fn env(name: &str) -> Result<String> {
    let value = std::env::var(name).with_context(|| format!("{name} is required"))?;
    ensure!(!value.trim().is_empty(), "{name} is empty");
    Ok(value)
}

fn env_or(name: &str, default: &str) -> Result<String> {
    match std::env::var(name) {
        Ok(value) => {
            ensure!(!value.trim().is_empty(), "{name} is empty");
            Ok(value)
        }
        Err(std::env::VarError::NotPresent) => Ok(default.into()),
        Err(error) => Err(error).with_context(|| format!("{name} is not valid Unicode")),
    }
}

fn env_port(name: &str, default: &str) -> Result<u16> {
    let value = env_or(name, default)?;
    let port = value
        .parse()
        .with_context(|| format!("{name} must be a valid TCP port"))?;
    ensure!(port > 0, "{name} must be nonzero");
    Ok(port)
}
fn id(value: &str) -> Result<ComponentId> {
    Ok(ComponentId::try_new(gpu_contracts::component_id(value))?)
}
fn name(value: &str) -> Result<ComponentName> {
    Ok(ComponentName::try_new(value)?)
}

/// The query plugin's middleware with the lab's PostgreSQL JSON decoding.
fn middleware() -> Arc<drasi_core::middleware::MiddlewareTypeRegistry> {
    let standard = drasi_transformer_query::default_middleware_registry();
    let mut registry = drasi_core::middleware::MiddlewareTypeRegistry::new();
    for kind in standard.kinds() {
        if let Some(factory) = standard.get(kind) {
            registry.register(factory);
        }
    }
    registry.register(Arc::new(gpu_native::postgres::PostgresJsonFactory));
    Arc::new(registry)
}

/// The plugins the lab's graph names, linked statically, and the RocksDB
/// store.
fn plugins() -> Result<PluginRegistry> {
    let mut plugins = PluginRegistry::new();
    drasi_server::register_core_plugins(&mut plugins)?;
    for definition in [
        gpu_native::plugin(),
        drasi_transformer_query::plugin_with_middleware_registry(middleware()),
        drasi_transformer_policy::plugin(),
        drasi_transformer_optimization::plugin(),
        drasi_source_postgres::plugin(),
        drasi_bootstrap_postgres::plugin(),
        drasi_reaction_sse::plugin(),
    ] {
        plugins.register_plugin(PluginLibrary::from_definition(definition?)?)?;
    }
    Ok(plugins)
}

/// The queries of `definition`.
fn queries_of(definition: &Value) -> Result<Vec<String>> {
    Ok(definition["transformers"]
        .as_object()
        .context("the definition has no transformers")?
        .iter()
        .filter(|(_, entry)| entry["kind"] == "drasi.query/indexed")
        .map(|(name, _)| name.clone())
        .collect())
}

/// The lab's graph with the enabled diagnostics.
fn graph() -> Result<Value> {
    let mut definition: Value = serde_yaml::from_str(DEFINITION)?;
    diagnostics::extend(&mut definition)?;
    Ok(definition)
}

/// Every query the runtime runs: its results reaction reads them all, for its
/// readiness checks and the operators' `/internal/queries`.
fn queries() -> Result<Vec<String>> {
    queries_of(&graph()?)
}

/// The instance's definition: the lab's graph with the enabled diagnostics,
/// and the runtime's results reaction.
fn definition() -> Result<GraphDefinition> {
    let mut definition = graph()?;
    let inputs = queries_of(&definition)?;
    definition["reactions"][RESULTS] =
        json!({"kind": "application", "completion": "handled", "inputs": inputs});
    Ok(GraphDefinition::from_yaml(&serde_json::to_string(
        &definition,
    )?)?)
}

struct Active {
    core: Arc<DrasiLib>,
    results: Results,
    stop: watch::Sender<bool>,
    observer: tokio::task::JoinHandle<Result<()>>,
}
struct Runtime {
    registry: InstanceRegistry,
    plugins: Arc<RwLock<PluginRegistry>>,
    active: Mutex<Option<Active>>,
    view: RwLock<Value>,
    sequence: AtomicU64,
    token: String,
    host: String,
    pg_port: u16,
    password: String,
}

impl Runtime {
    /// Builds the instance from its definition. The plan writer's token,
    /// the replication password and the other settings of the run are
    /// environment references the host's resolver reads.
    async fn construct(&self) -> Result<(Arc<DrasiLib>, Results)> {
        let results = Results::default();
        let plugins = self.plugins.read().await;
        let builder = DrasiLib::builder()
            .with_component_factories(plugins.factory_registry()?)
            .with_provider_registry(plugins.provider_registry()?.definition_registry()?)
            .with_management_resources(Arc::new(HostManagementResources::new(
                &plugins,
                middleware(),
            )?))
            .with_definition(definition()?)
            .with_application_component(RESULTS, results.constructor());
        let core = diagnostics::supply(builder)?.build().await?;
        Ok((Arc::new(core), results))
    }

    async fn start(
        self: &Arc<Self>,
        scenario: Option<String>,
        expected_plan: Option<Uuid>,
    ) -> Result<()> {
        ensure!(
            scenario
                .as_ref()
                .is_none_or(|name| gpu_contracts::fixtures::NAMES.contains(&name.as_str())),
            "unknown scenario"
        );
        let mut active = self.active.lock().await;
        ensure!(active.is_none(), "runtime is already started");
        *self.view.write().await = json!({"ready":false,"state":"starting","scenario":scenario});
        let (core, results) = self.construct().await?;
        self.registry
            .add(INSTANCE.into(), core.clone())
            .await
            .map_err(anyhow::Error::msg)?;
        let epoch = Uuid::new_v4();
        let (stop, stopped) = watch::channel(false);
        let runtime = self.clone();
        let owned = core.clone();
        let read = results.clone();
        let observer = tokio::spawn(async move {
            let result = runtime
                .observe(owned, read, epoch, scenario, expected_plan, stopped)
                .await;
            if let Err(error) = &result {
                tracing::error!("GPU runtime failed: {error:#}");
                *runtime.view.write().await =
                    json!({"ready":false,"state":"error","detail":format!("{error:#}")});
            }
            result
        });
        *active = Some(Active {
            core,
            results,
            stop,
            observer,
        });
        Ok(())
    }

    async fn observe(
        &self,
        core: Arc<DrasiLib>,
        results: Results,
        epoch: Uuid,
        requested_scenario: Option<String>,
        expected_plan: Option<Uuid>,
        mut stop: watch::Receiver<bool>,
    ) -> Result<()> {
        core.start().await?;
        for query in READ {
            tokio::time::timeout(
                Duration::from_secs(120),
                core.component_by_name(&name(query)?)?.wait_started(),
            )
            .await??;
        }
        let mut queries = BTreeMap::new();
        let mut scenario = None;
        for query in DATABASE_QUERIES {
            // The query's rows must match a read-only snapshot of the database
            // before the configuration starts from them.
            let current = tokio::time::timeout(Duration::from_secs(120), async {
                loop {
                    let database = database::current_snapshot(&self.host, self.pg_port, &self.password, epoch).await.context("reading the current database snapshot")?;
                    let current = results.rows(query)?;
                    if let [(_, row)] = current.signed()?.as_slice() {
                        let records = row["records"].as_array().context("configuration records missing")?;
                        let tables = inputs::partition_records(records).context("partitioning configuration records")?;
                        let plans = &tables["input-plan"];
                        ensure!(plans.len() == 1, "configuration requires exactly one fleet plan");
                        let observed = inputs::DatabaseSnapshot::from_records(epoch, records).context("decoding configuration records")?;
                        if serde_json::to_value(&database)? == serde_json::to_value(&observed)?
                            && expected_plan.is_none_or(|expected| plans[0]["decision_id"] == expected.to_string()) {
                            break Ok::<_, anyhow::Error>(current);
                        }
                    }
                    tokio::select! {
                        changed = stop.changed() => { changed?; ensure!(!*stop.borrow(), "GPU bootstrap cancelled"); }
                        _ = tokio::time::sleep(Duration::from_millis(25)) => {}
                    }
                }
            }).await.context("configuration query did not catch up to the current database snapshot")??;
            let mut rows = Vec::new();
            for (signature, row) in current.signed()? {
                ensure!(
                    row.as_object().is_some_and(|row| row.len() == 1),
                    "unexpected database query snapshot columns"
                );
                rows.push(QueryBootstrapRow {
                    signature,
                    records: serde_json::from_value(row["records"].clone())?,
                });
            }
            let records = rows[0].records.clone();
            let tables = inputs::partition_records(&records)?;
            scenario = Some(
                tables["input-plan"][0]["decision_details"]["scenario"]
                    .as_str()
                    .context("saved plan starting scenario is missing")?
                    .to_owned(),
            );
            queries.insert(
                query.into(),
                QueryBootstrapWatermark {
                    sequence: current.sequence,
                    row_count: rows.len(),
                    rows: Some(rows),
                },
            );
        }
        let scenario = scenario.context("starting scenario was not observed")?;
        ensure!(
            gpu_contracts::fixtures::NAMES.contains(&scenario.as_str()),
            "saved starting scenario is invalid"
        );
        ensure!(
            requested_scenario
                .as_ref()
                .is_none_or(|expected| expected == &scenario),
            "saved and requested starting scenarios differ"
        );
        // The boundary travels to the configuration over the database query's
        // control channel, as notifications from that query.
        let control = core
            .component_by_name(&name(inputs::DATABASE_QUERY)?)?
            .control()?;
        let notifications =
            gpu_native::bootstrap::notifications(&BootstrapBoundary { epoch, queries })?;
        let max_wire_bytes = notifications
            .iter()
            .map(|(kind, payload)| gpu_native::bootstrap::notification_bytes(kind, payload))
            .collect::<anyhow::Result<Vec<_>>>()?
            .into_iter()
            .max()
            .context("GPU bootstrap produced no notifications")?;
        tracing::info!(
            messages = notifications.len(),
            max_wire_bytes,
            "GPU database bootstrap transport prepared"
        );
        let target = id("configuration")?;
        tokio::time::timeout(Duration::from_secs(10), async {
            for (kind, payload) in notifications {
                loop {
                    ensure!(!*stop.borrow(), "GPU bootstrap cancelled");
                    match control.notify_neighbor(&target, ControlNotification::Custom {
                        kind: kind.clone(), payload: payload.clone(),
                    }) {
                        Ok(()) => break,
                        Err(ControlError::QueueFull { .. }) => tokio::select! {
                            changed = stop.changed() => { changed?; anyhow::bail!("GPU bootstrap cancelled"); }
                            _ = tokio::time::sleep(Duration::from_millis(10)) => {}
                        },
                        Err(error) => return Err(error.into()),
                    }
                }
            }
            Ok::<(), anyhow::Error>(())
        }).await.context("GPU bootstrap delivery timed out")??;
        let graph = core.graph_control()?;
        let required: BTreeSet<String> = graph
            .observed()
            .components
            .keys()
            .map(ToString::to_string)
            .collect();
        let status = id("runtime-status")?;
        let mut previous = None;
        let mut interval = tokio::time::interval(Duration::from_millis(100));
        loop {
            tokio::select! {
                changed = stop.changed() => { changed?; if *stop.borrow() { break; } }
                _ = interval.tick() => {
                    let observed = graph.observed();
                    let components = observed.components.iter().map(|(id, value)| RuntimeComponent {
                        component_id: id.to_string(), status: format!("{:?}", value.lifecycle).to_lowercase(),
                        error: value.failure.as_ref().map(|failure| failure.cause.to_string()),
                    }).collect();
                    let source_ready = core.get_source_status_by_name(&name("postgres")?).await? == ComponentStatus::Running;
                    let context = results.rows("runtime-context")?.values();
                    ensure!(context.len() <= 1, "multiple scheduling contexts");
                    let current = context.first().filter(|row| row["current"] == true);
                    let mut observation = RuntimeObservation {
                        sequence: 1, observation_epoch: epoch, scenario: scenario.clone(),
                        scheduling_signature: current.and_then(|row| row["scheduling_signature"].as_str()).unwrap_or("").into(),
                        policy_signature: current.and_then(|row| row["policy_signature"].as_str()).unwrap_or("").into(),
                        source_bootstrap_complete: source_ready,
                        query_bootstrap_complete: true,
                        query_results_current: false,
                        reset_in_progress: false,
                        detail: if source_ready { "Live graph and query bootstrap observed" } else { "PostgreSQL source is unavailable" }.into(),
                        required_components: required.clone(), components,
                    };
                    if let Some(context) = current {
                        let mut snapshots = BTreeMap::new();
                        for query in ["ui-placements", "ui-policy", "ui-resilience", "ui-decisions", "ui-workloads"] {
                            snapshots.insert(query, results.rows(query)?.values());
                        }
                        let replicas = context["required_replicas"].as_u64().context("missing required replica count")?;
                        observation.query_results_current = observation.projections_current(replicas, &snapshots)?;
                    }
                    if source_ready && !observation.query_results_current {
                        observation.detail = "Waiting for current policy, placement, enforcement and resilience query results".into();
                    }
                    if previous.as_ref() != Some(&observation) {
                        previous = Some(observation.clone());
                        observation.sequence = self.sequence.fetch_add(1, Ordering::SeqCst) + 1;
                        control.notify_neighbor(&status, ControlNotification::Custom {
                            kind: RUNTIME_OBSERVATION.into(), payload: json!(observation),
                        })?;
                    }
                    let status = results.rows("ui-status")?.values();
                    ensure!(status.len() <= 1, "multiple readiness records");
                    // The fixed native input path publishes complete transactional policy context,
                    // not an atomic transaction across downstream effects or GPU execution.
                    *self.view.write().await = json!({
                        "ready": status.first().is_some_and(|row| row["scenario_ready"] == true),
                        "state": "running", "scenario":scenario, "observation_epoch":epoch,
                        "status":status.first(), "transaction_completion":"supported",
                    });
                }
            }
        }
        Ok(())
    }

    async fn stop(&self) -> Result<()> {
        let mut active = self.active.lock().await;
        let Some(current) = active.as_mut() else {
            return Ok(());
        };
        *self.view.write().await = json!({"ready":false,"state":"stopping"});
        current.stop.send_replace(true);
        core_shutdown(&current.core).await?;
        if !current.observer.is_finished() {
            current.observer.abort();
        }
        let current = active.take().context("active runtime disappeared")?;
        match current.observer.await {
            Ok(Ok(())) => {}
            Ok(Err(error)) => tracing::warn!("Stopped failed runtime observer: {error:#}"),
            Err(error) if error.is_cancelled() => {}
            Err(error) => return Err(error.into()),
        }
        self.registry.remove(INSTANCE).await;
        *self.view.write().await = json!({"ready":false,"state":"stopped"});
        Ok(())
    }
}

async fn core_shutdown(core: &DrasiLib) -> Result<()> {
    tokio::time::timeout(Duration::from_secs(60), core.shutdown()).await??;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The runtime's definition, with its results reaction and the
    /// diagnostics, compiles against the plugins it links.
    #[test]
    fn the_runtime_definition_compiles_with_its_plugins_and_diagnostics() -> Result<()> {
        use drasi_lib::definition::{compile, CompileContext};
        std::env::set_var("GPU_LAB_DIAGNOSTICS", "1");
        std::env::set_var("GPU_LAB_LOG_QUERIES", "*");
        let definition = definition()?;
        std::env::remove_var("GPU_LAB_DIAGNOSTICS");
        std::env::remove_var("GPU_LAB_LOG_QUERIES");
        let plugins = plugins()?;
        let factories = plugins.factory_registry()?;
        let providers = plugins.provider_registry()?.definition_registry()?;
        let applications = BTreeSet::from([
            RESULTS.to_owned(),
            diagnostics::RECORDER.to_owned(),
            diagnostics::QUERY_LOG.to_owned(),
        ]);
        compile(
            &definition,
            &CompileContext::new(&factories, INSTANCE)
                .with_provider_registry(&providers)
                .with_application_components(&applications),
        )
        .map_err(|error| anyhow::anyhow!("{error:?}"))?;
        Ok(())
    }
}

fn authorized(runtime: &Runtime, headers: &HeaderMap) -> Result<()> {
    ensure!(
        headers
            .get("authorization")
            .and_then(|value| value.to_str().ok())
            == Some(format!("Bearer {}", runtime.token).as_str()),
        "runtime authorization failed"
    );
    Ok(())
}
fn failure(error: anyhow::Error) -> Response {
    tracing::error!("Runtime request failed: {error:#}");
    (
        StatusCode::SERVICE_UNAVAILABLE,
        Json(json!({"error":format!("{error:#}")})),
    )
        .into_response()
}
async fn health(State(runtime): State<Arc<Runtime>>) -> Response {
    let view = runtime.view.read().await.clone();
    let code = if view["ready"] == true {
        StatusCode::OK
    } else {
        StatusCode::SERVICE_UNAVAILABLE
    };
    (code, Json(view)).into_response()
}

async fn diagnostic_metrics(State(runtime): State<Arc<Runtime>>, headers: HeaderMap) -> Response {
    let result: Result<Value> = async {
        ensure!(diagnostics::enabled()?, "diagnostics are disabled");
        authorized(&runtime, &headers)?;
        let active = runtime.active.lock().await;
        let core = &active.as_ref().context("runtime is stopped")?.core;
        let mut queries = BTreeMap::new();
        for query in gpu_contracts::UI_QUERIES.into_iter().chain(diagnostics::QUERIES) {
            let m = core.get_query_output_metrics_by_name(&name(query)?).await?;
            queries.insert(query, json!({
                "outbox_size":m.outbox_size,
                "outbox_earliest_seq":m.outbox_earliest_seq.to_string(),
                "outbox_latest_seq":m.outbox_latest_seq.to_string(),
                "result_seq_advances":m.result_seq_advances.to_string(),
                "live_results_count":m.live_results_count,
                "outer_transaction_duration_ns_last":m.outer_transaction_duration_ns_last.to_string(),
                "outer_transaction_duration_ns_max":m.outer_transaction_duration_ns_max.to_string(),
            }));
        }
        Ok(json!({"observed_at_ms":chrono::Utc::now().timestamp_millis(),"queries":queries,
            "scope":"Native query output metrics; outbox size is not input queue depth."}))
    }.await;
    match result {
        Ok(value) => Json(value).into_response(),
        Err(error) => failure(error),
    }
}
/// The current rows of one query, as the runtime's results reaction holds
/// them.
async fn query_rows(
    State(runtime): State<Arc<Runtime>>,
    headers: HeaderMap,
    axum::extract::Path(query): axum::extract::Path<String>,
) -> Response {
    if let Err(error) = authorized(&runtime, &headers) {
        return (StatusCode::UNAUTHORIZED, error.to_string()).into_response();
    }
    match queries() {
        Ok(queries) if queries.contains(&query) => {}
        Ok(_) => {
            return (
                StatusCode::NOT_FOUND,
                Json(json!({"error":"no such query"})),
            )
                .into_response()
        }
        Err(error) => return failure(error),
    }
    let result: Result<Value> = async {
        let active = runtime.active.lock().await;
        let rows = active
            .as_ref()
            .context("runtime is stopped")?
            .results
            .rows(&query)?;
        Ok(json!({"sequence": rows.sequence.to_string(), "rows": rows.values()}))
    }
    .await;
    match result {
        Ok(value) => Json(value).into_response(),
        Err(error) => failure(error),
    }
}

async fn stop(State(runtime): State<Arc<Runtime>>, headers: HeaderMap) -> Response {
    if let Err(error) = authorized(&runtime, &headers) {
        return (StatusCode::UNAUTHORIZED, error.to_string()).into_response();
    }
    match runtime.stop().await {
        Ok(()) => Json(json!({"state":"stopped"})).into_response(),
        Err(error) => failure(error),
    }
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Start {
    scenario: String,
    #[serde(default)]
    expected_plan: Option<Uuid>,
}
async fn start(
    State(runtime): State<Arc<Runtime>>,
    headers: HeaderMap,
    Json(input): Json<Start>,
) -> Response {
    if let Err(error) = authorized(&runtime, &headers) {
        return (StatusCode::UNAUTHORIZED, error.to_string()).into_response();
    }
    match runtime
        .start(Some(input.scenario), input.expected_plan)
        .await
    {
        Ok(()) => Json(json!({"state":"starting"})).into_response(),
        Err(error) => failure(error),
    }
}

#[tokio::main]
async fn main() -> Result<()> {
    tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
        .init();
    ensure!(
        drasi_server::ui_assets::has_embedded_ui(),
        "Drasi Server UI assets are missing. Build drasi-server/ui before compiling gpu-runtime, or use ./demo build drasi."
    );
    let plugins = Arc::new(RwLock::new(plugins()?));
    let runtime = Arc::new(Runtime {
        registry: InstanceRegistry::new(),
        plugins: plugins.clone(),
        active: Mutex::new(None),
        view: RwLock::new(json!({"ready":false,"state":"starting"})),
        sequence: AtomicU64::new(0),
        token: env("INTERNAL_TOKEN")?,
        host: env("PGHOST")?,
        pg_port: env_port("PGPORT", "5432")?,
        password: env("REPLICATION_PASSWORD")?,
    });
    // The definition reads these from the environment; check them up front.
    for variable in ["GPU_STATE_DIR", "PLAN_ENDPOINT"] {
        env(variable)?;
    }
    let api = drasi_server::api::v1::routes::build_v1_router(
        runtime.registry.clone(),
        Arc::new(true),
        None,
        InstanceHost::new(plugins, Default::default()),
    );
    let mut app = Router::new()
        .route("/health/ready", get(health))
        .route("/internal/runtime/stop", post(stop))
        .route("/internal/runtime/start", post(start))
        .route("/internal/queries/:query", get(query_rows));
    if diagnostics::enabled()? {
        app = app.route("/internal/diagnostics/metrics", get(diagnostic_metrics));
    }
    let app = app
        .with_state(runtime.clone())
        .nest("/api/v1", api)
        .merge(drasi_server::ui_assets::embedded_ui_routes())
        .route(
            "/",
            get(|| async { axum::response::Redirect::temporary("/ui/?instance=gpu-demo") }),
        );
    let listener = tokio::net::TcpListener::bind(env_or("LISTEN_ADDRESS", "0.0.0.0:8080")?).await?;
    tracing::info!(address=%listener.local_addr()?, "Drasi Server admin UI enabled at /ui/?instance=gpu-demo");
    runtime.start(None, None).await?;
    let stopping = runtime.clone();
    let served = axum::serve(listener, app)
        .with_graceful_shutdown(async move {
            if let Err(error) = gpu_control::shutdown_signal().await {
                tracing::error!("Shutdown signal failed: {error:#}");
            }
            if let Err(error) = stopping.stop().await {
                tracing::error!("Runtime shutdown failed: {error:#}");
            }
        })
        .await;
    runtime.stop().await?;
    served?;
    Ok(())
}
