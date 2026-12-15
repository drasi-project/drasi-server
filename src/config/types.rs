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

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::str::FromStr;

use super::telemetry::{integer_schema, string_schema, TelemetryConfig};
use crate::api::mappings::DtoMapper;
use crate::api::models::ConfigValue;
use crate::managed_configuration::ConfigurationStoreConfig;
use crate::telemetry::MetricsConfig;
use drasi_lib::definition::{GraphDefinition, GraphDefinitionExt};

/// Serde helper: returns `true` for use as `#[serde(default = "default_true")]`.
fn default_true() -> bool {
    true
}

/// DrasiServer configuration
///
/// Server-wide settings and explicit, independently configured DrasiLib instances.
/// An empty instance list starts an empty server; it does not create a default.
#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
#[schema(as = DrasiServerConfig)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DrasiServerConfig {
    /// API version marker for file identification (e.g., "drasi.io/v1")
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub api_version: Option<String>,
    /// Server bind address (default `127.0.0.1`, this machine only). Remote
    /// access, for example from outside a container, needs it written, such
    /// as `0.0.0.0`; the API has no authentication.
    #[serde(default = "default_host")]
    #[schema(schema_with = string_schema)]
    pub host: ConfigValue<String>,
    /// Server port
    #[serde(default = "default_port")]
    #[schema(schema_with = integer_schema)]
    pub port: ConfigValue<u16>,
    /// Log level (trace, debug, info, warn, error)
    #[serde(default = "default_log_level")]
    #[schema(schema_with = string_schema)]
    pub log_level: ConfigValue<String>,
    /// Enable automatic persistence of API changes to config file
    #[serde(default = "default_persist_config")]
    pub persist_config: bool,
    /// Enable the web UI at /ui (default: true)
    #[serde(default = "default_enable_ui")]
    pub enable_ui: bool,
    /// Default OCI registry for short plugin names (e.g., "ghcr.io/drasi-project")
    #[serde(
        default = "default_plugin_registry",
        skip_serializing_if = "Option::is_none"
    )]
    pub plugin_registry: Option<String>,
    /// Automatically download missing plugins from registry on startup
    #[serde(default)]
    pub auto_install_plugins: bool,
    /// Plugin dependencies to install from OCI registry
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub plugins: Vec<PluginDependency>,
    /// Enable cosign signature verification for downloaded plugins (default: true)
    #[serde(default = "default_true")]
    pub verify_plugins: bool,
    /// Trusted identities for plugin signature verification.
    /// When `verify_plugins` is true and this is omitted, defaults to the drasi-project identity.
    /// When provided, only listed identities are trusted (no implicit default).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub trusted_identities: Vec<TrustedIdentity>,
    /// Enable filesystem watching for plugin changes (default: false, OFF by default for stability)
    #[serde(default)]
    pub hot_reload_plugins: bool,
    /// Debounce window for filesystem events in milliseconds (default: 2000)
    #[serde(default = "default_hot_reload_debounce_ms")]
    pub hot_reload_debounce_ms: u64,
    /// Allowed CORS origins for the REST API.
    ///
    /// When empty (default), no cross-origin access is allowed: a browser
    /// page served from another origin cannot call the API until that
    /// origin is listed. The Server's own UI (`/ui`) is same-origin.
    /// Example: `["http://localhost:3000", "https://dashboard.example.com"]`
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cors_allowed_origins: Vec<String>,
    /// Optional application-owned OpenTelemetry progress metrics export.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub metrics: Option<MetricsConfig>,
    /// Startup-only process-wide telemetry policy; changes require a restart.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub telemetry: Option<TelemetryConfig>,
    /// Explicit instances. Omitted or empty lists do not create an implicit instance.
    #[serde(default)]
    pub instances: Vec<DrasiLibInstanceConfig>,
}

impl Default for DrasiServerConfig {
    fn default() -> Self {
        Self {
            api_version: None,
            host: default_host(),
            port: ConfigValue::Static(8080),
            log_level: ConfigValue::Static("info".to_string()),
            persist_config: true,
            enable_ui: true,
            plugin_registry: default_plugin_registry(),
            auto_install_plugins: false,
            plugins: Vec::new(),
            verify_plugins: true,
            trusted_identities: Vec::new(),
            hot_reload_plugins: false,
            hot_reload_debounce_ms: 2000,
            cors_allowed_origins: Vec::new(),
            metrics: None,
            telemetry: None,
            instances: Vec::new(),
        }
    }
}

fn default_host() -> ConfigValue<String> {
    ConfigValue::Static("127.0.0.1".to_string())
}

fn default_port() -> ConfigValue<u16> {
    ConfigValue::Static(8080)
}

