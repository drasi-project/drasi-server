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

//! Writing the Server configuration back after an accepted change.
//!
//! Each instance's configuration is DrasiLib's. When `persistConfig` is on,
//! the Server writes each instance's current definition, exported by
//! DrasiLib, back to where its configuration names it: inline in the Server
//! configuration, or to its definition file. Writes are atomic (a temporary
//! file renamed over the target).

use crate::config::{DrasiLibInstanceConfig, DrasiServerConfig};
use crate::instance_registry::InstanceRegistry;
use anyhow::{Context, Result};
use drasi_lib::definition::{ExportOptions, GraphDefinition, GraphDefinitionExt};
use indexmap::IndexMap;
use log::{debug, error, info};
use std::path::{Path, PathBuf};
use tokio::sync::RwLock;

pub struct ConfigPersistence {
    config_file_path: PathBuf,
    registry: InstanceRegistry,
    server_configuration: DrasiServerConfig,
    /// Each instance's host settings, by instance ID.
    instance_configs: RwLock<IndexMap<String, DrasiLibInstanceConfig>>,
    /// Serializes writes; each renders the latest state, so queued writers
    /// leave an up-to-date file.
    save_lock: tokio::sync::Mutex<()>,
    /// The last write-back failure, cleared by a successful write.
    last_write_error: std::sync::Mutex<Option<String>>,
}

/// The definition an instance exports, carrying its instance ID so that
/// the next start selects the same instance, and the component and step IDs
/// its author wrote (and no other, so an allocated ID never becomes an
/// authored one).
pub async fn current_definition(core: &drasi_lib::DrasiLib, id: &str) -> Result<GraphDefinition> {
    let mut definition = core
        .export_definition(ExportOptions::authored_ids())
        .await
        .with_context(|| format!("Failed to export the definition of instance '{id}'"))?;
    definition.instance.get_or_insert_with(Default::default).id = Some(id.to_string());
    Ok(definition)
}

fn write_atomically(path: &Path, content: &str) -> Result<()> {
    let temp_path = path.with_extension("tmp");
    std::fs::write(&temp_path, content)
        .with_context(|| format!("Failed to write {}", temp_path.display()))?;
    std::fs::rename(&temp_path, path).map_err(|e| {
        let _ = std::fs::remove_file(&temp_path);
        anyhow::anyhow!("Failed to replace {}: {e}", path.display())
    })
}

impl ConfigPersistence {
    /// `original_config` keeps the Server-wide settings; `host`, `port` and
    /// `log_level` are those of this run.
    pub fn new(
        config_file_path: PathBuf,
        registry: InstanceRegistry,
        host: String,
        port: u16,
        log_level: String,
        persist_config: bool,
        original_config: &DrasiServerConfig,
    ) -> Self {
        use crate::api::models::ConfigValue;
        let mut server_configuration = original_config.clone();
        server_configuration.instances.clear();
        server_configuration.host = ConfigValue::Static(host);
        server_configuration.port = ConfigValue::Static(port);
        server_configuration.log_level = ConfigValue::Static(log_level);
        server_configuration.persist_config = persist_config;
        Self {
            config_file_path,
            registry,
            server_configuration,
            instance_configs: RwLock::new(IndexMap::new()),
            save_lock: tokio::sync::Mutex::new(()),
            last_write_error: std::sync::Mutex::new(None),
        }
    }

    /// Records the host settings of the instance `id`.
    pub async fn register_instance(&self, id: String, config: DrasiLibInstanceConfig) {
        self.instance_configs.write().await.insert(id, config);
    }

    /// Writes the Server configuration, with each instance's current
    /// definition.
    pub async fn save(&self) -> Result<()> {
        if !self.server_configuration.persist_config {
            debug!("Persistence disabled (persist_config: false), skipping save");
            return Ok(());
        }
        let _writer = self.save_lock.lock().await;
        let settings = self.instance_configs.read().await;
        let mut instances = Vec::new();
        for (id, core) in self.registry.list().await {
            let mut instance = settings.get(&id).cloned().unwrap_or_default();
            let definition = current_definition(&core, &id).await?;
            match &instance.definition_file {
                Some(path) => write_atomically(path, &definition.to_yaml())?,
                None => {
                    instance.definition = Some(serde_yaml::from_str(&definition.to_yaml())?);
                }
            }
            instances.push(instance);
        }
        let mut configuration = self.server_configuration.clone();
        configuration.instances = instances;
        write_atomically(
            &self.config_file_path,
            &serde_yaml::to_string(&configuration)?,
        )?;
        info!(
            "Configuration saved successfully to {}",
            self.config_file_path.display()
        );
        Ok(())
    }

    /// Writes the configuration after an accepted change. A failure does not
    /// undo the change: it is logged, kept for [`Self::last_write_error`] and
    /// returned for the API response.
    pub async fn write_back(&self) -> std::result::Result<(), String> {
        let result = self.save().await.map_err(|e| format!("{e:#}"));
        if let Err(error) = &result {
            error!("Configuration write-back failed; the accepted change remains applied: {error}");
        }
        if let Ok(mut last) = self.last_write_error.lock() {
            *last = result.clone().err();
        }
        result
    }

    /// The most recent write-back failure, if the last write failed.
    pub fn last_write_error(&self) -> Option<String> {
        self.last_write_error
            .lock()
            .ok()
            .and_then(|last| last.clone())
    }

    /// Whether the configuration file is writable.
    pub fn is_writable(&self) -> bool {
        std::fs::OpenOptions::new()
            .append(true)
            .open(&self.config_file_path)
            .is_ok()
    }
}
