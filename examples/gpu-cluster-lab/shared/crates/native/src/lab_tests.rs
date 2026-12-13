//! The lab's processing graph, run from the lab's definition in a DrasiLib
//! instance: an application source stands in for the PostgreSQL source, and
//! the test does what the runtime does at startup (bootstrap boundary).
use super::graph::{middleware, WAIT};
use super::*;
use crate::inputs::{
    BootstrapBoundary, QueryBootstrapRow, QueryBootstrapWatermark, DATABASE_QUERY,
};
use drasi_host_sdk::{management::HostManagementResources, plugins::PluginLibrary, PluginRegistry};
use drasi_lib::application::{ApplicationContext, ApplicationSource, ApplicationSourceHandle};
use drasi_lib::definition::{GraphDefinition, GraphDefinitionExt};
use drasi_lib::management::{ApplyMode, ApplyOptions};
use drasi_lib::test_support::results;
use drasi_lib::DrasiLib;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use tokio::sync::mpsc;

/// The producers whose outputs the lab logs.
const PRODUCERS: [&str; 7] = [
    "runtime-status",
    "configuration",
    "simulator",
    "placement",
    "policy",
    "solver",
    "capacity-check",
];

pub(super) struct Lab {
    core: DrasiLib,
    database: ApplicationSourceHandle,
    emitter: Emitter,
    records: Vec<Value>,
    queries: Vec<String>,
    streams: BTreeMap<String, String>,
    output: mpsc::Receiver<InputEnvelope>,
    rows: BTreeMap<String, Vec<Value>>,
    pub(super) workers: Arc<Workers>,
    pub(super) log: Vec<(String, OutputEnvelope)>,
}

/// The lab's definition with an application source for the database, the
/// query reading it without the PostgreSQL JSON decoding (the fixture's rows
/// are already decoded), and only the UI queries in `ui`.
fn definition(ui: &[&str]) -> Result<Value> {
    let mut definition = super::graph::definition()?;
    let object = definition.as_object_mut().context("definition")?;
    object.remove("storage");
    object.remove("bootstrapProviders");
    object.remove("reactions");
    let sources = object
        .get_mut("sources")
        .and_then(Value::as_object_mut)
        .context("sources")?;
    let id = sources["postgres"]["id"].clone();
    sources.insert("postgres".into(), json!({"kind": "application", "id": id}));
    let models = object
        .get_mut("continuousModels")
        .and_then(Value::as_object_mut)
        .context("continuousModels")?;
    models.retain(|name, _| !name.starts_with("ui-") || ui.contains(&name.as_str()));
    let input = models
        .get_mut(DATABASE_QUERY)
        .and_then(Value::as_object_mut)
        .context("input-configuration")?;
    input.remove("storage");
    input.insert(
        "inputs".into(),
        json!([{"from": "postgres", "pipe": {"capacity": 1}}]),
    );
    let config = input
        .get_mut("config")
        .and_then(Value::as_object_mut)
        .context("input-configuration config")?;
    config.remove("middleware");
    config.remove("sourceTransactions");
    Ok(definition)
}

