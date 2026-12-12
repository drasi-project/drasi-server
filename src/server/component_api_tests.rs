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
storage:
  main:
    kind: drasi.rocksdb/indexes
    config:
      path: {index}
sources:
  ticks:
    kind: drasi.standard/mock
    config:
      dataType: {{type: counter}}
      intervalMs: 50
  inbox:
    kind: drasi.network/http-source
    config:
      host: 127.0.0.1
      port: {http_port}
transformers:
  all-ticks:
    kind: drasi.query/indexed
    bootstrap: none
    inputs: [ticks]
    config:
      query: MATCH (c:Counter) RETURN c.value AS value
  inbox-items:
    kind: drasi.query/indexed
    bootstrap: none
    inputs: [inbox]
    config:
      query: MATCH (i:Item) RETURN i.n AS n
reactions:
  printer:
    kind: drasi.standard/log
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
async fn each_component_type_round_trips_in_its_definition_format() -> Result<()> {
    let (_directory, server) = start().await?;

    round_trip(
        &server,
        "sources",
        "sources",
        "name: extra\nkind: drasi.standard/mock\ndescription: more ticks\nconfig: {dataType: {type: counter}, intervalMs: 100}",
        "kind: drasi.standard/mock\nconfig: {dataType: {type: counter}, intervalMs: 200}",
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
        format!("kind: drasi.query/indexed\nbootstrap: none\ninputs: [ticks]\nconfig: {{query: 'MATCH (c:Counter) WHERE {condition} RETURN c.value AS value'}}")
    };
    round_trip(
        &server,
        "queries",
        "transformers",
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
        "transformers",
        "transformers",
        &format!("name: small-ticks\n{}", query("c.value < 10")),
        &query("c.value < 5"),
        "description: under five",
        |query, step| {
            let text = query["config"]["query"].as_str().unwrap_or_default();
            assert!(
                text.contains(if step == "created" { "< 10" } else { "< 5" }),
                "{query}"
            );
        },
    )
    .await?;

    round_trip(
        &server,
        "reactions",
        "reactions",
        "name: second-printer\nkind: drasi.standard/log\ninputs: [all-ticks]",
        "kind: drasi.standard/log\ninputs: [all-ticks]\ndescription: replaced",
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
        "name: seed\nkind: drasi.standard/mock-bootstrap",
        "kind: drasi.standard/mock-bootstrap\ndescription: replaced",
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

    // The collections partition the transformers: every query is a
    // transformer; the definition's own components are untouched.
    let queries = server.get(&format!("{BASE}/queries")).await?;
    let transformers = server.get(&format!("{BASE}/transformers")).await?;
    assert_eq!(queries, transformers);
    assert_eq!(queries.as_array().map(Vec::len), Some(2));
    let sources = server.get(&format!("{BASE}/sources")).await?;
    assert_eq!(sources.as_array().map(Vec::len), Some(2));
    server.stop().await
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn edits_are_merges_with_idempotency_revisions_and_located_errors() -> Result<()> {
    let (_directory, server) = start().await?;
    let reactions = format!("{BASE}/reactions");

    let body = "name: audit\nkind: drasi.standard/log\ninputs: [all-ticks]";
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
            Some("name: ticks\nkind: drasi.standard/log\ninputs: [all-ticks]"),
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
        exported["transformers"].as_object().map(|t| t.len()),
        Some(2)
    );

    // Problems are reported at their place in the definition.
    let (status, invalid) = server
        .request(
            Method::POST,
            &format!("{BASE}/sources"),
            Some("name: broken\nkind: drasi.standard/mock\nconfg: {}"),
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
            &format!("{BASE}/queries/all-ticks"),
            Some("kind: drasi.query/indexed\nbootstrap: none\ninputs: [nowhere]\nconfig: {query: 'MATCH (c:Counter) RETURN c'}"),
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
                .is_some_and(|location| location.starts_with("transformers.all-ticks.inputs"))),
        "{invalid}"
    );
    let (status, invalid) = server
        .request(
            Method::POST,
            &format!("{BASE}/queries"),
            Some("name: not-a-query\nkind: drasi.standard/log\ninputs: [ticks]"),
        )
        .await?;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{invalid}");
    assert_eq!(
        invalid["issues"][0]["location"],
        "transformers.not-a-query.kind"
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

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn removing_a_component_with_durable_data_needs_its_decisions() -> Result<()> {
    let (_directory, server) = start().await?;
    server
        .send(
            Method::POST,
            &format!("{BASE}/queries"),
            "name: kept\nkind: drasi.query/indexed\nbootstrap: none\nstorage: main\ninputs: [ticks]\nconfig: {query: 'MATCH (c:Counter) RETURN c.value AS value'}",
        )
        .await?;
    let before = revision(&server).await?;

    let (status, refused) = server
        .request(Method::DELETE, &format!("{BASE}/queries/kept"), None)
        .await?;
    assert_eq!(status, StatusCode::BAD_REQUEST, "{refused}");
    assert!(
        refused["message"]
            .as_str()
            .is_some_and(|message| message.contains("?data=keep")),
        "{refused}"
    );
    assert_eq!(refused["issues"][0]["location"], "transformers.kept");
    assert_eq!(
        revision(&server).await?,
        before,
        "a refusal changes nothing"
    );

    // With the decision made, the removal reaches the recovery domain of
    // the store, which DrasiLib does not retire in part while running.
    let (status, refused) = server
        .request(
            Method::DELETE,
            &format!("{BASE}/queries/kept?data=erase"),
            None,
        )
        .await?;
    assert_eq!(status, StatusCode::CONFLICT, "{refused}");
    assert_eq!(refused["code"], "CONFIGURATION_TRANSITION_REQUIRED");
    assert!(
        refused["message"]
            .as_str()
            .is_some_and(|message| message.contains("?retire=true")),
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
            .is_some_and(|message| message.contains("drasi.network/http-source")),
        "{body}"
    );
    server.stop().await
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn the_server_serves_no_query_results() -> Result<()> {
    let (_directory, server) = start().await?;
    for path in ["results", "attach"] {
        let response = reqwest::Client::builder()
            .no_proxy()
            .build()?
            .get(format!("{}{BASE}/queries/all-ticks/{path}", server.base))
            .send()
            .await?;
        assert_eq!(response.status(), StatusCode::NOT_FOUND, "{path}");
    }
    server.stop().await
}