fn default_log_level() -> ConfigValue<String> {
    ConfigValue::Static("info".to_string())
}

fn default_persist_config() -> bool {
    true
}

fn default_hot_reload_debounce_ms() -> u64 {
    2000
}

pub fn default_plugin_registry() -> Option<String> {
    Some("ghcr.io/drasi-project".to_string())
}

/// A plugin dependency declared in the server configuration.
///
/// Specifies a plugin to be installed from an OCI registry.
/// The `ref` field follows OCI image reference format with optional default registry expansion.
///
/// Examples:
/// - `plugin/source-postgres` — latest compatible version from default registry
/// - `plugin/source-postgres:0.1.8` — exact version
/// - `ghcr.io/acme-corp/custom-source:1.0.0` — third-party registry
#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
pub struct PluginDependency {
    /// OCI image reference (e.g., "plugin/source-postgres:0.1.8")
    #[serde(rename = "ref")]
    pub reference: String,
}

/// A trusted identity for cosign plugin signature verification.
///
/// When `verifyPlugins` is enabled, downloaded plugin signatures must match
/// at least one trusted identity. Each identity specifies an OIDC issuer
/// and a subject pattern (glob) to match against the signing certificate.
#[derive(Debug, Clone, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct TrustedIdentity {
    /// OIDC issuer URL (must match exactly).
    /// Example: "https://token.actions.githubusercontent.com"
    pub issuer: String,
    /// Glob pattern to match against the certificate subject/SAN.
    /// Example: "https://github.com/drasi-project/*"
    pub subject_pattern: String,
}

fn default_enable_ui() -> bool {
    true
}

/// One DrasiLib instance the Server hosts: its graph definition and the
/// host objects of its run. Everything the graph does is in the definition.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
#[schema(as = DrasiLibInstanceConfig)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct DrasiLibInstanceConfig {
    /// The instance's graph definition, written inline.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(value_type = Option<Object>)]
    pub definition: Option<serde_yaml::Value>,
    /// The file that holds the instance's graph definition.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(value_type = Option<String>)]
    pub definition_file: Option<PathBuf>,
    /// The values of the definition's parameters for this run. They are not
    /// stored.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    #[schema(value_type = Object)]
    pub parameters: BTreeMap<String, serde_json::Value>,
    /// Where the instance creates its `temporary` stores. Required only when
    /// the definition has one.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schema(value_type = Option<String>)]
    pub temporary_directory: Option<PathBuf>,
    /// The durable store of the instance's configuration. Without one the
    /// configuration is kept in memory and the definition seeds every start.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub configuration_store: Option<ConfigurationStoreConfig>,
    /// Whether DrasiLib gives each new component without an authored `id` a
    /// predictable ID, derived from its configuration and graph facts, so it
    /// keeps its ID, and finds its data, across restarts without a
    /// configuration store. A setting of this run; it is not stored.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub predictable_component_ids: bool,
}

/// Where an instance's definition comes from.
#[derive(Debug, Clone)]
pub enum DefinitionSource {
    /// No definition: an empty instance, or one whose configuration store
    /// already holds its configuration.
    None,
    /// A definition written inline in the Server configuration.
    Inline(Box<GraphDefinition>),
    /// A definition file.
    File(PathBuf, Box<GraphDefinition>),
}

impl DefinitionSource {
    /// The definition, when there is one.
    pub fn definition(&self) -> Option<&GraphDefinition> {
        match self {
            Self::None => None,
            Self::Inline(definition) | Self::File(_, definition) => Some(definition),
        }
    }
}

impl DrasiLibInstanceConfig {
    /// An instance seeded from `definition`, written inline.
    pub fn inline(definition: &GraphDefinition) -> Result<Self> {
        Ok(Self {
            definition: Some(serde_yaml::from_str(&definition.to_yaml())?),
            ..Self::default()
        })
    }

    /// Reads the instance's definition. An inline definition and a file are
    /// mutually exclusive.
    pub fn definition_source(&self) -> Result<DefinitionSource> {
        match (&self.definition, &self.definition_file) {
            (Some(_), Some(_)) => anyhow::bail!(
                "an instance names its definition inline (`definition`) or in a file (`definitionFile`), not both"
            ),
            (Some(inline), None) => {
                let text = serde_yaml::to_string(inline)?;
                let definition = GraphDefinition::from_yaml(&text).map_err(|error| {
                    anyhow::anyhow!("definition: {}", super::validation::describe(&error))
                })?;
                Ok(DefinitionSource::Inline(Box::new(definition)))
            }
            (None, Some(path)) => {
                let definition = GraphDefinition::from_path(path).map_err(|error| {
                    anyhow::anyhow!(
                        "definitionFile {}: {}",
                        path.display(),
                        super::validation::describe(&error)
                    )
                })?;
                Ok(DefinitionSource::File(path.clone(), Box::new(definition)))
            }
            (None, None) => Ok(DefinitionSource::None),
        }
    }