impl Lab {
    /// Runs the processing graph plus the named UI queries.
    pub(super) async fn new(ui: &[&str]) -> Result<Self> {
        let workers = Arc::new(Workers::default());
        let mut plugins = PluginRegistry::new();
        for definition in [
            crate::plugin_with_workers(workers.clone()),
            drasi_continuous_query::plugin_with_middleware_registry(middleware()),
            drasi_continuous_policy::plugin(),
            drasi_continuous_optimizer::plugin(),
        ] {
            plugins.register_plugin(PluginLibrary::from_definition(definition?)?)?;
        }
        let definition = definition(ui)?;
        let queries = definition["continuousModels"]
            .as_object()
            .context("continuousModels")?
            .iter()
            .filter(|(_, entry)| entry["kind"] == "drasi.query/indexed")
            .map(|(name, _)| name.clone())
            .collect();
        let slot = Arc::new(std::sync::Mutex::new(None));
        let constructed = slot.clone();
        let core = DrasiLib::builder()
            .with_component_factories(plugins.factory_registry()?)
            .with_provider_registry(plugins.provider_registry()?.definition_registry()?)
            .with_management_resources(Arc::new(HostManagementResources::new(
                &plugins,
                middleware(),
            )?))
            .with_definition(GraphDefinition::from_yaml(&serde_json::to_string(
                &definition,
            )?)?)
            .with_application_component("postgres", move |context: ApplicationContext| {
                let (source, handle) = ApplicationSource::channel_for(
                    &context,
                    std::num::NonZeroUsize::new(4096).expect("capacity"),
                )?;
                *constructed.lock().expect("source slot") = Some(handle);
                Ok(ConstructedComponent::source(Box::new(source)))
            })
            .build()
            .await?;
        core.start().await?;
        let database = tokio::time::timeout(WAIT, async {
            loop {
                if let Some(handle) = slot.lock().expect("source slot").clone() {
                    return handle;
                }
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        })
        .await
        .context("the database source was not constructed")?;
        let output = results::add_output(&core, "lab-log", &PRODUCERS).await?;
        let mut streams = BTreeMap::new();
        for producer in PRODUCERS {
            let id = core
                .component_by_name(&drasi_lib::ComponentName::try_new(producer)?)?
                .id()
                .clone();
            streams.insert(format!("{id}/out"), producer.to_owned());
        }
        Ok(Self {
            core,
            database,
            emitter: crate::test_contexts::emitter(
                StreamId::try_new("lab-database")?,
                crate::test_contexts::component_id("lab-database")?,
                None,
            )?,
            records: Vec::new(),
            queries,
            streams,
            output,
            rows: BTreeMap::new(),
            workers,
            log: Vec::new(),
        })
    }

    /// Adds a test-only query `id` that reads `producers`.
    pub(super) async fn probe(&mut self, id: &str, text: &str, producers: &[&str]) -> Result<()> {
        let definition = json!({
            "version": 1,
            "continuousModels": {id: {
                "kind": "drasi.query/indexed",
                "inputs": producers,
                "config": {"query": text},
            }},
        });
        self.core
            .apply_definition(
                &GraphDefinition::from_yaml(&serde_json::to_string(&definition)?)?,
                ApplyOptions {
                    mode: ApplyMode::Merge,
                    ..Default::default()
                },
            )
            .await?;
        self.queries.push(id.to_owned());
        Ok(())
    }

    async fn write(&mut self, changes: Vec<SourceChange>) -> Result<()> {
        if !changes.is_empty() {
            self.database.send_batch(changes).await?;
        }
        Ok(())
    }

    /// Writes the fixture's tables, waits for the database query to hold
    /// them, and sends the configuration processor the bootstrap boundary
    /// over the query's control channel, as the runtime does.
    pub(super) async fn bootstrap(
        &mut self,
        fixture: &fixtures::Fixture,
        epoch: Uuid,
    ) -> Result<()> {
        let records = super::inputs::fixture_rows(fixture, epoch)?
            .remove(DATABASE_QUERY)
            .context("fixture rows missing")?;
        self.records = records.as_array().context("records")?.clone();
        let mut changes = Vec::new();
        for (index, record) in self.records.iter().enumerate() {
            let mut value = record["value"].clone();
            value["__gpu_table"] = record["table"].clone();
            changes.extend(self.emitter.record(
                record["table"].as_str().context("table")?,
                &index.to_string(),
                &value,
            )?);
        }
        self.write(changes).await?;
        let expected = self.records.len();
        let deadline = tokio::time::Instant::now() + WAIT;
        let current = loop {
            let current = results::query_results_by_name(&self.core, DATABASE_QUERY, WAIT).await?;
            if current.rows.values().next().is_some_and(|row| {
                row["records"]
                    .as_array()
                    .is_some_and(|records| records.len() == expected)
            }) {
                break current;
            }
            anyhow::ensure!(
                tokio::time::Instant::now() < deadline,
                "the database query did not hold the fixture"
            );
            tokio::time::sleep(Duration::from_millis(10)).await;
        };
        let (signature, row) = current.rows.into_iter().next().context("no row")?;
        let boundary = BootstrapBoundary {
            epoch,
            queries: BTreeMap::from([(
                DATABASE_QUERY.into(),
                QueryBootstrapWatermark {
                    sequence: current.as_of_sequence,
                    row_count: 1,
                    rows: Some(vec![QueryBootstrapRow {
                        signature,
                        records: serde_json::from_value(row["records"].clone())?,
                    }]),
                },
            )]),
        };
        let control = self
            .core
            .component_by_name(&drasi_lib::ComponentName::try_new(DATABASE_QUERY)?)?
            .control()?;
        let target = crate::test_contexts::component_id("configuration")?;
        for (kind, payload) in crate::bootstrap::notifications(&boundary)? {
            control.notify_neighbor(&target, ControlNotification::Custom { kind, payload })?;
        }
        let mut configured = false;
        self.until("the configuration's first output", |lab| {
            configured = configured
                || !lab
                    .payloads("configuration", "FleetConfiguration")?
                    .is_empty();
            Ok(configured)
        })
        .await
    }

    /// Inserts a database row into `table`.
    pub(super) async fn insert(&mut self, table: &str, value: Value) -> Result<()> {
        self.records.push(json!({"table": table, "value": value}));
        let index = self.records.len() - 1;
        let mut value = self.records[index]["value"].clone();
        value["__gpu_table"] = json!(table);
        let change = self
            .emitter
            .record(table, &index.to_string(), &value)?
            .context("unchanged row")?;
        self.write(vec![change]).await
    }

    /// Edits the first database row of `table` accepted by `select`.
    pub(super) async fn update(
        &mut self,
        table: &str,
        select: impl Fn(&Value) -> bool,
        edit: impl FnOnce(&mut Value),
    ) -> Result<()> {
        let (index, record) = self
            .records
            .iter_mut()
            .enumerate()
            .find(|(_, record)| record["table"] == table && select(&record["value"]))
            .context("database row missing")?;
        edit(&mut record["value"]);
        match &record["value"]["revision"] {
            Value::String(revision) => {
                record["value"]["revision"] = json!((revision.parse::<u64>()? + 1).to_string())
            }
            Value::Number(revision) => {
                record["value"]["revision"] = json!(revision.as_u64().context("revision")? + 1)
            }
            _ => {}
        }
        let mut value = record["value"].clone();
        value["__gpu_table"] = json!(table);
        let change = self
            .emitter
            .record(table, &index.to_string(), &value)?
            .context("unchanged row")?;
        self.write(vec![change]).await
    }

    /// Reads the outputs logged so far and every query's current rows.
    async fn refresh(&mut self) -> Result<()> {
        while let Ok(input) = self.output.try_recv() {
            let stream = input.envelope.system().stream().to_string();
            let producer = self
                .streams
                .get(&stream)
                .with_context(|| format!("unexpected logged stream {stream}"))?
                .clone();
            self.log.push((
                producer,
                OutputEnvelope {
                    execution_context: input.execution_context,
                    port: PortId::try_new("out")?,
                    envelope: input.envelope,
                },
            ));
        }
        for query in self.queries.clone() {
            if let Ok(rows) =
                results::query_rows_by_name(&self.core, &query, Duration::from_millis(500)).await
            {
                self.rows.insert(query, rows);
            }
        }
        Ok(())
    }

    /// Waits until `done` holds.
    pub(super) async fn until(
        &mut self,
        what: &str,
        mut done: impl FnMut(&mut Self) -> Result<bool>,
    ) -> Result<()> {
        let deadline = Instant::now() + WAIT;
        loop {
            self.refresh().await?;
            if done(self)? {
                return Ok(());
            }
            anyhow::ensure!(Instant::now() < deadline, "timed out waiting for {what}");
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
    }

    /// The rows of query `id` when last read.
    pub(super) fn rows(&self, id: &str) -> Result<Vec<Value>> {
        anyhow::ensure!(
            self.queries.iter().any(|query| query == id),
            "{id} is not a query"
        );
        Ok(self.rows.get(id).cloned().unwrap_or_default())
    }

    /// Payloads `producer` emitted with `label`, oldest first.
    pub(super) fn payloads(&self, producer: &str, label: &str) -> Result<Vec<Value>> {
        self.payloads_since(0, producer, label)
    }

    /// Like [`Self::payloads`], for outputs logged at or after `mark`.
    pub(super) fn payloads_since(
        &self,
        mark: usize,
        producer: &str,
        label: &str,
    ) -> Result<Vec<Value>> {
        let outputs: Vec<_> = self.log[mark..]
            .iter()
            .filter(|(from, _)| from == producer)
            .map(|(_, output)| output.clone())
            .collect();
        payloads(&outputs, label)
    }

    pub(super) async fn stop(self) -> Result<()> {
        self.core.stop().await?;
        Ok(())
    }
}
