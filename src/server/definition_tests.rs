// Copyright 2026 The Drasi Authors.
// Licensed under the Apache License, Version 2.0.

//! A Server hosts each instance from its graph definition: the instance is
//! seeded from the definition and converges, and applying a definition
//! through the API records a configuration change.

use std::path::Path;
use std::time::Duration;

use anyhow::{Context, Result};
use serde_json::{json, Value};

use super::DrasiServer;
use crate::TelemetryBindings;

const DEFINITION: &str = r#"
version: 1
instance:
  id: counters
sources:
  ticks:
    kind: drasi.source/mock
    config:
      dataType: {type: counter}
      intervalMs: 50
continuousModels:
  all-ticks:
    kind: drasi.continuous-model/query
    bootstrap: none
    inputs: [ticks]
    config:
      query: MATCH (c:Counter) RETURN c.value AS value
reactions:
  printer:
    kind: drasi.reaction/log
    inputs: [all-ticks]
"#;

const ADDED_QUERY: &str = r#"
version: 1
continuousModels:
  even-ticks:
    kind: drasi.continuous-model/query
    bootstrap: none
    inputs: [ticks]
    config:
      query: MATCH (c:Counter) WHERE c.value % 2 = 0 RETURN c.value AS value
"#;

pub(super) struct Running {
    pub(super) base: String,
    client: reqwest::Client,
    pub(super) instances: crate::instance_registry::InstanceRegistry,
    cleanup: super::ServerCleanupHandle,
    run: tokio::task::JoinHandle<Result<()>>,
}