    /// The instance ID the definition names, if any.
    pub fn declared_id(&self) -> Result<Option<String>> {
        Ok(self
            .definition_source()?
            .definition()
            .and_then(|definition| definition.instance.as_ref())
            .and_then(|instance| instance.id.clone()))
    }
}

/// Validate hostname format according to RFC 1123
fn is_valid_hostname(hostname: &str) -> bool {
    if hostname.is_empty() || hostname.len() > 253 {
        return false;
    }

    for label in hostname.split('.') {
        if label.is_empty() || label.len() > 63 {
            return false;
        }

        if !label
            .chars()
            .next()
            .map(|c| c.is_ascii_alphanumeric())
            .unwrap_or(false)
        {
            return false;
        }

        if !label
            .chars()
            .last()
            .map(|c| c.is_ascii_alphanumeric())
            .unwrap_or(false)
        {
            return false;
        }

        if !label.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
            return false;
        }
    }

    true
}

impl DrasiServerConfig {
    /// Checks every instance's definition source and configuration store,
    /// and that no two instances declare the same ID.
    pub fn validate_instances(&self) -> Result<()> {
        let mut seen = HashSet::new();
        for (index, instance) in self.instances.iter().enumerate() {
            let id = instance
                .declared_id()
                .with_context(|| format!("instances[{index}]"))?;
            if let Some(store) = &instance.configuration_store {
                store
                    .validate()
                    .with_context(|| format!("instances[{index}]"))?;
            }
            if let Some(id) = id {
                anyhow::ensure!(
                    seen.insert(id.clone()),
                    "Duplicate DrasiLib instance id detected: '{id}'"
                );
            }
        }
        Ok(())
    }

    /// Validate the configuration
    pub fn validate(&self) -> Result<()> {
        self.validate_with_overrides(None, None)
    }

    pub fn resolved_telemetry(
        &self,
        mapper: &DtoMapper,
        port: u16,
        enable_ui: bool,
    ) -> Result<Option<super::telemetry::EffectiveTelemetry>> {
        anyhow::ensure!(
            self.metrics.is_none() || self.telemetry.is_none(),
            "Root metrics and telemetry cannot be configured together, including off or inspection-only telemetry. Keep legacy metrics alone, or remove it and migrate to telemetry; legacy HTTP/JSON millisecond settings are not new HTTP/protobuf second-valued settings."
        );
        self.telemetry
            .as_ref()
            .map(|config| config.resolve(mapper, port, enable_ui))
            .transpose()
    }

    pub fn validate_with_overrides(
        &self,
        port: Option<u16>,
        enable_ui: Option<bool>,
    ) -> Result<()> {
        self.validate_host_and_instances()?;
        let mapper = DtoMapper::new();
        let port = port.unwrap_or(mapper.resolve_typed(&self.port)?);
        self.resolved_telemetry(&mapper, port, enable_ui.unwrap_or(self.enable_ui))?;
        Ok(())
    }

    fn validate_host_and_instances(&self) -> Result<()> {
        use crate::api::mappings::map_server_settings;

        if let Some(metrics) = &self.metrics {
            metrics.validate()?;
        }
        // Resolve server settings to validate them
        let mapper = DtoMapper::new();
        let resolved_settings = map_server_settings(self, &mapper)?;
        self.validate_instances()?;

        if !resolved_settings.host.is_empty()
            && resolved_settings.host != "0.0.0.0"
            && !is_valid_hostname(&resolved_settings.host)
            && IpAddr::from_str(&resolved_settings.host).is_err()
        {
            return Err(anyhow::anyhow!(
                "Invalid host '{}': must be a valid hostname or IP address",
                resolved_settings.host
            ));
        }

        if resolved_settings.port == 0 {
            return Err(anyhow::anyhow!(
                "Invalid port 0: port must be between 1 and 65535"
            ));
        }

        let valid_levels = ["trace", "debug", "info", "warn", "error"];
        if !valid_levels.contains(&resolved_settings.log_level.to_lowercase().as_str()) {
            return Err(anyhow::anyhow!(
                "Invalid log level '{}': must be one of trace, debug, info, warn, error",
                resolved_settings.log_level
            ));
        }

        Ok(())
    }

