//! Test hosts that run queries, and the lab's whole graph, in DrasiLib
//! instances built from definitions: application sources take the changes a
//! test feeds, and results leave through application reactions.

use super::*;
use drasi_host_sdk::{management::HostManagementResources, plugins::PluginLibrary, PluginRegistry};
use drasi_lib::application::{ApplicationContext, ApplicationSource, ApplicationSourceHandle};
use drasi_lib::definition::{GraphDefinition, GraphDefinitionExt};
use drasi_lib::graph::ConstructedComponent;
use drasi_lib::test_support::results;
use drasi_lib::DrasiLib;
use serde_json::{json, Value};
use std::sync::OnceLock;
use tokio::sync::mpsc;

pub(super) const WAIT: Duration = Duration::from_secs(15);

/// The lab's definition, as the runtime runs it.
pub(super) fn definition() -> Result<Value> {
    Ok(serde_yaml::from_str(include_str!(
        "../../../gpu-demo.yaml"
    ))?)
}

/// The `config` of the query the lab's definition names `name`.
pub(super) fn defined_query(name: &str) -> Result<Value> {
    let definition = definition()?;
    let entry = &definition["continuousModels"][name];
    anyhow::ensure!(
        entry["kind"] == "drasi.query/indexed",
        "{name} is not a query of the definition"
    );
    Ok(entry["config"].clone())
}

/// The query plugin's middleware with the lab's PostgreSQL JSON decoding.
pub(super) fn middleware() -> Arc<drasi_core::middleware::MiddlewareTypeRegistry> {
    let standard = drasi_continuous_query::default_middleware_registry();
    let mut registry = drasi_core::middleware::MiddlewareTypeRegistry::new();
    for kind in standard.kinds() {
        if let Some(factory) = standard.get(kind) {
            registry.register(factory);
        }
    }
    registry.register(Arc::new(crate::postgres::PostgresJsonFactory));
    Arc::new(registry)
}

/// The plugins the lab's graph names, except the PostgreSQL source and the
/// SSE reaction, linked statically.
pub(super) fn plugins() -> &'static PluginRegistry {
    static PLUGINS: OnceLock<PluginRegistry> = OnceLock::new();
    PLUGINS.get_or_init(|| {
        let mut plugins = PluginRegistry::new();
        for definition in [
            crate::plugin(),
            drasi_continuous_query::plugin_with_middleware_registry(middleware()),
            drasi_continuous_policy::plugin(),
            drasi_continuous_optimizer::plugin(),
        ] {
            plugins
                .register_plugin(
                    PluginLibrary::from_definition(definition.expect("plugin definition"))
                        .expect("plugin library"),
                )
                .expect("plugin registration");
        }
        plugins
    })
}

/// The handle of an application source, once DrasiLib has constructed it.
#[derive(Clone, Default)]
struct Slot(Arc<std::sync::Mutex<Option<ApplicationSourceHandle>>>);

impl Slot {
    fn constructor(
        &self,
    ) -> impl Fn(ApplicationContext) -> anyhow::Result<ConstructedComponent> + Send + Sync + 'static
    {
        let slot = self.clone();
        move |context: ApplicationContext| {
            let (source, handle) = ApplicationSource::channel_for(
                &context,
                std::num::NonZeroUsize::new(4096).expect("capacity"),
            )?;
            *slot.0.lock().expect("source slot") = Some(handle);
            Ok(ConstructedComponent::source(Box::new(source)))
        }
    }

    async fn handle(&self) -> Result<ApplicationSourceHandle> {
        tokio::time::timeout(WAIT, async {
            loop {
                if let Some(handle) = self.0.lock().expect("source slot").clone() {
                    return handle;
                }
                tokio::time::sleep(Duration::from_millis(5)).await;
            }
        })
        .await
        .context("the application source was not constructed")
    }
}

/// Builds and starts an instance of `definition` whose application source
/// `source` the returned handle feeds.
async fn instance(definition: &Value, source: &str) -> Result<(DrasiLib, ApplicationSourceHandle)> {
    let plugins = plugins();
    let slot = Slot::default();
    let core = DrasiLib::builder()
        .with_component_factories(plugins.factory_registry()?)
        .with_provider_registry(plugins.provider_registry()?.definition_registry()?)
        .with_management_resources(Arc::new(HostManagementResources::new(
            plugins,
            middleware(),
        )?))
        .with_definition(GraphDefinition::from_yaml(&serde_json::to_string(
            definition,
        )?)?)
        .with_application_component(source, slot.constructor())
        .build()
        .await?;
    core.start().await?;
    let handle = slot.handle().await?;
    Ok((core, handle))
}

/// The last input sequence `query` committed, and its last output sequence.
fn progress(core: &DrasiLib, query: &ComponentId) -> Result<Option<(u64, u64)>> {
    Ok(core
        .continuous_model_progress_metrics()?
        .into_iter()
        .find(|progress| &progress.component_id == query)
        .map(|progress| {
            (
                progress
                    .input_sequences
                    .values()
                    .copied()
                    .max()
                    .unwrap_or(0),
                progress.output_sequence,
            )
        }))
}

