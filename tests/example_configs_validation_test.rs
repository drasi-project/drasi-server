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
        "move-a-wall.source/scene is the example's own plugin; `cargo test` in examples/move-a-wall runs this definition",
    ),
    (
        "examples/gpu-cluster-lab/server/server.yaml",
        "its definitionFile, gpu-demo.yaml in drasi-core's examples/lib/gpu-cluster-lab/shared, names the lab's own plugin, gpu-lab.continuous-model/telemetry-simulator; `cargo test` in that example's embedded directory validates this configuration and compiles the definition with the plugin linked",
    ),
];

/// The values of the environment variables the examples' definitions read
/// without a default, so that each plugin checks its components with values
/// (3.10). `${env-json:...}` variables hold JSON.
const DEFINITION_ENVIRONMENT: &[(&str, &str)] = &[
    ("DB_HOST", "localhost"),
    ("DB_NAME", "ecommerce"),
    ("DB_PASSWORD", "drasi_password"),
    ("DB_PUBLICATION", "drasi_publication"),
    ("DB_USER", "drasi_user"),
    ("DRASI_DEMO_PG_DATABASE", "drasi_demo"),
    ("DRASI_DEMO_PG_HOST", "localhost"),
    ("DRASI_DEMO_PG_PASSWORD", "drasi_password"),
    ("DRASI_DEMO_PG_USER", "drasi_user"),
    ("DRASI_MSSQL_BARRIER_TABLE", r#""dbo.DrasiBarrier""#),
    ("DRASI_MSSQL_DATABASE", r#""inventory""#),
    ("DRASI_MSSQL_ENCRYPTION", r#""required""#),
    ("DRASI_MSSQL_HOST", r#""localhost""#),
    ("DRASI_MSSQL_PASSWORD", r#""Drasi-Password-1""#),
    ("DRASI_MSSQL_PORT", "1433"),
    ("DRASI_MSSQL_REACTION_DATABASE", r#""inventory""#),
    (
        "DRASI_MSSQL_REACTION_DEFAULT_TEMPLATE",
        r#"{"added": {"template": "EXEC dbo.ItemAdded @id = {{param after.id}}"}}"#,
    ),
    ("DRASI_MSSQL_REACTION_ENCRYPTION", r#""required""#),
    ("DRASI_MSSQL_REACTION_HOST", r#""localhost""#),
    ("DRASI_MSSQL_REACTION_PASSWORD", r#""Drasi-Password-1""#),
    ("DRASI_MSSQL_REACTION_PORT", "1433"),
    ("DRASI_MSSQL_REACTION_TRUST_SERVER_CERTIFICATE", "true"),
    ("DRASI_MSSQL_REACTION_USER", r#""sa""#),
    ("DRASI_MSSQL_TABLES", r#"["dbo.Items"]"#),
    ("DRASI_MSSQL_TRUST_SERVER_CERTIFICATE", "true"),
    ("DRASI_MSSQL_USER", r#""sa""#),
    ("DRASI_MYSQL_DATABASE", r#""inventory""#),
    ("DRASI_MYSQL_HOST", r#""localhost""#),
    ("DRASI_MYSQL_PASSWORD", r#""drasi_password""#),
    ("DRASI_MYSQL_PORT", "3306"),
    ("DRASI_MYSQL_REACTION_DATABASE", r#""inventory""#),
    (
        "DRASI_MYSQL_REACTION_DEFAULT_TEMPLATE",
        r#"{"added": {"template": "CALL item_added({{param after.id}})"}}"#,
    ),
    ("DRASI_MYSQL_REACTION_HOST", r#""localhost""#),
    ("DRASI_MYSQL_REACTION_PASSWORD", r#""drasi_password""#),
    ("DRASI_MYSQL_REACTION_PORT", "3306"),
    ("DRASI_MYSQL_REACTION_SSL_MODE", r#""disable""#),
    ("DRASI_MYSQL_REACTION_USER", r#""drasi_user""#),
    ("DRASI_MYSQL_SERVER_ID", "1001"),
    ("DRASI_MYSQL_SSL_MODE", r#""disable""#),
    ("DRASI_MYSQL_START_FROM", r#""snapshot""#),
    ("DRASI_MYSQL_TABLES", r#"["items"]"#),
    ("DRASI_MYSQL_USER", r#""drasi_user""#),
    ("DRASI_PG_APP_DATABASE_DATABASE", "myapp"),
    ("DRASI_PG_APP_DATABASE_HOST", "localhost"),
    ("DRASI_PG_APP_DATABASE_PASSWORD", "drasi_password"),
    ("DRASI_PG_APP_DATABASE_PORT", "5432"),
    ("DRASI_PG_APP_DATABASE_PUBLICATION", "drasi_publication"),
    ("DRASI_PG_APP_DATABASE_SLOT_NAME", "drasi_slot"),
    ("DRASI_PG_APP_DATABASE_SSL_MODE", "disable"),
    ("DRASI_PG_APP_DATABASE_USER", "drasi_user"),
    ("DRASI_PG_MY_POSTGRES_DATABASE", "getting_started"),
    ("DRASI_PG_MY_POSTGRES_HOST", "localhost"),
    ("DRASI_PG_MY_POSTGRES_PASSWORD", "drasi_password"),
    ("DRASI_PG_MY_POSTGRES_PORT", "5532"),
    ("DRASI_PG_MY_POSTGRES_PUBLICATION", "drasi_pub"),
    ("DRASI_PG_MY_POSTGRES_SLOT_NAME", "drasi_slot"),
    ("DRASI_PG_MY_POSTGRES_SSL_MODE", "disable"),
    ("DRASI_PG_MY_POSTGRES_USER", "drasi_user"),
    ("DRASI_PG_ORDERS_DB_DATABASE", "orders"),
    ("DRASI_PG_ORDERS_DB_HOST", "localhost"),
    ("DRASI_PG_ORDERS_DB_PASSWORD", "drasi_password"),
    ("DRASI_PG_ORDERS_DB_PORT", "5432"),
    ("DRASI_PG_ORDERS_DB_PUBLICATION", "drasi_publication"),
    ("DRASI_PG_ORDERS_DB_SLOT_NAME", "drasi_slot"),
    ("DRASI_PG_ORDERS_DB_SSL_MODE", "disable"),
    ("DRASI_PG_ORDERS_DB_USER", "drasi_user"),
    ("DRASI_PG_POSTGRES_MESSAGES_DATABASE", "getting_started"),
    ("DRASI_PG_POSTGRES_MESSAGES_HOST", "localhost"),
    ("DRASI_PG_POSTGRES_MESSAGES_PASSWORD", "drasi_password"),
    ("DRASI_PG_POSTGRES_MESSAGES_PORT", "5532"),
    ("DRASI_PG_POSTGRES_MESSAGES_PUBLICATION", "drasi_pub"),
    ("DRASI_PG_POSTGRES_MESSAGES_SLOT_NAME", "drasi_slot"),
    ("DRASI_PG_POSTGRES_MESSAGES_SSL_MODE", "disable"),
    ("DRASI_PG_POSTGRES_MESSAGES_USER", "drasi_user"),
    ("EXAMPLE_FEED_PORT", "9103"),
    ("EXAMPLE_SSE_PORT", "9104"),
    ("GITHUB_WEBHOOK_SECRET", "github-webhook-secret"),
    ("INTERNAL_TOKEN", "internal-token-0123456789"),
    ("PGHOST", "localhost"),
    ("PLAN_ENDPOINT", "http://localhost:8090/plans"),
    ("POSTGRES_PASSWORD", "drasi_password"),
    ("REPLICATION_PASSWORD", "replication-password"),
    ("WEBHOOK_TOKEN", "webhook-token-0123456789"),
    ("WEBHOOK_URL", "http://localhost:3000/hooks"),
];

/// The environment the examples' Server settings, parameters and
/// definitions read.
fn environment() {
    for (name, value) in DEFINITION_ENVIRONMENT {
        std::env::set_var(name, value);
    }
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
        drasi_bootstrap_provider_http::plugin(),
        drasi_bootstrap_provider_mssql::plugin(),
        drasi_bootstrap_provider_mysql::plugin(),
        drasi_bootstrap_provider_postgres::plugin(),
        drasi_bootstrap_provider_sqlite::plugin(),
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
        drasi_mock::plugin(),
        drasi_source_mssql::plugin(),
        drasi_source_mysql::plugin(),
        drasi_source_otel::plugin(),
        drasi_source_postgres::plugin(),
        drasi_source_sqlite::plugin(),
        drasi_continuous_model_arithmetic::plugin(),
        drasi_continuous_model_geometry::plugin(),
        drasi_continuous_model_middleware::plugin(),
        drasi_continuous_model_optimizer::plugin(),
        drasi_continuous_model_policy::plugin(),
        drasi_continuous_model_query::plugin(),
        drasi_continuous_model_view::plugin(),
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
