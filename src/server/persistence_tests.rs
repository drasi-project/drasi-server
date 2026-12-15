// Copyright 2026 The Drasi Authors.
// Licensed under the Apache License, Version 2.0.

//! How a Server keeps an instance's definition: a `configurationStore` holds
//! it durably and wins over the configuration file on restart, its key is
//! never silently replaced, and `persistConfig` decides whether accepted
//! changes are written back to the file, with configuration references kept
//! as written.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result};
use serde_json::{json, Value};

use super::definition_tests::{free_port, Running};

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
"#;

const EVEN_TICKS: &str = r#"
name: even-ticks
kind: drasi.continuous-model/query
bootstrap: none
inputs: [ticks]
config:
  query: MATCH (c:Counter) WHERE c.value % 2 = 0 RETURN c.value AS value
"#;

/// A Server configuration with the one `definition` instance, optionally
/// persisted in a redb configuration store in `directory`.
fn write_config(
    directory: &Path,
    port: u16,
    definition: &str,
    persist_config: bool,
    store: bool,
) -> Result<PathBuf> {
    let definition: serde_yaml::Value = serde_yaml::from_str(definition)?;
    let mut instance = json!({"definition": definition});
    if store {
        instance["configurationStore"] = json!({
            "kind": "redb",
            "path": directory.join("store.redb"),
            "keyFile": directory.join("store.key"),
        });
    }
    let config = json!({
        "host": "127.0.0.1",
        "port": port,
        "persistConfig": persist_config,
        "enableUi": false,
        "instances": [instance],
    });
    let path = directory.join("server.yaml");
    std::fs::write(&path, serde_yaml::to_string(&config)?)?;
    Ok(path)
}

