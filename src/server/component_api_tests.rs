// Copyright 2026 The Drasi Authors.
// Licensed under the Apache License, Version 2.0.

//! The per-component-type endpoints: each component is created, read,
//! replaced, updated and removed in the format of its definition entry, and
//! every edit is a journaled configuration change.

use std::time::Duration;

use anyhow::{Context, Result};
use reqwest::{Method, StatusCode};
use serde_json::{json, Value};

use super::definition_tests::{free_port, write_config_with, Running};

const BASE: &str = "/instances/counters";

fn definition(index_directory: &std::path::Path, http_port: u16) -> String {
    format!(
        r#"
version: 1
instance:
  id: counters
  allowExternalComponentIds: true
stateStores:
  main:
    kind: drasi.state-store/rocksdb
    config:
      path: {index}
sources:
  ticks:
    kind: drasi.source/mock
    config:
      dataType: {{type: counter}}
      intervalMs: 50
  inbox:
    kind: drasi.source/http
    config:
      host: 127.0.0.1
      port: {http_port}
continuousModels:
  all-ticks:
    kind: drasi.continuous-model/query
    bootstrap: none
    inputs: [ticks]
    config:
      query: MATCH (c:Counter) RETURN c.value AS value
  inbox-items:
    kind: drasi.continuous-model/query
    bootstrap: none
    inputs: [inbox]
    config:
      query: MATCH (i:Item) RETURN i.n AS n
reactions:
  printer:
    kind: drasi.reaction/log
    inputs: [all-ticks]
"#,
        index = index_directory.display(),
    )
}

async fn start() -> Result<(tempfile::TempDir, Running)> {
    let directory = tempfile::tempdir()?;
    let port = free_port()?;
    let text = definition(&directory.path().join("index"), free_port()?);
    let config = write_config_with(directory.path(), port, &text)?;
    let server = Running::start(&config, port).await?;
    server.results("all-ticks").await?;
    Ok((directory, server))
}

