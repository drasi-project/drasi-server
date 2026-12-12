// Copyright 2025 The Drasi Authors.
//
// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at
//
//     http://www.apache.org/licenses/LICENSE-2.0
//
// Unless required by applicable law or agreed to in writing, software
// distributed under the License is distributed on an "AS IS" BASIS,
// WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
// See the License for the specific language governing permissions and
// limitations under the License.

//! Every example configuration loads, and its instances' definitions are
//! read. A definition whose kinds are all linked into this test (the mock
//! source, the query plugin and the log reaction) is also compiled.

#![allow(clippy::unwrap_used)]

use std::collections::BTreeSet;

use drasi_host_sdk::plugins::PluginLibrary;
use drasi_lib::definition::RoleSection;
use drasi_server::config::loader::load_config_file;
use drasi_server::config::validation::check_definitions;
use drasi_server::PluginRegistry;

const EXAMPLE_CONFIGS: &[&str] = &[
    "config/server-minimal.yaml",
    "config/server-docker.yaml",
    "config/server-with-env-vars.yaml",
    "tests/integration/getting-started/config.yaml",
    "tests/integration/hello-world/config.yaml",
    "dev-tools/react/examples/config/server.yaml",
    "examples/computation/server.yaml",
    "examples/getting-started/server-config.yaml",
    "examples/getting-started/configs/getting-started-step-3.yaml",
    "examples/getting-started/configs/getting-started-step-4.yaml",
    "examples/getting-started/configs/getting-started-step-5.yaml",
    "examples/getting-started/configs/getting-started-step-6.yaml",
    "examples/github-webhooks/server-config.yaml",
    "examples/move-a-wall/server.yaml",
    "examples/mssql/server.yaml",
    "examples/mysql/server.yaml",
    "examples/observability/drasi-server.yaml",
    "examples/observability/postgres-config.yaml",
    "examples/observability/server-config.yaml",
    "examples/perf/server.yaml",
    "examples/playground/server/playground.yaml",
    "examples/playground/app/examples/playground/server/playground.yaml",
    "examples/postgres/recipes/getting-started-server.yaml",
    "examples/postgres/recipes/getting-started-step-3.yaml",
    "examples/postgres/recipes/getting-started-step-4.yaml",
    "examples/postgres/recipes/getting-started-step-5.yaml",
    "examples/postgres/recipes/getting-started-step-6.yaml",
    "examples/postgres/recipes/order-exception-handling.yaml",
    "examples/postgres/recipes/postgres-cdc-complete.yaml",
    "examples/sqlite/server-file.yaml",
    "examples/sqlite/server-single.yaml",
    "examples/sqlite/server-shared.yaml",
    "examples/trading/server/trading-sources-only.yaml",
    "examples/configs/01-fundamentals/hello-world.yaml",
    "examples/configs/01-fundamentals/mock-with-logging.yaml",
    "examples/configs/01-fundamentals/first-continuous-query.yaml",
    "examples/configs/02-sources/http-webhook-receiver.yaml",
    "examples/configs/02-sources/grpc-streaming-source.yaml",
    "examples/configs/02-sources/postgres-cdc-complete.yaml",
    "examples/configs/03-reactions/log-with-templates.yaml",
    "examples/configs/03-reactions/http-webhook-sender.yaml",
    "examples/configs/03-reactions/sse-browser-streaming.yaml",
    "examples/configs/03-reactions/grpc-streaming-reaction.yaml",
    "examples/configs/03-reactions/profiler-performance.yaml",
    "examples/configs/04-query-patterns/filter-and-projection.yaml",
    "examples/configs/04-query-patterns/aggregation-queries.yaml",
    "examples/configs/04-query-patterns/multi-source-queries.yaml",
    "examples/configs/04-query-patterns/time-based-triggers.yaml",
    "examples/configs/05-advanced-features/adaptive-batching.yaml",
    "examples/configs/05-advanced-features/multi-instance.yaml",
    "examples/configs/05-advanced-features/persistent-storage.yaml",
    "examples/configs/05-advanced-features/capacity-tuning.yaml",
    "examples/configs/05-advanced-features/read-only-deployment.yaml",
    "examples/configs/06-real-world-scenarios/absence-of-change.yaml",
    "examples/configs/06-real-world-scenarios/iot-sensor-alerts.yaml",
    "examples/configs/06-real-world-scenarios/order-exception-handling.yaml",
    "examples/configs/06-real-world-scenarios/real-time-dashboard.yaml",
];

const LINKED_KINDS: &[&str] = &[
    "drasi.rocksdb/indexes",
    "drasi.standard/mock",
    "drasi.query/indexed",
    "drasi.standard/log",
];

/// The environment the examples' Server settings read.
fn environment() {
    std::env::set_var("EXAMPLE_REST_PORT", "8080");
}

fn plugins() -> PluginRegistry {
    let mut plugins = PluginRegistry::new();
    drasi_server::register_core_plugins(&mut plugins).unwrap();
    for definition in [
        drasi_transformer_query::plugin(),
        drasi_source_mock::plugin(),
        drasi_reaction_log::plugin(),
    ] {
        plugins
            .register_plugin(PluginLibrary::from_definition(definition.unwrap()).unwrap())
            .unwrap();
    }
    plugins
}

#[test]
fn every_example_configuration_loads_and_its_definitions_read() {
    environment();
    let mut failures = Vec::new();
    for path in EXAMPLE_CONFIGS {
        match load_config_file(path) {
            Ok(config) => {
                for (index, instance) in config.instances.iter().enumerate() {
                    if let Err(error) = instance.definition_source() {
                        failures.push(format!("{path} instances[{index}]: {error:#}"));
                    }
                }
            }
            Err(error) => failures.push(format!("{path}: {error}")),
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

#[test]
fn examples_built_from_linked_kinds_compile() {
    environment();
    let plugins = plugins();
    let mut compiled = 0;
    let mut failures = Vec::new();
    for path in EXAMPLE_CONFIGS {
        let config = load_config_file(path).unwrap();
        let linked = config.instances.iter().all(|instance| {
            let source = instance.definition_source().unwrap();
            let kinds: BTreeSet<String> = source
                .definition()
                .map(|definition| {
                    RoleSection::ALL
                        .into_iter()
                        .flat_map(|section| definition.section(section).values())
                        .map(|entry| entry.kind.clone())
                        .collect()
                })
                .unwrap_or_default();
            let stores = source
                .definition()
                .map(|definition| {
                    definition
                        .storage
                        .values()
                        .map(|store| store.kind.clone())
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default();
            kinds
                .iter()
                .chain(&stores)
                .all(|kind| kind == "memory" || LINKED_KINDS.contains(&kind.as_str()))
        });
        if !linked {
            continue;
        }
        for report in check_definitions(&config, &plugins) {
            compiled += 1;
            if let Some(error) = report.error {
                failures.push(format!("{path} instances[{}]: {error}", report.index));
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    assert!(compiled > 5, "only {compiled} instances compiled");
}
