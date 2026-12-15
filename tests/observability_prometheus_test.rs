// Copyright 2026 The Drasi Authors.
// Licensed under the Apache License, Version 2.0.

//! A Server configured with the Prometheus metrics backend serves the metrics
//! of an instance hosted from its graph definition: on the management
//! listener at the configured path only, or on a separate listener that
//! serves nothing but scrapes. Configured telemetry installs process-global
//! collection, so each case runs in a child process of its own.

#![allow(clippy::unwrap_used)]

use std::time::Duration;

use anyhow::{Context, Result};
use drasi_host_sdk::plugins::PluginLibrary;
use drasi_server::{
    config::telemetry::TelemetryConfig, register_core_plugins, DrasiServerBuilder, PluginRegistry,
};

const CASE: &str = "DRASI_PROMETHEUS_TEST_CASE";
const WAIT: Duration = Duration::from_secs(30);

const DEFINITION: &str = r#"
version: 1
instance:
  id: metered
sources:
  ticks:
    kind: drasi.source/mock
    config:
      dataType: {type: counter}
      intervalMs: 20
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

fn child(case: &str) -> Result<()> {
    let output = std::process::Command::new(std::env::current_exe()?)
        .args(["--exact", "prometheus_child", "--ignored", "--nocapture"])
        .env(CASE, case)
        .output()?;
    assert!(
        output.status.success(),
        "{case}:\n{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    Ok(())
}

#[test]
fn a_shared_custom_path_serves_the_metrics_of_a_definition_hosted_instance() -> Result<()> {
    child("shared")
}

#[test]
fn a_separate_listener_serves_only_scrapes() -> Result<()> {
    child("separate")
}

#[test]
#[ignore = "run by the cases above in a process of its own"]
fn prometheus_child() -> Result<()> {
    let case = std::env::var(CASE).context("run through a case")?;
    tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?
        .block_on(run(&case))
}

fn plugins() -> Result<PluginRegistry> {
    let mut plugins = PluginRegistry::new();
    register_core_plugins(&mut plugins)?;
    for definition in [
        drasi_continuous_model_query::plugin(),
        drasi_mock::plugin(),
        drasi_reaction_log::plugin(),
    ] {
        plugins.register_plugin(PluginLibrary::from_definition(definition?)?)?;
    }
    Ok(plugins)
}

fn free_port() -> Result<u16> {
    Ok(std::net::TcpListener::bind("127.0.0.1:0")?
        .local_addr()?
        .port())
}

async fn get(client: &reqwest::Client, url: &str) -> Result<(reqwest::StatusCode, String, String)> {
    let response = client.get(url).send().await?;
    let status = response.status();
    let content_type = response
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .unwrap_or_default()
        .to_string();
    Ok((status, content_type, response.text().await?))
}

/// Scrape `url` until the query's metrics name this instance.
async fn scrape_instance_metrics(client: &reqwest::Client, url: &str) -> Result<String> {
    tokio::time::timeout(WAIT, async {
        loop {
            if let Ok((status, content_type, text)) = get(client, url).await {
                if status.is_success() {
                    assert!(
                        content_type.starts_with("text/plain; version=0.0.4"),
                        "{content_type}"
                    );
                    let instance_series = text
                        .lines()
                        .any(|line| line.starts_with("drasi_") && line.contains("\"metered\""));
                    if instance_series {
                        return text;
                    }
                }
            }
            tokio::time::sleep(Duration::from_millis(100)).await;
        }
    })
    .await
    .with_context(|| format!("{url} served no metrics of the instance"))
}

async fn run(case: &str) -> Result<()> {
    let management = free_port()?;
    let scrape = free_port()?;
    let telemetry: TelemetryConfig = serde_yaml::from_str(&match case {
        "shared" => {
            "metrics: {backend: prometheus, prometheus: {path: /observability/custom}}".to_string()
        }
        "separate" => format!("metrics: {{backend: prometheus, prometheus: {{port: {scrape}}}}}"),
        other => anyhow::bail!("unknown case {other}"),
    })?;
    let server = DrasiServerBuilder::new()
        .with_plugin_registry(plugins()?)
        .with_definition_yaml(DEFINITION)
        .with_telemetry(telemetry)
        .enable_api()
        .disable_ui()
        .with_host_port("127.0.0.1", management)
        .build()
        .await?;
    let cleanup = server.cleanup_handle();
    let running = tokio::spawn(server.run());
    let client = reqwest::Client::builder()
        .no_proxy()
        .timeout(Duration::from_secs(10))
        .build()?;
    let base = format!("http://127.0.0.1:{management}");

    let outcome = async {
        match case {
            "shared" => {
                let text =
                    scrape_instance_metrics(&client, &format!("{base}/observability/custom"))
                        .await?;
                assert!(text.contains("# TYPE drasi_"), "{text}");
                let (status, _, _) = get(&client, &format!("{base}/metrics")).await?;
                assert_eq!(status, 404, "a custom path does not also register /metrics");
                let (status, _, _) = get(&client, &format!("{base}/health")).await?;
                assert!(status.is_success());
            }
            _ => {
                let scrapes = format!("http://127.0.0.1:{scrape}");
                scrape_instance_metrics(&client, &format!("{scrapes}/metrics")).await?;
                for path in ["/health", "/api/v1/instances"] {
                    let (status, _, _) = get(&client, &format!("{scrapes}{path}")).await?;
                    assert_eq!(status, 404, "the scrape listener serves {path}");
                }
                let (status, _, _) = get(&client, &format!("{base}/metrics")).await?;
                assert_eq!(status, 404, "the management listener serves no scrapes");
                let (status, _, body) = get(&client, &format!("{base}/api/v1/instances")).await?;
                assert!(status.is_success() && body.contains("metered"), "{body}");
            }
        }
        anyhow::Ok(())
    }
    .await;

    cleanup.request_shutdown()?;
    running.await??;
    outcome
}
