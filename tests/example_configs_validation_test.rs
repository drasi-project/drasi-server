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

//! Every example configuration loads, and every instance's definition
//! compiles against the plugins it names: each plugin of drasi-core is
//! linked into this test, so a setting a plugin's schema does not accept
//! fails here.

#![allow(clippy::unwrap_used)]

use std::path::{Path, PathBuf};

use drasi_host_sdk::plugins::PluginLibrary;
use drasi_server::config::loader::load_config_file;
use drasi_server::config::validation::check_definitions;
use drasi_server::PluginRegistry;

/// The directories whose Server configurations are examples.
const EXAMPLE_ROOTS: &[&str] = &[
    "config",
    "examples",
    "tests/integration",
    "dev-tools/react/examples",
];

/// Configurations whose definitions name kinds an example builds itself, and
/// the test that compiles them with those plugins.
const COMPILED_ELSEWHERE: &[(&str, &str)] = &[
    (
        "examples/move-a-wall/server.yaml",
        "move-a-wall/scene is the example's own plugin; `cargo test` in examples/move-a-wall runs this definition",
    ),
    (
        "examples/gpu-cluster-lab/server/server.yaml",
        "its definitionFile, shared/gpu-demo.yaml, names the lab's gpu.lab/* plugin and query middleware; `cargo test` in shared/crates/native compiles it",
    ),
];

/// The environment the examples' Server settings and parameters read.
fn environment() {
    let directory = env!("CARGO_TARGET_TMPDIR");
    for (name, value) in [
        ("EXAMPLE_REST_PORT", "8080".to_owned()),
        ("PERF_SOURCE_PORT", "9100".to_owned()),
        ("PERF_RECEIVER_PORT", "9101".to_owned()),
        ("SQLITE_DATABASE", format!("{directory}/example.db")),
        ("SQLITE_REST_PORT", "9102".to_owned()),
        ("SQLITE_INDEX_DIR", format!("{directory}/example-indexes")),
    ] {
        std::env::set_var(name, value);
    }
}

fn plugins() -> PluginRegistry {
    let mut plugins = PluginRegistry::new();
    drasi_server::register_core_plugins(&mut plugins).unwrap();
    for definition in [
        drasi_bootstrap_http::plugin(),
        drasi_bootstrap_mssql::plugin(),
        drasi_bootstrap_mysql::plugin(),
        drasi_bootstrap_postgres::plugin(),
        drasi_bootstrap_sqlite::plugin(),
        drasi_reaction_bridge::plugin(),
        drasi_reaction_capture::plugin(),
        drasi_reaction_grpc::plugin(),
        drasi_reaction_http::plugin(),
        drasi_reaction_log::plugin(),
        drasi_reaction_profiler::plugin(),
        drasi_reaction_sse::plugin(),
        drasi_reaction_storedproc_mssql::plugin(),
        drasi_reaction_storedproc_mysql::plugin(),
        drasi_reaction_storedproc_postgres::plugin(),
        drasi_secret_store_file::plugin(),
        drasi_source_bridge::plugin(),
        drasi_source_counter::plugin(),
        drasi_source_grpc::plugin(),
        drasi_source_http::plugin(),
        drasi_source_mock::plugin(),
        drasi_source_mssql::plugin(),
        drasi_source_mysql::plugin(),
        drasi_source_otel::plugin(),
        drasi_source_postgres::plugin(),
        drasi_source_sqlite::plugin(),
        drasi_transformer_arithmetic::plugin(),
        drasi_transformer_geometry::plugin(),
        drasi_transformer_middleware::plugin(),
        drasi_transformer_optimization::plugin(),
        drasi_transformer_policy::plugin(),
        drasi_transformer_query::plugin(),
        drasi_transformer_view::plugin(),
    ] {
        plugins
            .register_plugin(PluginLibrary::from_definition(definition.unwrap()).unwrap())
            .unwrap();
    }
    plugins
}

/// Every YAML file below the example directories whose top level has
/// `instances`, relative to the repository root, in order.
fn example_configs() -> Vec<String> {
    fn walk(directory: &Path, found: &mut Vec<PathBuf>) {
        for entry in std::fs::read_dir(directory).unwrap() {
            let path = entry.unwrap().path();
            let name = path.file_name().unwrap().to_string_lossy();
            if path.is_dir() {
                if !matches!(name.as_ref(), "node_modules" | "target" | "dist" | ".build") {
                    walk(&path, found);
                }
            } else if name.ends_with(".yaml") || name.ends_with(".yml") {
                found.push(path);
            }
        }
    }
    let mut found = Vec::new();
    for root in EXAMPLE_ROOTS {
        walk(Path::new(root), &mut found);
    }
    let mut configs: Vec<String> = found
        .into_iter()
        .filter(|path| {
            let text = std::fs::read_to_string(path).unwrap();
            serde_yaml::from_str::<serde_yaml::Value>(&text)
                .ok()
                .and_then(|value| value.get("instances").cloned())
                .is_some()
        })
        .map(|path| path.to_string_lossy().replace('\\', "/"))
        .collect();
    configs.sort();
    configs
}

#[test]
fn every_example_configuration_compiles_against_its_plugins() {
    environment();
    let plugins = plugins();
    let configs = example_configs();
    let mut compiled = 0;
    let mut failures = Vec::new();
    for path in &configs {
        if COMPILED_ELSEWHERE.iter().any(|(config, _)| config == path) {
            continue;
        }
        let config = match load_config_file(path) {
            Ok(config) => config,
            Err(error) => {
                failures.push(format!("{path}: {error:#}"));
                continue;
            }
        };
        for report in check_definitions(&config, &plugins) {
            compiled += 1;
            if let Some(error) = report.error {
                failures.push(format!("{path} instances[{}]: {error}", report.index));
            }
        }
    }
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    for (path, _) in COMPILED_ELSEWHERE {
        assert!(
            configs.iter().any(|config| config == path),
            "{path} is gone"
        );
    }
    assert!(
        configs.len() > 40 && compiled > 40,
        "only {compiled} instances of {} configurations compiled",
        configs.len()
    );
}