async fn revision(server: &Running) -> Result<u64> {
    server.get(&format!("{BASE}/runtime")).await?["revision"]
        .as_u64()
        .context("revision")
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn runtime_and_status_report_role_kind_and_query_behavior() -> Result<()> {
    let directory = tempfile::tempdir()?;
    let port = free_port()?;
    let text = definition(&directory.path().join("index"), free_port()?).replacen(
        "continuousModels:\n",
        "continuousModels:\n  ordered:\n    kind: drasi.continuous-model/source-time-merge\n    inputs: [inbox]\n    stateStore: memory\n    config:\n      reorderWindowMs: 5000\n      maxWaitMs: 30000\n      idleTimeoutMs: 60000\n      maxBufferedEvents: 100000\n      maxBufferedBytes: 268435456\n      latePolicy: route\n",
        1,
    );
    let config = write_config_with(directory.path(), port, &text)?;
    let server = Running::start(&config, port).await?;
    server.results("all-ticks").await?;
    let runtime = server.get(&format!("{BASE}/runtime")).await?;
    for (name, section, role, kind, query) in [
        ("ticks", "sources", "source", "drasi.source/mock", false),
        (
            "ordered",
            "continuous-models",
            "continuousModel",
            "drasi.continuous-model/source-time-merge",
            false,
        ),
        (
            "all-ticks",
            "continuous-models",
            "continuousModel",
            "drasi.continuous-model/query",
            true,
        ),
        (
            "printer",
            "reactions",
            "reaction",
            "drasi.reaction/log",
            false,
        ),
    ] {
        let component = runtime["components"]
            .as_array()
            .context("components")?
            .iter()
            .find(|component| component["name"] == name)
            .context("component")?;
        let status = server
            .get(&format!("{BASE}/{section}/{name}/status"))
            .await?;
        for value in [component, &status] {
            assert_eq!(value["role"], role);
            assert_eq!(value["kind"], kind);
            assert_eq!(value["status"], "Running");
            assert_eq!(value["continuousQuery"].as_bool().unwrap_or(false), query);
            if !query {
                assert!(value.get("continuousQuery").is_none());
            }
            assert!(value.get("semanticKind").is_none());
            assert!(value.get("componentType").is_none());
        }
        let events = server
            .get(&format!("{BASE}/{section}/{name}/events"))
            .await?;
        let events = events.as_array().context("events")?;
        assert!(!events.is_empty());
        for event in events {
            assert_eq!(event["role"], role);
            assert_eq!(event["kind"], kind);
            assert!(event.get("componentType").is_none());
        }
    }
    let store = runtime["resources"]
        .as_array()
        .context("resources")?
        .iter()
        .find(|resource| resource["name"] == "main")
        .context("declared state store")?;
    assert_eq!(store["role"], "stateStore");
    assert_eq!(store["kind"], "drasi.state-store/rocksdb");
    let logs = tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            let logs = server
                .get(&format!("{BASE}/reactions/printer/logs"))
                .await?;
            if logs.as_array().is_some_and(|logs| !logs.is_empty()) {
                return Ok::<_, anyhow::Error>(logs);
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .context("reaction wrote no component logs")??;
    for log in logs.as_array().context("logs")? {
        assert_eq!(log["role"], "reaction");
        assert_eq!(log["kind"], "drasi.reaction/log");
        assert!(log.get("componentType").is_none());
    }
    server.stop().await
}

/// The change `response` reports is the journal's entry for its revision.
async fn assert_journaled(server: &Running, response: &Value) -> Result<()> {
    let revision = response["revision"].as_u64().context("revision")?;
    let journal = server
        .get(&format!("{BASE}/changes?after={}", revision - 1))
        .await?;
    assert_eq!(journal[0], response["change"], "{journal}");
    Ok(())
}

/// Creates, reads, replaces, updates and removes one component of a
/// collection, checking each step against its definition entry.
async fn round_trip(
    server: &Running,
    collection: &str,
    section: &str,
    created: &str,
    replaced: &str,
    patch: &str,
    expect: impl Fn(&Value, &str),
) -> Result<()> {
    let path = format!("{BASE}/{collection}");
    let before = revision(server).await?;

    let (status, body) = server.request(Method::POST, &path, Some(created)).await?;
    assert_eq!(status, StatusCode::CREATED, "{collection}: {body}");
    let response = &body["data"];
    let name = response["component"]["name"]
        .as_str()
        .context("name")?
        .to_string();
    assert!(response["revision"].as_u64() > Some(before));
    assert_journaled(server, response).await?;
    let read = server.get(&format!("{path}/{name}")).await?;
    assert_eq!(read, response["component"]);
    expect(&read, "created");
    let exported = server.get(&format!("{BASE}/definition")).await?;
    let mut entry = read.clone();
    entry.as_object_mut().context("entry")?.remove("name");
    assert_eq!(exported[section][&name], entry, "one format");

    let (status, body) = server
        .request(Method::PUT, &format!("{path}/{name}"), Some(replaced))
        .await?;
    assert_eq!(status, StatusCode::OK, "{collection}: {body}");
    assert_journaled(server, &body["data"]).await?;
    expect(&server.get(&format!("{path}/{name}")).await?, "replaced");

    let (status, body) = server
        .request(Method::PATCH, &format!("{path}/{name}"), Some(patch))
        .await?;
    assert_eq!(status, StatusCode::OK, "{collection}: {body}");
    assert_journaled(server, &body["data"]).await?;
    expect(&server.get(&format!("{path}/{name}")).await?, "patched");

    let (status, body) = server
        .request(Method::DELETE, &format!("{path}/{name}"), None)
        .await?;
    assert_eq!(status, StatusCode::OK, "{collection}: {body}");
    assert!(body["data"].get("component").is_none());
    assert_journaled(server, &body["data"]).await?;
    let (status, _) = server
        .request(Method::GET, &format!("{path}/{name}"), None)
        .await?;
    assert_eq!(status, StatusCode::NOT_FOUND);
    Ok(())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn each_role_round_trips_in_its_definition_format() -> Result<()> {
    let (_directory, server) = start().await?;

    round_trip(
        &server,
        "sources",
        "sources",
        "name: extra\nkind: drasi.source/mock\ndescription: more ticks\nconfig: {dataType: {type: counter}, intervalMs: 100}",
        "kind: drasi.source/mock\nconfig: {dataType: {type: counter}, intervalMs: 200}",
        "config: {intervalMs: 300}",
        |source, step| match step {
            "created" => {
                assert_eq!(source["description"], "more ticks");
                assert_eq!(source["config"]["intervalMs"], 100);
            }
            "replaced" => {
                assert!(source.get("description").is_none(), "a replacement is whole: {source}");
                assert_eq!(source["config"]["intervalMs"], 200);
            }
            _ => {
                assert_eq!(source["config"]["intervalMs"], 300);
                assert_eq!(source["config"]["dataType"]["type"], "counter", "a patch merges");
            }
        },
    )
    .await?;

    let query = |condition: &str| {
        format!("kind: drasi.continuous-model/query\nbootstrap: none\ninputs: [ticks]\nconfig: {{query: 'MATCH (c:Counter) WHERE {condition} RETURN c.value AS value'}}")
    };
    round_trip(
        &server,
        "continuous-models",
        "continuousModels",
        &format!("name: big-ticks\n{}", query("c.value > 10")),
        &query("c.value > 20"),
        "description: over twenty",
        |query, step| {
            let text = query["config"]["query"].as_str().unwrap_or_default();
            match step {
                "created" => assert!(text.contains("> 10"), "{query}"),
                "replaced" => assert!(text.contains("> 20"), "{query}"),
                _ => {
                    assert!(text.contains("> 20"), "{query}");
                    assert_eq!(query["description"], "over twenty");
                }
            }
        },
    )
    .await?;

    round_trip(
        &server,
        "reactions",
        "reactions",
        "name: second-printer\nkind: drasi.reaction/log\ninputs: [all-ticks]",
        "kind: drasi.reaction/log\ninputs: [all-ticks]\ndescription: replaced",
        "autoStart: false",
        |reaction, step| {
            assert_eq!(reaction["inputs"], json!(["all-ticks"]));
            if step != "created" {
                assert_eq!(reaction["description"], "replaced");
            }
        },
    )
    .await?;

    round_trip(
        &server,
        "bootstrap-providers",
        "bootstrapProviders",
        "name: seed\nkind: drasi.bootstrap-provider/mock",
        "kind: drasi.bootstrap-provider/mock\ndescription: replaced",
        "description: patched",
        |provider, step| match step {
            "created" => assert!(provider.get("description").is_none()),
            "replaced" => assert_eq!(provider["description"], "replaced"),
            _ => assert_eq!(provider["description"], "patched"),
        },
    )
    .await?;

    // No service plugin is registered: the collection lists nothing and
    // refuses an unknown kind at its place.
    assert_eq!(server.get(&format!("{BASE}/services")).await?, json!([]));
    let (status, body) = server
        .request(
            Method::POST,
            &format!("{BASE}/services"),
            Some("name: helper\nkind: example/missing"),
        )
        .await?;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{body}");
    assert!(
        body["issues"]
            .as_array()
            .context("issues")?
            .iter()
            .any(|issue| issue["location"]
                .as_str()
                .is_some_and(|location| location.starts_with("services.helper"))),
        "{body}"
    );

    // Every continuous model, a Continuous Query included, is in one
    // collection; the definition's own components are untouched.
    let models = server.get(&format!("{BASE}/continuous-models")).await?;
    assert_eq!(models.as_array().map(Vec::len), Some(2));
    let client = reqwest::Client::builder().no_proxy().build()?;
    for removed in ["queries", "transformers"] {
        let response = client
            .get(format!("{}{BASE}/{removed}", server.base))
            .send()
            .await?;
        assert_eq!(response.status(), StatusCode::NOT_FOUND, "/{removed}");
    }
    let sources = server.get(&format!("{BASE}/sources")).await?;
    assert_eq!(sources.as_array().map(Vec::len), Some(2));
    server.stop().await
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn edits_are_merges_with_idempotency_revisions_and_located_errors() -> Result<()> {
    let (_directory, server) = start().await?;
    let reactions = format!("{BASE}/reactions");

    let body = "name: audit\nkind: drasi.reaction/log\ninputs: [all-ticks]";
    let first = server
        .send(
            Method::POST,
            &format!("{reactions}?requestId=add-audit"),
            body,
        )
        .await?;
    let replay = server
        .send(
            Method::POST,
            &format!("{reactions}?requestId=add-audit"),
            body,
        )
        .await?;
    assert_eq!(
        replay["change"], first["change"],
        "a replay is the same change"
    );
    let (status, duplicate) = server.request(Method::POST, &reactions, Some(body)).await?;
    assert_eq!(status, StatusCode::CONFLICT, "{duplicate}");
    let (status, clash) = server
        .request(
            Method::POST,
            &reactions,
            Some("name: ticks\nkind: drasi.reaction/log\ninputs: [all-ticks]"),
        )
        .await?;
    assert_eq!(status, StatusCode::CONFLICT, "names are unique: {clash}");

    let current = revision(&server).await?;
    let (status, stale) = server
        .request(
            Method::PATCH,
            &format!("{reactions}/audit?expectedRevision={}", current - 1),
            Some("description: stale"),
        )
        .await?;
    assert_eq!(status, StatusCode::CONFLICT, "{stale}");
    assert_eq!(stale["code"], "CONFIGURATION_CONFLICT");
    let updated = server
        .send(
            Method::PATCH,
            &format!("{reactions}/audit?expectedRevision={current}"),
            "description: current",
        )
        .await?;
    assert_eq!(updated["revision"].as_u64(), Some(current + 1));

    // A merge of one entry leaves every other component as it is.
    let exported = server.get(&format!("{BASE}/definition")).await?;
    assert!(exported["reactions"]["printer"].is_object(), "{exported}");
    assert_eq!(
        exported["continuousModels"].as_object().map(|t| t.len()),
        Some(2)
    );

    // Problems are reported at their place in the definition.
    let (status, invalid) = server
        .request(
            Method::POST,
            &format!("{BASE}/sources"),
            Some("name: broken\nkind: drasi.source/mock\nconfg: {}"),
        )
        .await?;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{invalid}");
    assert_eq!(
        invalid["issues"][0]["location"], "sources.broken.confg",
        "{invalid}"
    );
    let (status, invalid) = server
        .request(
            Method::PUT,
            &format!("{BASE}/continuous-models/all-ticks"),
            Some("kind: drasi.continuous-model/query\nbootstrap: none\ninputs: [nowhere]\nconfig: {query: 'MATCH (c:Counter) RETURN c'}"),
        )
        .await?;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{invalid}");
    assert!(
        invalid["issues"]
            .as_array()
            .context("issues")?
            .iter()
            .any(|issue| issue["location"]
                .as_str()
                .is_some_and(|location| location.starts_with("continuousModels.all-ticks.inputs"))),
        "{invalid}"
    );
    let (status, invalid) = server
        .request(
            Method::POST,
            &format!("{BASE}/continuous-models"),
            Some("name: not-a-model\nkind: drasi.reaction/log\ninputs: [ticks]"),
        )
        .await?;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{invalid}");
    assert_eq!(
        invalid["issues"][0]["location"],
        "continuousModels.not-a-model.kind"
    );

    // A removal that would leave a reader without its input lists it.
    let (status, refused) = server
        .request(Method::DELETE, &format!("{BASE}/sources/ticks"), None)
        .await?;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{refused}");
    assert!(
        refused["issues"].to_string().contains("all-ticks"),
        "{refused}"
    );
    server.stop().await
}

/// A component that could not work is refused before anything is stored:
/// each problem at the field that asks for it, naming its rule.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn an_incompatible_component_is_refused_at_its_fields_with_its_rules() -> Result<()> {
    let (_directory, server) = start().await?;
    let before = revision(&server).await?;
    let (status, refused) = server
        .request(
            Method::POST,
            &format!("{BASE}/continuous-models"),
            Some("name: kept\nkind: drasi.continuous-model/query\nbootstrap: none\nstateStore: main\ninputs: [ticks]\nconfig: {query: 'MATCH (c:Counter) RETURN c.value AS value'}"),
        )
        .await?;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{refused}");
    assert_eq!(refused["code"], "INVALID_REQUEST");
    let issues: Vec<(&str, &str)> = refused["issues"]
        .as_array()
        .context("issues")?
        .iter()
        .map(|issue| {
            (
                issue["location"].as_str().unwrap_or_default(),
                issue["rule"].as_str().unwrap_or_default(),
            )
        })
        .collect();
    assert_eq!(
        issues,
        [
            // The mock source numbers its changes again in each process.
            ("continuousModels.kept.inputs[0].from", "M1.a"),
            // Its data in `main` would not be found again: the instance's
            // configuration is in memory and the query has no `id`.
            ("continuousModels.kept.stateStore", "M1.i"),
        ],
        "{refused}"
    );
    assert_eq!(revision(&server).await?, before);
    server.stop().await
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn removing_a_component_with_durable_data_asks_for_no_data_decision() -> Result<()> {
    let (_directory, server) = start().await?;
    server
        .send(
            Method::POST,
            &format!("{BASE}/continuous-models"),
            // Its data in `main` is found again after a restart: it has an
            // `id` of its own and reads `ticks` through a persistent channel.
            "name: kept\nid: 3f0c6d52-8a51-4c4e-9a43-6c1d2b7e9f10\nkind: drasi.continuous-model/query\nbootstrap: none\nstateStore: main\ninputs: [{from: ticks, pipe: {kind: qos, stateStore: main, capacity: 1024}}]\nconfig: {query: 'MATCH (c:Counter) RETURN c.value AS value'}",
        )
        .await?;
    tokio::time::timeout(Duration::from_secs(30), async {
        while server
            .get(&format!("{BASE}/continuous-models/kept/status"))
            .await?["status"]
            != "Running"
        {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        anyhow::Ok(())
    })
    .await
    .context("the query did not start")??;
    let before = revision(&server).await?;

    // Deleting a component always erases what it holds, so no decision
    // about its data is asked for. The removal reaches the recovery domain
    // of the store, which DrasiLib does not retire in part while running.
    let (status, refused) = server
        .request(
            Method::DELETE,
            &format!("{BASE}/continuous-models/kept"),
            None,
        )
        .await?;
    assert_eq!(status, StatusCode::CONFLICT, "{refused}");
    assert_eq!(refused["code"], "CONFIGURATION_TRANSITION_REQUIRED");
    assert!(
        refused["message"]
            .as_str()
            .is_some_and(|message| message.contains("?retire=true") && !message.contains("data")),
        "{refused}"
    );
    assert_eq!(revision(&server).await?, before);
    server.stop().await
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn data_pushed_through_the_server_reaches_an_http_source() -> Result<()> {
    let (_directory, server) = start().await?;
    let event = json!({"operation": "insert", "timestamp": 1_700_000_000_000_000_000u64, "element": {
        "type": "node", "id": "e1", "labels": ["Item"], "properties": {"n": 7}
    }});
    let client = reqwest::Client::builder().no_proxy().build()?;
    let pushed = tokio::time::timeout(Duration::from_secs(30), async {
        loop {
            let response = client
                .post(format!("{}{BASE}/sources/inbox/push", server.base))
                .json(&event)
                .send()
                .await?;
            if response.status().is_success() {
                return anyhow::Ok(());
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    })
    .await;
    pushed.context("the source accepted no push")??;
    let rows = server.results("inbox-items").await?;
    assert_eq!(rows, vec![json!({"n": 7})]);

    let response = client
        .post(format!("{}{BASE}/sources/ticks/push", server.base))
        .json(&event)
        .send()
        .await?;
    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
    let body: Value = response.json().await?;
    assert!(
        body["message"]
            .as_str()
            .is_some_and(|message| message.contains("drasi.source/http")),
        "{body}"
    );
    server.stop().await
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_server_serves_no_continuous_model_results() -> Result<()> {
    let (_directory, server) = start().await?;
    for path in ["results", "attach"] {
        let response = reqwest::Client::builder()
            .no_proxy()
            .build()?
            .get(format!(
                "{}{BASE}/continuous-models/all-ticks/{path}",
                server.base
            ))
            .send()
            .await?;
        assert_eq!(response.status(), StatusCode::NOT_FOUND, "{path}");
    }
    server.stop().await
}

/// Every collection has start, stop, events and logs. DrasiLib starts and
/// stops sources, continuous models and reactions; it has no such operation
/// for a bootstrap provider or a service. A missing component of any type
/// is a 404.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn every_collection_has_lifecycle_events_and_logs() -> Result<()> {
    let (_directory, server) = start().await?;
    server
        .send(
            Method::POST,
            &format!("{BASE}/bootstrap-providers"),
            "name: seed\nkind: drasi.bootstrap-provider/mock",
        )
        .await?;
    let model = format!("{BASE}/continuous-models/all-ticks");
    server
        .send(Method::POST, &format!("{model}/stop"), "")
        .await?;
    tokio::time::timeout(Duration::from_secs(30), async {
        while server.get(&format!("{model}/status")).await?["status"] != "Stopped" {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        anyhow::Ok(())
    })
    .await
    .context("the continuous model did not stop")??;
    server
        .send(Method::POST, &format!("{model}/start"), "")
        .await?;
    let events = server.get(&format!("{model}/events")).await?;
    assert!(
        events
            .as_array()
            .context("events")?
            .iter()
            .any(|event| event["status"] == "Stopped"
                && event["role"] == "continuousModel"
                && event["kind"] == "drasi.continuous-model/query"),
        "{events}"
    );
    assert!(server.get(&format!("{model}/logs")).await?.is_array());

    let seed = format!("{BASE}/bootstrap-providers/seed");
    assert!(server.get(&format!("{seed}/events")).await?.is_array());
    assert!(server.get(&format!("{seed}/logs")).await?.is_array());
    for action in ["start", "stop"] {
        let (status, body) = server
            .request(Method::POST, &format!("{seed}/{action}"), None)
            .await?;
        assert_eq!(status, StatusCode::NOT_IMPLEMENTED, "{action}: {body}");
        assert_eq!(body["code"], "OPERATION_NOT_SUPPORTED");
    }

    for (path, code) in [
        (
            "continuous-models/missing/events",
            "CONTINUOUS_MODEL_NOT_FOUND",
        ),
        (
            "continuous-models/missing/start",
            "CONTINUOUS_MODEL_NOT_FOUND",
        ),
        ("reactions/missing/logs", "REACTION_NOT_FOUND"),
        ("bootstrap-providers/missing/logs", "COMPONENT_NOT_FOUND"),
        ("services/missing/events", "COMPONENT_NOT_FOUND"),
    ] {
        let method = if path.ends_with("start") {
            Method::POST
        } else {
            Method::GET
        };
        let (status, body) = server
            .request(method, &format!("{BASE}/{path}"), None)
            .await?;
        assert_eq!(status, StatusCode::NOT_FOUND, "{path}: {body}");
        assert_eq!(body["code"], code, "{path}");
    }
    server.stop().await
}

/// Reads `response`, a server-sent event stream, until a data frame that
/// `accept` takes, or until the stream ends (`None`).
async fn next_frame(
    response: &mut reqwest::Response,
    buffer: &mut String,
    accept: impl Fn(&Value) -> bool,
) -> Result<Option<Value>> {
    loop {
        while let Some(end) = buffer.find("\n\n") {
            let event: String = buffer.drain(..end + 2).collect();
            for line in event.lines() {
                if let Some(data) = line.strip_prefix("data:") {
                    let frame: Value = serde_json::from_str(data.trim())?;
                    if accept(&frame) {
                        return Ok(Some(frame));
                    }
                }
            }
        }
        match response.chunk().await? {
            Some(chunk) => buffer.push_str(&String::from_utf8_lossy(&chunk)),
            None => return Ok(None),
        }
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_live_view_is_relayed_from_the_servers_own_reaction() -> Result<()> {
    let (_directory, server) = start().await?;
    let client = reqwest::Client::builder().no_proxy().build()?;
    let before = revision(&server).await?;
    let open = |name: &str| {
        let request = client.get(format!("{}{BASE}/live/{name}/events", server.base));
        async move {
            let response = request.send().await?;
            let status = response.status();
            anyhow::ensure!(status.is_success(), "{status}: {}", response.text().await?);
            anyhow::Ok(response)
        }
    };

    // The first view sets up the Server's reaction, which reads the query.
    let mut ticks = open("all-ticks").await?;
    assert_eq!(ticks.headers()["content-type"], "text/event-stream");
    let mut buffer = String::new();
    let frame = tokio::time::timeout(
        Duration::from_secs(30),
        next_frame(&mut ticks, &mut buffer, |frame| {
            frame.get("changes").is_some()
        }),
    )
    .await??
    .context("a frame of the view")?;
    assert_eq!(frame["output"]["alias"], "all-ticks");
    let snapshot = client
        .get(format!("{}{BASE}/live/all-ticks/snapshot", server.base))
        .send()
        .await?;
    assert_eq!(snapshot.status(), StatusCode::OK);
    assert!(snapshot.headers().contains_key("x-drasi-output-epoch"));
    let rows: Value = snapshot.json().await?;
    assert!(
        rows.as_array().is_some_and(|rows| !rows.is_empty()),
        "{rows}"
    );

    // The reaction is the Server's own: shown with its owner at runtime,
    // journaled with it, and never part of the definition.
    let runtime = server.get(&format!("{BASE}/runtime")).await?;
    let reaction = runtime["components"]
        .as_array()
        .context("components")?
        .iter()
        .find(|component| component["name"] == crate::live_view::LIVE_VIEW_REACTION)
        .cloned()
        .context("the live-view reaction")?;
    assert_eq!(reaction["owner"], "drasi-server");
    let journal = server
        .get(&format!("{BASE}/changes?after={before}"))
        .await?;
    assert_eq!(journal[0]["owner"], "drasi-server", "{journal}");
    let exported = server.get(&format!("{BASE}/definition")).await?;
    assert!(exported["reactions"]
        .get(crate::live_view::LIVE_VIEW_REACTION)
        .is_none());
    assert!(exported.get("secretStores").is_none(), "{exported}");

    // The reaction requires the token of this run, which only the relay
    // presents: another local process cannot read it.
    let core = server
        .instances
        .get("counters")
        .await
        .context("the instance")?;
    let desired = core.desired_configuration()?.desired;
    let port = desired
        .topology
        .components
        .iter()
        .find(|component| component.name.as_str() == crate::live_view::LIVE_VIEW_REACTION)
        .and_then(|component| match &component.construction {
            drasi_lib::graph::ComponentConstruction::Factory(specification) => specification
                .configuration
                .get("port")
                .and_then(drasi_lib::graph::ConfigurationValue::literal)
                .and_then(|port| port.as_u64()),
            _ => None,
        })
        .context("the reaction's port")?;
    let direct = client
        .get(format!("http://127.0.0.1:{port}/events"))
        .send()
        .await?;
    assert_eq!(direct.status(), StatusCode::UNAUTHORIZED);
    assert!(desired.providers.iter().any(|provider| {
        provider.name == crate::live_view::LIVE_VIEW_SECRETS
            && provider.owner.as_deref() == Some("drasi-server")
    }));
    let reactions = server.get(&format!("{BASE}/reactions")).await?;
    assert_eq!(reactions.as_array().map(Vec::len), Some(1), "{reactions}");
    // The Server's secret store is in the Server's scope, not the author's:
    // the author's components cannot read the token.
    let (status, refused) = server
        .request(
            Method::POST,
            &format!("{BASE}/reactions"),
            Some(&format!(
                "name: copy\nkind: drasi.reaction/sse\ninputs: [all-ticks]\nconfig: {{host: 127.0.0.1, port: {}, authToken: '${{secret:{}/{}}}'}}",
                free_port()?,
                crate::live_view::LIVE_VIEW_SECRETS,
                crate::live_view::LIVE_VIEW_TOKEN
            )),
        )
        .await?;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{refused}");
    assert_eq!(
        refused["issues"][0]["location"], "reactions.copy.config.authToken",
        "{refused}"
    );
    assert_eq!(refused["issues"][0]["rule"], "R3", "{refused}");
    let (status, _) = server
        .request(
            Method::GET,
            &format!(
                "{BASE}/live/{}/events",
                crate::live_view::LIVE_VIEW_REACTION
            ),
            None,
        )
        .await?;
    assert_eq!(status, StatusCode::NOT_FOUND);

    // A second view adds an input, which recreates the reaction: the first
    // view's stream ends, and it reconnects.
    let mut items = open("inbox-items").await?;
    let ended = tokio::time::timeout(
        Duration::from_secs(30),
        next_frame(&mut ticks, &mut buffer, |_| false),
    )
    .await??;
    assert!(ended.is_none(), "the first view's stream ends");
    drop(items.chunk().await);
    // The reaction's inputs; `None` once the reaction is gone.
    let inputs = |core: &drasi_lib::DrasiLib| -> Result<Option<Vec<String>>> {
        let desired = core.desired_configuration()?.desired;
        let Some(reaction) = desired
            .topology
            .components
            .iter()
            .find(|component| component.name.as_str() == crate::live_view::LIVE_VIEW_REACTION)
        else {
            return Ok(None);
        };
        let mut names: Vec<String> = desired
            .topology
            .relationships
            .iter()
            .filter(|edge| &edge.definition.to.component == reaction.descriptor.id())
            .filter_map(|edge| {
                desired
                    .topology
                    .components
                    .iter()
                    .find(|component| component.descriptor.id() == &edge.definition.from.component)
                    .map(|component| component.name.to_string())
            })
            .collect();
        names.sort();
        Ok(Some(names))
    };
    assert_eq!(
        inputs(&core)?,
        Some(vec!["all-ticks".to_string(), "inbox-items".to_string()])
    );

    // The inputs follow the views: once they all close, the reaction, which
    // reads at least one input, goes; its secret store stays.
    drop(ticks);
    drop(items);
    tokio::time::timeout(Duration::from_secs(30), async {
        while inputs(&core)?.is_some() {
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
        anyhow::Ok(())
    })
    .await
    .context("the reaction of closed views stayed")??;
    assert!(core
        .desired_configuration()?
        .desired
        .providers
        .iter()
        .any(|provider| provider.name == crate::live_view::LIVE_VIEW_SECRETS));
    server.stop().await
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_component_edit_can_replace_or_restart_the_component() -> Result<()> {
    let (_directory, server) = start().await?;
    let reactions = format!("{BASE}/reactions");
    let printer = server
        .get(&format!("{reactions}/printer?exact=true"))
        .await?;
    let id = printer["id"].as_str().context("id")?.to_string();
    let body = "kind: drasi.reaction/log\ninputs: [all-ticks]";

    // The same entry with `replace` recreates the component: the change has
    // no operation and the directive by ID.
    let replaced = server
        .send(
            Method::PUT,
            &format!("{reactions}/printer?replace=true"),
            body,
        )
        .await?;
    assert_eq!(replaced["change"]["directives"], json!([{"replace": [id]}]));
    assert!(replaced["change"]["operations"]
        .as_array()
        .is_some_and(Vec::is_empty));
    assert_journaled(&server, &replaced).await?;

    // A change of its inputs with `replace`, for a factory that binds its
    // own inputs.
    let rebound = server
        .send(
            Method::PATCH,
            &format!("{reactions}/printer?replace=true"),
            "inputs: [inbox-items]",
        )
        .await?;
    assert_eq!(rebound["change"]["directives"], json!([{"replace": [id]}]));
    assert_eq!(rebound["component"]["inputs"], json!(["inbox-items"]));

    let restarted = server
        .send(
            Method::PATCH,
            &format!("{reactions}/printer?restart=true"),
            "{}",
        )
        .await?;
    assert_eq!(
        restarted["change"]["directives"],
        json!([{"restart": [id]}])
    );
    assert!(restarted["revision"].as_u64() > rebound["revision"].as_u64());

    // A removal keeps nothing to replace or restart.
    let (status, refused) = server
        .request(
            Method::DELETE,
            &format!("{reactions}/printer?restart=true"),
            None,
        )
        .await?;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{refused}");
    assert!(server.get(&format!("{reactions}/printer")).await.is_ok());
    server.stop().await
}
