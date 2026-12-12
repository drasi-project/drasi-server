// Copyright 2026 The Drasi Authors.
// Licensed under the Apache License, Version 2.0.

//! The durable configuration stores of the instances the Server hosts.

use std::{collections::BTreeMap, path::PathBuf, sync::Arc};

use anyhow::{Context, Result};
use drasi_config_store_redb::RedbConfigurationStore;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use tokio::{io::AsyncReadExt, sync::Mutex};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum ConfigurationStoreConfig {
    Redb {
        #[schema(value_type = String)]
        path: PathBuf,
        #[serde(rename = "keyFile")]
        #[schema(value_type = String)]
        key_file: PathBuf,
    },
}

impl ConfigurationStoreConfig {
    /// What the store provides and requires, without opening it: a redb
    /// store keeps the configuration across restarts, so it provides
    /// `configurationPersistence` (and with it stable component IDs).
    pub fn capabilities(&self) -> drasi_contracts::InstanceClaims {
        match self {
            Self::Redb { .. } => drasi_lib::management::persistent_configuration_claims(),
        }
    }

    pub fn validate(&self) -> Result<()> {
        let Self::Redb { path, key_file } = self;
        anyhow::ensure!(
            !path.as_os_str().is_empty() && !key_file.as_os_str().is_empty(),
            "configurationStore requires nonempty path and keyFile"
        );
        Ok(())
    }
}

struct OpenStore {
    key_digest: [u8; 32],
    provider: Arc<RedbConfigurationStore>,
}

/// The open configuration databases, one per file. The stores hold each
/// instance's configuration; the Server keeps no copy of it.
#[derive(Clone, Default)]
pub struct ConfigurationStores {
    stores: Arc<Mutex<BTreeMap<PathBuf, OpenStore>>>,
}

impl ConfigurationStores {
    /// The ID of the one instance a store holds, for an instance whose
    /// definition names none.
    pub async fn stored_instance_id(
        &self,
        config: &ConfigurationStoreConfig,
    ) -> Result<Option<String>> {
        let provider = self.open(config).await?;
        match provider.configured_instance_ids().await?.as_slice() {
            [] => Ok(None),
            [id] => Ok(Some(id.clone())),
            _ => anyhow::bail!(
                "configurationStore contains several instances; name the instance in its definition (`instance.id`)"
            ),
        }
    }

    pub async fn open(
        &self,
        config: &ConfigurationStoreConfig,
    ) -> Result<Arc<RedbConfigurationStore>> {
        config.validate()?;
        let ConfigurationStoreConfig::Redb { path, key_file } = config;
        let file = match tokio::fs::File::open(key_file).await {
            Ok(file) => file,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                generate_key(path, key_file).await?;
                tokio::fs::File::open(key_file)
                    .await
                    .context("read configuration encryption key")?
            }
            Err(error) => return Err(error).context("read configuration encryption key"),
        };
        let mut key = Vec::with_capacity(33);
        file.take(33)
            .read_to_end(&mut key)
            .await
            .context("read configuration encryption key")?;
        let key: [u8; 32] = key.try_into().map_err(|_| {
            anyhow::anyhow!("configuration key file must contain exactly 32 raw bytes")
        })?;
        let key_digest: [u8; 32] = Sha256::digest(key).into();
        let parent = path
            .parent()
            .filter(|path| !path.as_os_str().is_empty())
            .unwrap_or_else(|| std::path::Path::new("."));
        let name = path
            .file_name()
            .context("configuration database path must name a file")?;
        tokio::fs::create_dir_all(parent)
            .await
            .context("create configuration database directory")?;
        let path = match tokio::fs::canonicalize(path).await {
            Ok(path) => path,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                tokio::fs::canonicalize(parent).await?.join(name)
            }
            Err(error) => return Err(error).context("resolve configuration database path"),
        };
        let mut stores = self.stores.clone().lock_owned().await;
        // The cache guard and provider acquisition survive cancellation together.
        tokio::task::spawn_blocking(move || {
            if let Some(open) = stores.get(&path) {
                anyhow::ensure!(
                    open.key_digest == key_digest,
                    "configuration database is already open with a different encryption key"
                );
                return Ok(open.provider.clone());
            }
            let provider = Arc::new(RedbConfigurationStore::new(&path, key)?);
            stores.insert(
                path,
                OpenStore {
                    key_digest,
                    provider: provider.clone(),
                },
            );
            Ok(provider)
        })
        .await
        .context("configuration database worker failed")?
    }
}

