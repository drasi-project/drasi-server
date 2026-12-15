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

//! Configuration building logic for init command.

use anyhow::Result;

use drasi_server::api::models::ConfigValue;
use drasi_server::{DrasiLibInstanceConfig, DrasiServerConfig};

use super::prompts::ServerSettings;

/// The starter definition of the generated instance: a mock source, a query
/// and a log reaction. It needs the mock source, query and log reaction
/// plugins.
pub fn starter_definition(instance_id: &str) -> Result<serde_yaml::Value> {
    let mut definition: serde_yaml::Value = serde_yaml::from_str(
        r#"
version: 1
instance:
  id: placeholder
sources:
  sensors:
    kind: drasi.source/mock
    config:
      dataType:
        type: sensorReading
      intervalMs: 3000
continuousModels:
  all-sensors:
    kind: drasi.continuous-model/query
    inputs: [sensors]
    config:
      query: |
        MATCH (s:SensorReading)
        RETURN s.sensor_id AS SensorId, s.temperature AS Temperature
reactions:
  console-logger:
    kind: drasi.reaction/log
    inputs: [all-sensors]
"#,
    )?;
    definition["instance"]["id"] = serde_yaml::Value::String(instance_id.to_string());
    Ok(definition)
}

/// Build a complete DrasiServerConfig from user selections.
pub fn build_config(server_settings: ServerSettings) -> Result<DrasiServerConfig> {
    Ok(DrasiServerConfig {
        api_version: None,
        host: ConfigValue::Static(server_settings.host),
        port: ConfigValue::Static(server_settings.port),
        log_level: ConfigValue::Static(server_settings.log_level),
        persist_config: true,
        enable_ui: true,
        plugin_registry: Some(server_settings.plugin_registry.clone()),
        auto_install_plugins: server_settings.auto_install_plugins,
        plugins: Vec::new(),
        verify_plugins: server_settings.verify_plugins,
        trusted_identities: Vec::new(),
        hot_reload_plugins: server_settings.hot_reload_plugins,
        hot_reload_debounce_ms: 2000,
        cors_allowed_origins: Vec::new(),
        metrics: None,
        telemetry: None,
        instances: vec![DrasiLibInstanceConfig {
            definition: Some(starter_definition(&server_settings.instance_id)?),
            ..Default::default()
        }],
    })
}

/// Generate YAML string from configuration.
pub fn generate_yaml(config: &DrasiServerConfig) -> Result<String> {
    config.validate()?;
    let mut yaml = String::new();
    yaml.push_str("# Drasi Server Configuration\n");
    yaml.push_str("# Generated with: drasi-server init\n");
    yaml.push_str("#\n");
    yaml.push_str("# Each instance is described by its graph definition (`definition`, or a\n");
    yaml.push_str("# `definitionFile`). Edit the starter definition to describe your graph.\n");
    yaml.push('\n');
    yaml.push_str(&serde_yaml::to_string(config)?);
    yaml.push_str("\n# Tips:\n");
    yaml.push_str("# - Server settings take environment variables: ${VAR_NAME:-default}\n");
    yaml.push_str(
        "# - Definitions take ${env:NAME}, ${secret:NAME} and ${param:NAME} references\n",
    );
    if config.telemetry.is_some() {
        yaml.push_str("# - Telemetry changes require restart; valid configuration does not imply runtime support.\n");
        yaml.push_str(
            "# - Protect inspection/scrape listeners with a trusted proxy or restricted network.\n",
        );
        yaml.push_str("# - OTLP headers accept environment references without plaintext defaults; credentials require HTTPS.\n");
    }
    Ok(yaml)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn settings() -> ServerSettings {
        ServerSettings {
            host: "0.0.0.0".into(),
            port: 8080,
            log_level: "info".into(),
            instance_id: "starter".into(),
            hot_reload_plugins: false,
            plugin_registry: "ghcr.io/drasi-project".into(),
            auto_install_plugins: false,
            verify_plugins: false,
        }
    }

    #[test]
    fn the_generated_configuration_seeds_one_named_instance_from_a_definition() {
        let config = build_config(settings()).expect("config");
        let yaml = generate_yaml(&config).expect("yaml");
        let parsed: DrasiServerConfig = serde_yaml::from_str(&yaml).expect("round trip");
        assert_eq!(parsed.instances.len(), 1);
        assert_eq!(
            parsed.instances[0].declared_id().expect("definition"),
            Some("starter".to_string())
        );
    }
}