    /// Save configuration to a YAML file
    pub fn save_to_file<P: AsRef<Path>>(&self, path: P) -> Result<()> {
        let yaml = serde_yaml::to_string(self)?;
        fs::write(path, yaml)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_instance_reads_its_definition_inline_or_from_a_file() {
        let config: DrasiServerConfig = serde_yaml::from_str(
            "instances:\n  - definition:\n      version: 1\n      instance: {id: inline}\n",
        )
        .expect("config");
        assert_eq!(
            config.instances[0].declared_id().expect("definition"),
            Some("inline".to_string())
        );

        let directory = tempfile::tempdir().expect("directory");
        let path = directory.path().join("graph.yaml");
        std::fs::write(&path, "version: 1\ninstance: {id: from-file}\n").expect("write");
        let instance = DrasiLibInstanceConfig {
            definition_file: Some(path),
            ..Default::default()
        };
        assert_eq!(
            instance.declared_id().expect("definition"),
            Some("from-file".to_string())
        );
    }

    #[test]
    fn an_instance_is_refused_with_both_definition_forms_or_a_bad_definition() {
        let both = DrasiLibInstanceConfig {
            definition: Some(serde_yaml::from_str("version: 1").expect("yaml")),
            definition_file: Some("graph.yaml".into()),
            ..Default::default()
        };
        assert!(both
            .definition_source()
            .unwrap_err()
            .to_string()
            .contains("not both"));
        let unknown = DrasiLibInstanceConfig {
            definition: Some(serde_yaml::from_str("version: 1\nqueries: {}").expect("yaml")),
            ..Default::default()
        };
        assert!(unknown
            .definition_source()
            .unwrap_err()
            .to_string()
            .contains("queries"));
    }

    #[test]
    fn retired_instance_fields_are_refused() {
        for field in [
            "id: a",
            "sources: []",
            "persistIndex: true",
            "computation: {}",
        ] {
            let error =
                serde_yaml::from_str::<DrasiServerConfig>(&format!("instances:\n  - {field}\n"))
                    .expect_err(field);
            assert!(
                error.to_string().contains("unknown field"),
                "{field}: {error}"
            );
        }
    }

    /// `predictableComponentIds` is a setting of the instance's run: off
    /// unless written, read and written back as written.
    #[test]
    fn predictable_component_ids_round_trip_and_default_to_off() {
        for (text, predictable) in [
            ("instances:\n- predictableComponentIds: true\n", true),
            ("instances:\n- predictableComponentIds: false\n", false),
            ("instances:\n- {}\n", false),
        ] {
            let config: DrasiServerConfig = serde_yaml::from_str(text).expect(text);
            assert_eq!(
                config.instances[0].predictable_component_ids, predictable,
                "{text}"
            );
            let written = serde_yaml::to_value(&config.instances[0]).expect("write");
            assert_eq!(
                written.get("predictableComponentIds"),
                predictable.then_some(&serde_yaml::Value::Bool(true)),
                "{text}"
            );
            let read: DrasiLibInstanceConfig = serde_yaml::from_value(written).expect("read");
            assert_eq!(read, config.instances[0], "{text}");
        }
    }

    #[test]
    fn duplicate_instance_ids_are_refused() {
        let config: DrasiServerConfig = serde_yaml::from_str(
            "instances:\n  - definition: {version: 1, instance: {id: a}}\n  - definition: {version: 1, instance: {id: a}}\n",
        )
        .expect("config");
        assert!(config
            .validate_instances()
            .unwrap_err()
            .to_string()
            .contains("Duplicate"));
    }

    #[test]
    fn absent_and_empty_instance_lists_do_not_create_an_implicit_instance() {
        for text in ["host: 0.0.0.0\n", "instances: []\n"] {
            let config: DrasiServerConfig = serde_yaml::from_str(text).expect("config");
            assert!(config.instances.is_empty());
            config.validate().expect("valid");
        }
    }

    #[test]
    fn cors_allowed_origins_are_parsed() {
        let config: DrasiServerConfig =
            serde_yaml::from_str("corsAllowedOrigins: [\"http://localhost:3000\"]\n")
                .expect("config");
        assert_eq!(config.cors_allowed_origins, vec!["http://localhost:3000"]);
    }

    /// A configuration that omits `host` and `corsAllowedOrigins` binds
    /// this machine only and allows no cross-origin access.
    #[test]
    fn omitted_host_and_cors_settings_take_the_safe_defaults() {
        let local = ConfigValue::Static("127.0.0.1".to_string());
        for config in [
            serde_yaml::from_str::<DrasiServerConfig>("instances: []\n").expect("config"),
            DrasiServerConfig::default(),
        ] {
            assert_eq!(config.host, local);
            assert!(config.cors_allowed_origins.is_empty());
        }
        let remote: DrasiServerConfig = serde_yaml::from_str("host: 0.0.0.0\n").expect("config");
        assert_eq!(remote.host, ConfigValue::Static("0.0.0.0".to_string()));
    }
}