/// One query of the lab, in an instance of its own, fed by an application
/// source with the changes of the outputs a test sends it.
pub(super) struct TestQuery {
    core: DrasiLib,
    input: ApplicationSourceHandle,
    name: String,
    id: ComponentId,
    output: mpsc::Receiver<InputEnvelope>,
    sent: u64,
    seen: u64,
}

impl TestQuery {
    /// The query `name` (pinned to the lab's ID for that name) with `config`.
    pub(super) async fn new(name: &str, config: Value) -> Result<Self> {
        let id = crate::test_contexts::component_id(name)?;
        let definition = json!({
            "version": 1,
            "instance": {"id": "gpu-test", "allowExternalComponentIds": true},
            "sources": {"input": {"kind": "application"}},
            "continuousModels": {name: {
                "kind": "drasi.query/indexed",
                "id": id.as_str(),
                "inputs": ["input"],
                "config": config,
            }},
        });
        let (core, input) = instance(&definition, "input").await?;
        let output = results::add_output(&core, "output", &[name]).await?;
        Ok(Self {
            core,
            input,
            name: name.to_owned(),
            id,
            output,
            sent: 0,
            seen: 0,
        })
    }

    /// Sends the changes of `outputs` and returns the query's outputs for
    /// them, once it has committed them.
    pub(super) async fn send(&mut self, outputs: &[OutputEnvelope]) -> Result<Vec<OutputEnvelope>> {
        for output in outputs {
            let changes = GraphChangeCodec::decode_changes(&output.envelope)?;
            if changes.is_empty() {
                continue;
            }
            // The application source publishes each change on its own.
            self.sent += changes.len() as u64;
            self.input.send_batch(changes).await?;
        }
        self.settle().await
    }

    /// Waits until the query has committed every change sent and its
    /// outputs have arrived, and returns the outputs not returned before.
    pub(super) async fn settle(&mut self) -> Result<Vec<OutputEnvelope>> {
        let deadline = tokio::time::Instant::now() + WAIT;
        let mut received = Vec::new();
        loop {
            while let Ok(input) = self.output.try_recv() {
                self.seen = self
                    .seen
                    .max(QueryChangeCodec::query_sequence(&input.envelope).unwrap_or(0));
                received.push(OutputEnvelope {
                    execution_context: input.execution_context,
                    port: PortId::try_new("out")?,
                    envelope: input.envelope,
                });
            }
            if let Some((committed, published)) = progress(&self.core, &self.id)? {
                if committed >= self.sent && self.seen >= published {
                    return Ok(received);
                }
            }
            anyhow::ensure!(
                tokio::time::Instant::now() < deadline,
                "{} did not settle: sent {}, progress {:?}, seen {}",
                self.name,
                self.sent,
                progress(&self.core, &self.id)?,
                self.seen
            );
            tokio::time::sleep(Duration::from_millis(5)).await;
        }
    }

    /// Waits for the query's next outputs, up to `timeout`.
    pub(super) async fn next(&mut self, timeout: Duration) -> Result<Option<OutputEnvelope>> {
        Ok(tokio::time::timeout(timeout, self.output.recv())
            .await
            .ok()
            .flatten()
            .map(|input| {
                self.seen = self
                    .seen
                    .max(QueryChangeCodec::query_sequence(&input.envelope).unwrap_or(0));
                OutputEnvelope {
                    execution_context: input.execution_context,
                    port: PortId::try_new("out").expect("port"),
                    envelope: input.envelope,
                }
            }))
    }

    /// The query's current results, once its progress has reached them.
    pub(super) async fn results(&self) -> Result<results::QueryResults> {
        results::query_results_by_name(&self.core, &self.name, WAIT).await
    }

    /// The query's current rows by row signature.
    pub(super) async fn keyed_rows(&self) -> Result<std::collections::HashMap<u64, Value>> {
        results::keyed_rows(&results::query_snapshot_by_name(&self.core, &self.name, WAIT).await?)
    }

    /// The query's current rows.
    pub(super) async fn rows(&self) -> Result<Vec<Value>> {
        results::query_rows_by_name(&self.core, &self.name, WAIT).await
    }

    pub(super) async fn stop(self) -> Result<()> {
        self.core.stop().await?;
        Ok(())
    }
}

/// The query `id` running `text`.
pub(super) async fn query(id: &str, text: &str) -> Result<TestQuery> {
    TestQuery::new(id, json!({"query": text})).await
}

/// The lab's query `name` as the definition configures it, under `id`.
pub(super) async fn defined(id: &str, name: &str) -> Result<TestQuery> {
    TestQuery::new(id, defined_query(name)?).await
}

/// Sends `outputs` to `query` and returns its rows once it has committed
/// them.
pub(super) async fn project(
    query: &mut TestQuery,
    outputs: &[OutputEnvelope],
) -> Result<Vec<Value>> {
    query.send(outputs).await?;
    query.rows().await
}