impl Running {
    pub(super) async fn start(config: &Path, port: u16) -> Result<Self> {
        let logging =
            tokio::task::spawn_blocking(drasi_lib::observability::init_default_subscriber)
                .await??;
        let server = DrasiServer::prepare_with_plugin_registry(
            config.to_path_buf(),
            port,
            false,
            crate::test_support::plugins(),
            TelemetryBindings::new(
                drasi_lib::observability::TelemetrySettings::default(),
                logging,
            ),
        )
        .finish()
        .await?;
        let cleanup = server.cleanup_handle();
        let instances = server.instance_registry.clone();
        let run = tokio::spawn(server.run());
        let running = Self {
            base: format!("http://127.0.0.1:{port}/api/v1"),
            client: reqwest::Client::builder()
                .no_proxy()
                .timeout(Duration::from_secs(10))
                .build()?,
            instances,
            cleanup,
            run,
        };
        tokio::time::timeout(Duration::from_secs(30), async {
            while !running
                .client
                .get(format!("http://127.0.0.1:{port}/health"))
                .send()
                .await
                .is_ok_and(|response| response.status().is_success())
            {
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        })
        .await
        .context("the API did not start")?;
        Ok(running)
    }

    pub(super) async fn get(&self, path: &str) -> Result<Value> {
        let response = self
            .client
            .get(format!("{}{path}", self.base))
            .send()
            .await?;
        let status = response.status();
        let body: Value = response.json().await?;
        anyhow::ensure!(status.is_success(), "GET {path}: {status} {body}");
        Ok(body["data"].clone())
    }

    pub(super) async fn send(
        &self,
        method: reqwest::Method,
        path: &str,
        body: &str,
    ) -> Result<Value> {
        let (status, body) = self.request(method, path, Some(body)).await?;
        anyhow::ensure!(status.is_success(), "{path}: {status} {body}");
        Ok(body["data"].clone())
    }

    /// Sends a YAML body, or none, and returns the status and the whole
    /// response body.
    pub(super) async fn request(
        &self,
        method: reqwest::Method,
        path: &str,
        body: Option<&str>,
    ) -> Result<(reqwest::StatusCode, Value)> {
        let mut request = self.client.request(method, format!("{}{path}", self.base));
        if let Some(body) = body {
            request = request
                .header("content-type", "application/yaml")
                .body(body.to_string());
        }
        let response = request.send().await?;
        let status = response.status();
        Ok((status, response.json().await?))
    }

    /// The current results of `query` once it has any, read from the
    /// instance itself: the Server serves results only through reactions.
    pub(super) async fn results(&self, query: &str) -> Result<Vec<Value>> {
        tokio::time::timeout(Duration::from_secs(30), async {
            loop {
                if let Some(core) = self.instances.get("counters").await {
                    if let Ok(rows) = drasi_lib::test_support::results::query_rows_by_name(
                        &core,
                        query,
                        Duration::from_secs(1),
                    )
                    .await
                    {
                        if !rows.is_empty() {
                            return rows;
                        }
                    }
                }
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
        })
        .await
        .with_context(|| format!("query `{query}` produced no results"))
    }

    pub(super) async fn stop(self) -> Result<()> {
        self.cleanup.request_shutdown()?;
        self.run.await??;
        Ok(())
    }
}

pub(super) fn free_port() -> Result<u16> {
    Ok(std::net::TcpListener::bind("127.0.0.1:0")?
        .local_addr()?
        .port())
}

fn write_config(directory: &Path, port: u16) -> Result<std::path::PathBuf> {
    write_config_with(directory, port, DEFINITION)
}

/// A Server configuration with the one instance `definition` describes.
pub(super) fn write_config_with(
    directory: &Path,
    port: u16,
    definition: &str,
) -> Result<std::path::PathBuf> {
    let definition: serde_yaml::Value = serde_yaml::from_str(definition)?;
    let config = json!({
        "host": "127.0.0.1",
        "port": port,
        "persistConfig": true,
        "enableUi": false,
        "instances": [{"definition": definition}],
    });
    let path = directory.join("server.yaml");
    std::fs::write(&path, serde_yaml::to_string(&config)?)?;
    Ok(path)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_instance_seeded_from_its_definition_converges() -> Result<()> {
    let directory = tempfile::tempdir()?;
    let port = free_port()?;
    let server = Running::start(&write_config(directory.path(), port)?, port).await?;

    let instances = server.get("/instances").await?;
    assert_eq!(instances[0]["id"], "counters");
    let rows = server.results("all-ticks").await?;
    assert!(rows.iter().all(|row| row["value"].is_number()), "{rows:?}");
    let reactions = server.get("/instances/counters/reactions").await?;
    assert_eq!(reactions[0]["name"], "printer");

    let exported = server.get("/instances/counters/definition").await?;
    assert_eq!(exported["sources"]["ticks"]["kind"], "drasi.source/mock");
    assert_eq!(
        exported["continuousModels"]["all-ticks"]["inputs"],
        json!(["ticks"])
    );
    server.stop().await
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_definition_applied_through_the_api_is_a_journaled_change() -> Result<()> {
    let directory = tempfile::tempdir()?;
    let port = free_port()?;
    let config = write_config(directory.path(), port)?;
    let server = Running::start(&config, port).await?;
    server.results("all-ticks").await?;
    let before = server.get("/instances/counters/changes?after=0").await?;
    let seeded = before
        .as_array()
        .and_then(|changes| changes.last())
        .and_then(|change| change["revision"].as_u64())
        .context("the seed is a recorded change")?;

    let preview = server
        .send(
            reqwest::Method::POST,
            "/instances/counters/definition/preview?mode=merge",
            ADDED_QUERY,
        )
        .await?;
    assert!(!preview["operations"]
        .as_array()
        .context("operations")?
        .is_empty());
    assert_eq!(
        server
            .get(&format!("/instances/counters/changes?after={seeded}"))
            .await?,
        json!([]),
        "a preview commits nothing"
    );

    let applied = server
        .send(
            reqwest::Method::PUT,
            "/instances/counters/definition?mode=merge&requestId=add-even-ticks",
            ADDED_QUERY,
        )
        .await?;
    let revision = applied["change"]["revision"].as_u64().context("revision")?;
    assert!(revision > seeded);
    assert_eq!(applied["change"]["requestId"], "add-even-ticks");
    // The preview allocates IDs of its own for the new component.
    assert_eq!(
        applied["change"]["operations"].as_array().map(Vec::len),
        preview["operations"].as_array().map(Vec::len)
    );
    assert!(applied.get("writeBackError").is_none(), "{applied}");

    let journal = server
        .get(&format!("/instances/counters/changes?after={seeded}"))
        .await?;
    assert_eq!(journal.as_array().map(Vec::len), Some(1));
    assert_eq!(journal[0], applied["change"]);

    server.results("even-ticks").await?;
    let exported = server.get("/instances/counters/definition").await?;
    assert!(exported["continuousModels"]["even-ticks"].is_object());
    assert!(
        exported["continuousModels"]["all-ticks"].is_object(),
        "a merge removes nothing"
    );

    let written: crate::config::DrasiServerConfig =
        serde_yaml::from_str(&std::fs::read_to_string(&config)?)?;
    let source = written.instances[0].definition_source()?;
    let definition = source.definition().context("written definition")?;
    assert!(definition.continuous_models.contains_key("even-ticks"));
    assert_eq!(
        definition
            .instance
            .as_ref()
            .and_then(|instance| instance.id.as_deref()),
        Some("counters")
    );
    server.stop().await
}

/// The ID of component `name` in the exported definition.
async fn component_id(server: &Running, section: &str, name: &str) -> Result<String> {
    let exported = server
        .get("/instances/counters/definition?exact=true")
        .await?;
    exported[section][name]["id"]
        .as_str()
        .map(str::to_owned)
        .with_context(|| format!("the ID of {name}: {exported}"))
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn replace_and_restart_directives_name_components_of_an_apply() -> Result<()> {
    let directory = tempfile::tempdir()?;
    let port = free_port()?;
    let server = Running::start(&write_config(directory.path(), port)?, port).await?;
    server.results("all-ticks").await?;
    let printer = component_id(&server, "reactions", "printer").await?;
    let query = component_id(&server, "continuousModels", "all-ticks").await?;
    let revision = |change: &Value| change["revision"].as_u64();

    // A preview carries the directives and commits nothing.
    let exported = server.get("/instances/counters/changes?after=0").await?;
    let seeded = exported
        .as_array()
        .and_then(|changes| changes.last())
        .and_then(revision)
        .context("seed")?;
    let preview = server
        .send(
            reqwest::Method::POST,
            "/instances/counters/definition/preview?restart=printer",
            DEFINITION,
        )
        .await?;
    assert_eq!(preview["directives"], json!([{"restart": [printer]}]));
    assert_eq!(
        server
            .get(&format!("/instances/counters/changes?after={seeded}"))
            .await?,
        json!([])
    );

    // The unchanged definition with directives is still a change; each
    // repeated parameter names one component.
    let applied = server
        .send(
            reqwest::Method::PUT,
            "/instances/counters/definition?replace=printer&replace=all-ticks&restart=printer",
            DEFINITION,
        )
        .await?;
    assert_eq!(
        applied["change"]["directives"],
        json!([{"replace": [printer, query]}, {"restart": [printer]}]),
        "{applied}"
    );
    assert!(revision(&applied["change"]) > Some(seeded));
    server.results("all-ticks").await?;

    // A directive names a component the request keeps.
    let (status, refused) = server
        .request(
            reqwest::Method::PUT,
            "/instances/counters/definition?restart=nowhere",
            Some(DEFINITION),
        )
        .await?;
    assert_eq!(status, reqwest::StatusCode::BAD_REQUEST, "{refused}");
    assert_eq!(
        refused["issues"][0]["location"], "directives[0].restart[0]",
        "{refused}"
    );
    let (status, refused) = server
        .request(
            reqwest::Method::PUT,
            "/instances/counters/definition?restarts=printer",
            Some(DEFINITION),
        )
        .await?;
    assert_eq!(status, reqwest::StatusCode::BAD_REQUEST, "{refused}");
    assert_eq!(refused["code"], "INVALID_REQUEST", "{refused}");
    server.stop().await
}

/// An application source whose start waits until the test releases it.
struct HeldSource {
    inner: drasi_lib::application::ApplicationSource,
    release: std::sync::Arc<tokio::sync::Semaphore>,
}

#[async_trait::async_trait]
impl drasi_lib::graph::Component for HeldSource {
    fn descriptor(&self) -> &drasi_lib::graph::ComponentDescriptor {
        self.inner.descriptor()
    }

    fn description(&self) -> drasi_lib::graph::ComponentDescription {
        self.inner.description()
    }

    fn claims(&self) -> drasi_contracts::InstanceClaims {
        self.inner.claims()
    }

    fn recovery_contract(&self) -> drasi_lib::graph::ComponentRecovery {
        self.inner.recovery_contract()
    }

    fn configuration(&self) -> Result<Value> {
        self.inner.configuration()
    }

    async fn initialize(&mut self, context: &drasi_lib::graph::InitializeContext) -> Result<()> {
        self.inner.initialize(context).await
    }

    async fn start(&mut self, context: &drasi_lib::graph::StartContext) -> Result<()> {
        self.release.acquire().await?.forget();
        self.inner.start(context).await
    }

    async fn pause(&mut self, context: &drasi_lib::graph::PauseContext) -> Result<()> {
        self.inner.pause(context).await
    }

    async fn resume(&mut self, context: &drasi_lib::graph::ResumeContext) -> Result<()> {
        self.inner.resume(context).await
    }

    async fn stop(&mut self, context: &drasi_lib::graph::StopContext) -> Result<()> {
        self.inner.stop(context).await
    }

    async fn dispose(&mut self, context: &drasi_lib::graph::DisposeContext) -> Result<()> {
        self.inner.dispose(context).await
    }
}

#[async_trait::async_trait]
impl drasi_lib::graph::Source for HeldSource {
    async fn next(&mut self) -> Result<Option<drasi_lib::graph::OutputEnvelope>> {
        self.inner.next().await
    }
}

/// A component that fails to build and one that is slow to start: the API
/// serves while the instance starts, and the Server keeps running with the
/// failed component stored and its failure reported.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_failed_or_slow_component_does_not_keep_the_api_away() -> Result<()> {
    use drasi_lib::application::{ApplicationContext, ApplicationSource};
    use drasi_lib::graph::ConstructedComponent;

    let release = std::sync::Arc::new(tokio::sync::Semaphore::new(0));
    let held = release.clone();
    let core = crate::test_support::builder()
        .with_definition_yaml(
            "version: 1\ninstance: {id: startup}\nsources:\n  broken: {kind: drasi.source/application}\n  held: {kind: drasi.source/application}\n",
        )
        .with_application_component("broken", |_: ApplicationContext| {
            Err(anyhow::anyhow!("injected construction failure"))
        })
        .with_application_component("held", move |context: ApplicationContext| {
            let (inner, _) = ApplicationSource::channel_for(
                &context,
                std::num::NonZeroUsize::new(8).context("capacity")?,
            )?;
            Ok(ConstructedComponent::source(Box::new(HeldSource {
                inner,
                release: held.clone(),
            })))
        })
        .build()
        .await?;
    let port = free_port()?;
    let server = DrasiServer::from_core(core, true, false, "127.0.0.1".into(), port, None);
    let cleanup = server.cleanup_handle();
    let run = tokio::spawn(server.run());
    let client = reqwest::Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(5))
        .build()?;
    let base = format!("http://127.0.0.1:{port}/api/v1/instances/startup");
    let status = |name: &'static str| {
        let request = client.get(format!("{base}/sources/{name}/status"));
        async move {
            let body: Value = request.send().await?.json().await?;
            anyhow::Ok(body["data"].clone())
        }
    };
    tokio::time::timeout(Duration::from_secs(30), async {
        loop {
            if let Ok(broken) = status("broken").await {
                if broken["status"] == "Error" {
                    return broken;
                }
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .context("the API did not serve while the instance started")?;
    assert_eq!(status("held").await?["status"], "Starting");
    let health = client
        .get(format!("http://127.0.0.1:{port}/health"))
        .send()
        .await?;
    assert_eq!(health.status(), reqwest::StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(health.json::<Value>().await?["status"], "starting");

    release.add_permits(1);
    tokio::time::timeout(Duration::from_secs(30), async {
        while status("held").await.ok().map(|held| held["status"].clone()) != Some("Running".into())
        {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .context("the held source did not start")?;
    let broken = status("broken").await?;
    assert_eq!(broken["status"], "Error");
    assert!(
        broken["errorMessage"]
            .as_str()
            .is_some_and(|message| message.contains("construction failed")),
        "{broken}"
    );
    tokio::time::timeout(Duration::from_secs(30), async {
        while !client
            .get(format!("http://127.0.0.1:{port}/health"))
            .send()
            .await
            .is_ok_and(|response| response.status().is_success())
        {
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .context("the Server did not finish starting")?;
    assert!(!run.is_finished(), "the Server keeps running");
    cleanup.request_shutdown()?;
    run.await??;
    Ok(())
}