/// Create a configuration key only for a new database. A database without its
/// key fails closed rather than being re-keyed.
async fn generate_key(database: &std::path::Path, key_file: &std::path::Path) -> Result<()> {
    anyhow::ensure!(
        !tokio::fs::try_exists(database).await.unwrap_or(true),
        "configuration encryption key file is missing for an existing configuration database"
    );
    let mut key = [0u8; 32];
    getrandom::getrandom(&mut key)
        .map_err(|error| anyhow::anyhow!("generate configuration encryption key: {error}"))?;
    if let Some(parent) = key_file.parent().filter(|p| !p.as_os_str().is_empty()) {
        tokio::fs::create_dir_all(parent)
            .await
            .context("create configuration key directory")?;
    }
    let key_file = key_file.to_path_buf();
    tokio::task::spawn_blocking(move || -> Result<()> {
        use std::io::Write;
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        let mut file = match options.open(&key_file) {
            Ok(file) => file,
            // A concurrent preparation created it; use that key.
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => return Ok(()),
            Err(error) => return Err(error).context("create configuration encryption key"),
        };
        file.write_all(&key)
            .and_then(|_| file.sync_all())
            .context("write configuration encryption key")?;
        log::info!(
            "Generated configuration encryption key at {}",
            key_file.display()
        );
        Ok(())
    })
    .await
    .context("configuration key worker failed")?
}

/// Starts an instance. A start that leaves the instance running with some
/// components failed (a partial start) keeps it running: the failed
/// components stay stored and their status reports the failure. So does a start
/// that a persisted configuration's unconverged deployment refuses, for
/// inspection and reconciliation.
pub(crate) async fn start_instance(core: &drasi_lib::DrasiLib) -> Result<()> {
    if let Err(error) = core.start().await {
        if !core.is_running().await {
            return Err(error.into());
        }
        if error
            .downcast_ref::<drasi_lib::error::PartialStartError>()
            .is_some()
        {
            log::error!(
                "Instance '{}' started with failed components; they stay stored and their status reports the failure: {error:#}",
                core.config().id
            );
            return Ok(());
        }
        if !core.configuration_is_persistent() {
            return Err(error.into());
        }
        let status = core.management_status().await?;
        if status.topology_converged {
            return Err(error.into());
        }
        log::warn!(
            "Deployment revision {} is not ready; retained for inspection and reconciliation: {error}",
            status.revision
        );
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use drasi_lib::management::ConfigurationStore;

    use super::{ConfigurationStoreConfig, ConfigurationStores};

    /// What `validate` assumes of a configured store, without opening it, is
    /// what the store an instance runs with declares.
    #[tokio::test]
    async fn a_stores_capabilities_are_known_before_it_is_opened() -> anyhow::Result<()> {
        let directory = tempfile::tempdir()?;
        let config = ConfigurationStoreConfig::Redb {
            path: directory.path().join("configuration.redb"),
            key_file: directory.path().join("configuration.key"),
        };
        let opened = ConfigurationStores::default().open(&config).await?;
        assert_eq!(config.capabilities(), opened.capabilities());
        assert!(config.capabilities().provides(
            drasi_contracts::Capability::ConfigurationPersistence,
            &drasi_contracts::Site::Component,
        ));
        Ok(())
    }
}