async fn changes(server: &Running) -> Result<Vec<Value>> {
    let changes = server.get("/instances/counters/changes?after=0").await?;
    changes.as_array().cloned().context("changes")
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_configuration_store_seeds_once_and_wins_over_the_file_on_restart() -> Result<()> {
    let directory = tempfile::tempdir()?;
    let port = free_port()?;
    let config = write_config(directory.path(), port, DEFINITION, false, true)?;
    let seed = std::fs::read_to_string(&config)?;

    let server = Running::start(&config, port).await?;
    assert!(
        directory.path().join("store.key").is_file(),
        "the first start generates the store's key"
    );
    server.results("all-ticks").await?;
    let added = server
        .send(
            reqwest::Method::POST,
            "/instances/counters/continuous-models?requestId=add-even-ticks",
            EVEN_TICKS,
        )
        .await?;
    let revision = added["change"]["revision"].as_u64().context("revision")?;
    server.stop().await?;
    assert_eq!(
        std::fs::read_to_string(&config)?,
        seed,
        "without persistConfig the file keeps the seed"
    );

    // The file still has the seed definition; the store holds the change.
    let server = Running::start(&config, port).await?;
    server.results("even-ticks").await?;
    let exported = server.get("/instances/counters/definition").await?;
    assert!(
        exported["continuousModels"]["even-ticks"].is_object(),
        "{exported}"
    );
    let journal = changes(&server).await?;
    let last = journal.last().context("the journal survives the restart")?;
    assert_eq!(last["revision"].as_u64(), Some(revision));
    assert_eq!(last["requestId"], "add-even-ticks");
    server.stop().await
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_store_without_its_key_fails_closed() -> Result<()> {
    let directory = tempfile::tempdir()?;
    let port = free_port()?;
    let config = write_config(directory.path(), port, DEFINITION, false, true)?;
    Running::start(&config, port).await?.stop().await?;

    std::fs::remove_file(directory.path().join("store.key"))?;
    let error = match Running::start(&config, port).await {
        Ok(server) => {
            server.stop().await?;
            anyhow::bail!("a store whose key is missing must not open");
        }
        Err(error) => format!("{error:#}"),
    };
    assert!(
        error.contains("key file is missing for an existing configuration database"),
        "{error}"
    );
    assert!(
        !directory.path().join("store.key").exists(),
        "no replacement key is generated for an existing store"
    );
    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn without_persist_config_the_file_is_never_written() -> Result<()> {
    let directory = tempfile::tempdir()?;
    let port = free_port()?;
    let config = write_config(directory.path(), port, DEFINITION, false, false)?;
    let seed = std::fs::read_to_string(&config)?;
    let server = Running::start(&config, port).await?;
    server.results("all-ticks").await?;
    let added = server
        .send(
            reqwest::Method::POST,
            "/instances/counters/continuous-models",
            EVEN_TICKS,
        )
        .await?;
    assert!(added.get("writeBackError").is_none(), "{added}");
    server.results("even-ticks").await?;
    server.stop().await?;
    assert_eq!(std::fs::read_to_string(&config)?, seed);
    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_written_back_definition_keeps_its_configuration_references() -> Result<()> {
    const INTERVAL: &str = "DRASI_PERSISTENCE_TEST_TICK_INTERVAL";
    let referenced = DEFINITION.replace(
        "intervalMs: 50",
        &format!("intervalMs: ${{env:{INTERVAL}:-50}}"),
    );
    let directory = tempfile::tempdir()?;
    let port = free_port()?;
    let config = write_config(directory.path(), port, &referenced, true, false)?;
    let server = Running::start(&config, port).await?;
    server.results("all-ticks").await?;
    let added = server
        .send(
            reqwest::Method::POST,
            "/instances/counters/continuous-models",
            EVEN_TICKS,
        )
        .await?;
    assert!(added.get("writeBackError").is_none(), "{added}");
    server.stop().await?;

    let written: crate::config::DrasiServerConfig =
        serde_yaml::from_str(&std::fs::read_to_string(&config)?)?;
    let source = written.instances[0].definition_source()?;
    let definition = source.definition().context("written definition")?;
    assert!(definition.continuous_models.contains_key("even-ticks"));
    let ticks = serde_json::to_value(&definition.sources["ticks"])?;
    assert_eq!(
        ticks["config"]["intervalMs"],
        json!(format!("${{env:{INTERVAL}:-50}}")),
        "the reference is written back, not its value: {ticks}"
    );
    Ok(())
}

/// `persistConfig` writes back the component IDs the author wrote and no
/// other, so an ID DrasiLib allocated never becomes an authored one, and
/// the authored ID survives a write-back and a restart.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_write_back_keeps_exactly_the_authored_ids() -> Result<()> {
    const CHOSEN: &str = "6d0c9b8e-2f4a-4c1d-9e7b-3a5f0c2d1e47";
    let authored = DEFINITION
        .replace(
            "  id: counters\n",
            "  id: counters\n  allowExternalComponentIds: true\n",
        )
        .replace(
            "    kind: drasi.source/mock\n",
            &format!("    kind: drasi.source/mock\n    id: {CHOSEN}\n"),
        );
    let directory = tempfile::tempdir()?;
    let port = free_port()?;
    let config = write_config(directory.path(), port, &authored, true, false)?;
    let written_ids = |path: &Path| -> Result<Vec<(String, Option<String>)>> {
        let written: crate::config::DrasiServerConfig =
            serde_yaml::from_str(&std::fs::read_to_string(path)?)?;
        let source = written.instances[0].definition_source()?;
        let definition = source.definition().context("written definition")?;
        Ok(definition
            .components()
            .map(|(_, name, entry)| (name.clone(), entry.id.as_ref().map(|id| id.to_string())))
            .collect())
    };
    let server = Running::start(&config, port).await?;
    server.results("all-ticks").await?;
    let added = server
        .send(
            reqwest::Method::POST,
            "/instances/counters/continuous-models",
            EVEN_TICKS,
        )
        .await?;
    assert!(added.get("writeBackError").is_none(), "{added}");
    server.stop().await?;
    let expected = vec![
        ("ticks".to_string(), Some(CHOSEN.to_string())),
        ("all-ticks".to_string(), None),
        ("even-ticks".to_string(), None),
    ];
    let mut written = written_ids(&config)?;
    written.sort();
    let mut sorted = expected.clone();
    sorted.sort();
    assert_eq!(written, sorted);

    // A restart from the written file keeps the authored ID, and the next
    // write-back still writes only that one.
    let port = free_port()?;
    let restarted = std::fs::read_to_string(&config)?.replace(
        &format!("port: {}", server_port(&config)?),
        &format!("port: {port}"),
    );
    std::fs::write(&config, restarted)?;
    let server = Running::start(&config, port).await?;
    server.results("even-ticks").await?;
    let exact = server
        .get("/instances/counters/definition?exact=true")
        .await?;
    assert_eq!(exact["sources"]["ticks"]["id"], json!(CHOSEN));
    let (status, removed) = server
        .request(
            reqwest::Method::DELETE,
            "/instances/counters/continuous-models/all-ticks",
            None,
        )
        .await?;
    assert!(status.is_success(), "{status} {removed}");
    assert!(removed["data"].get("writeBackError").is_none(), "{removed}");
    server.stop().await?;
    let mut written = written_ids(&config)?;
    written.sort();
    assert_eq!(
        written,
        vec![
            ("even-ticks".to_string(), None),
            ("ticks".to_string(), Some(CHOSEN.to_string())),
        ]
    );
    Ok(())
}

/// The `port` a written Server configuration names.
fn server_port(config: &Path) -> Result<u16> {
    let written: crate::config::DrasiServerConfig =
        serde_yaml::from_str(&std::fs::read_to_string(config)?)?;
    match written.port {
        crate::api::models::ConfigValue::Static(port) => Ok(port),
        other => anyhow::bail!("a static port, not {other:?}"),
    }
}
