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
use axum::{routing::get, Router};
use log::{debug, info, warn};
use std::fs::OpenOptions;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::sync::RwLock;
use tower_http::cors::CorsLayer;
use tower_http::services::ServeDir;
use utoipa::OpenApi;
use utoipa_swagger_ui::SwaggerUi;

use crate::api;
use crate::api::mappings::{map_server_settings, DtoMapper};
use crate::config::{DrasiLibInstanceConfig, DrasiServerConfig};
use crate::instance_host::InstanceHost;
use crate::instance_registry::InstanceRegistry;
use crate::load_config_file;
use crate::persistence::ConfigPersistence;
use crate::plugin_orchestrator::PluginOrchestrator;
use crate::plugin_registry::PluginRegistry;
use crate::{telemetry::StandaloneTelemetry, TelemetryBindings};
use drasi_host_sdk::lifecycle::PluginLifecycleManager;
use drasi_lib::DrasiLib;

pub(crate) mod lifecycle;
pub use lifecycle::{
    CleanupPhase, CleanupStatus, ServerCleanupError, ServerCleanupHandle, ServerPreparation,
};

#[cfg(test)]
#[path = "server/lifecycle_tests.rs"]
mod lifecycle_tests;

pub struct DrasiServer {
    instances: Vec<PreparedInstance>,
    enable_api: bool,
    enable_ui: bool,
    host: String,
    port: u16,
    config_file_path: Option<String>,
    loaded_configuration: Option<DrasiServerConfig>,
    read_only: Arc<bool>,
    plugin_registry: Arc<RwLock<PluginRegistry>>,
    plugin_orchestrator: Arc<PluginOrchestrator>,
    cors_allowed_origins: Vec<String>,
    instance_host: InstanceHost,
    instance_registry: InstanceRegistry,
    metrics_config: Option<crate::telemetry::MetricsConfig>,
    cleanup: ServerCleanupHandle,
    new_telemetry: bool,
    prometheus: Option<crate::telemetry::prometheus::PreparedPrometheus>,
    inspection: Option<Arc<api::v1::telemetry_handlers::TelemetryInspection>>,
}

impl Drop for DrasiServer {
    fn drop(&mut self) {
        if let Err(error) = self.cleanup.request_shutdown() {
            log::error!("Server cleanup remains owned but could not be scheduled: {error}");
        }
    }
}

struct RunningWait(ServerCleanupHandle);

impl Drop for RunningWait {
    fn drop(&mut self) {
        if let Err(error) = self.0.request_shutdown() {
            log::error!("Server run waiter ended; cleanup remains owned: {error}");
        }
    }
}

struct PreparedInstance {
    id_hint: Option<String>,
    core: DrasiLib,
    /// The configuration the instance was built from; none for a prebuilt
    /// instance.
    config: Option<DrasiLibInstanceConfig>,
    published: bool,
}

/// Where the Server's plugins come from.
pub enum PluginSource {
    /// Shared libraries in a directory, verified unless `skip_verification`.
    Directory {
        dir: PathBuf,
        skip_verification: bool,
    },
    /// A registry the program populated, for example with statically linked
    /// plugins.
    Registry(PluginRegistry),
}

enum FileTelemetry {
    Standalone,
    Borrowed(TelemetryBindings),
    Initialized(TelemetryBindings),
}

impl DrasiServer {
    /// Create a new DrasiServer from a configuration file
    pub async fn new(
        config_path: PathBuf,
        port: u16,
        plugins_dir: PathBuf,
        skip_verification: bool,
        enable_ui: bool,
    ) -> Result<Self> {
        Self::prepare_new(config_path, port, plugins_dir, skip_verification, enable_ui)
            .finish()
            .await
    }

    /// Prepare configured startup with owned logging before plugin construction.
    pub fn prepare_new(
        config_path: PathBuf,
        port: u16,
        plugins_dir: PathBuf,
        skip_verification: bool,
        enable_ui: bool,
    ) -> ServerPreparation<Self> {
        Self::prepare_file(
            config_path,
            port,
            plugins_dir,
            skip_verification,
            enable_ui,
            ServerCleanupHandle::bootstrap(),
            FileTelemetry::Standalone,
        )
    }

    /// Borrow host integrations; a simultaneous YAML telemetry section rejects.
    pub fn prepare_new_with_telemetry(
        config_path: PathBuf,
        port: u16,
        plugins_dir: PathBuf,
        skip_verification: bool,
        enable_ui: bool,
        bindings: TelemetryBindings,
    ) -> ServerPreparation<Self> {
        Self::prepare_file(
            config_path,
            port,
            plugins_dir,
            skip_verification,
            enable_ui,
            ServerCleanupHandle::bootstrap(),
            FileTelemetry::Borrowed(bindings),
        )
    }

    /// Transfer an already initialized standalone owner without reinstalling globals.
    pub fn prepare_new_with_runtime(
        config_path: PathBuf,
        port: u16,
        plugins_dir: PathBuf,
        skip_verification: bool,
        enable_ui: bool,
        runtime: StandaloneTelemetry,
    ) -> ServerPreparation<Self> {
        let (bindings, cleanup) = runtime.into_server_parts();
        Self::prepare_file(
            config_path,
            port,
            plugins_dir,
            skip_verification,
            enable_ui,
            cleanup,
            FileTelemetry::Initialized(bindings),
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn prepare_file(
        config_path: PathBuf,
        port: u16,
        plugins_dir: PathBuf,
        skip_verification: bool,
        enable_ui: bool,
        cleanup: ServerCleanupHandle,
        telemetry: FileTelemetry,
    ) -> ServerPreparation<Self> {
        Self::prepare_with_source(
            config_path,
            port,
            PluginSource::Directory {
                dir: plugins_dir,
                skip_verification,
            },
            enable_ui,
            cleanup,
            telemetry,
        )
    }

    /// Prepare configured startup with a plugin registry the program
    /// populated, for example with statically linked plugins, and borrowed
    /// telemetry. No plugin directory is read.
    pub fn prepare_with_plugin_registry(
        config_path: PathBuf,
        port: u16,
        enable_ui: bool,
        plugins: PluginRegistry,
        bindings: TelemetryBindings,
    ) -> ServerPreparation<Self> {
        Self::prepare_with_source(
            config_path,
            port,
            PluginSource::Registry(plugins),
            enable_ui,
            ServerCleanupHandle::bootstrap(),
            FileTelemetry::Borrowed(bindings),
        )
    }

    fn prepare_with_source(
        config_path: PathBuf,
        port: u16,
        plugins: PluginSource,
        enable_ui: bool,
        cleanup: ServerCleanupHandle,
        telemetry: FileTelemetry,
    ) -> ServerPreparation<Self> {
        let submitted = (|| {
            let admission = cleanup.admit()?;
            ServerPreparation::start_blocking(admission, move |owner| {
                tokio::runtime::Handle::try_current()?.block_on(Self::prepare_file_inner(
                    config_path,
                    port,
                    plugins,
                    enable_ui,
                    owner,
                    telemetry,
                ))
            })
        })();
        match submitted {
            Ok(preparation) => preparation,
            Err(error) => ServerPreparation::failed(cleanup, error),
        }
    }

    async fn load_plugin_directory(
        config: &mut DrasiServerConfig,
        plugins_dir: &std::path::Path,
        skip_verification: bool,
    ) -> Result<(
        PluginRegistry,
        Vec<crate::dynamic_loading::StartupPluginRecord>,
    )> {
        // CLI --skip-verification flag overrides config (disables when set)
        if skip_verification {
            config.verify_plugins = false;
        }
        let config = &*config;
        let plugins_dir = plugins_dir.to_path_buf();
        let mut plugin_registry = PluginRegistry::new();
        crate::plugin_registry::register_core_plugins(&mut plugin_registry)?;

        // Auto-install plugins from registry if configured
        if config.auto_install_plugins && !config.plugins.is_empty() {
            if config.verify_plugins {
                let registry = config
                    .plugin_registry
                    .as_deref()
                    .unwrap_or("ghcr.io/drasi-project");
                anyhow::ensure!(
                    !matches!(
                        drasi_host_sdk::registry::PluginSourceKind::parse(registry),
                        drasi_host_sdk::registry::PluginSourceKind::LocalDir(_)
                    ),
                    "Local plugin discovery executes metadata before signature verification; use signed OCI plugins or explicitly disable verification for trusted local builds"
                );
            }
            crate::plugin_install::auto_install_plugins(config, &plugins_dir, false).await?;
        }

        // When verify_plugins is enabled, re-verify plugin signatures against the
        // OCI registry (not the lockfile cache, which could be tampered with).
        // Verifications run in parallel for speed.
        let mut verified_files = if config.verify_plugins {
            use drasi_host_sdk::registry::{
                matches_trusted_identity, CosignVerifier, RegistryAuth, SignatureStatus,
                TrustedIdentity, VerificationConfig,
            };

            let lockfile = crate::plugin_lockfile::PluginLockfile::read(&plugins_dir)
                .ok()
                .flatten()
                .unwrap_or_default();

            if lockfile.is_empty() {
                warn!("verify_plugins enabled but no lockfile found — no plugins will be loaded");
                Some(std::collections::HashSet::new())
            } else {
                // Build the list of trusted identities from config,
                // defaulting to drasi-project if none configured.
                let trusted: Vec<TrustedIdentity> = if config.trusted_identities.is_empty() {
                    vec![TrustedIdentity {
                        issuer: "https://token.actions.githubusercontent.com".to_string(),
                        subject_pattern: "https://github.com/drasi-project/*".to_string(),
                    }]
                } else {
                    config
                        .trusted_identities
                        .iter()
                        .map(|ti| TrustedIdentity {
                            issuer: ti.issuer.clone(),
                            subject_pattern: ti.subject_pattern.clone(),
                        })
                        .collect()
                };

                let verifier = CosignVerifier::new(VerificationConfig {
                    enabled: true,
                    ..Default::default()
                });

                // Convert registry auth for the verifier
                let host_auth = crate::plugin_operations::PluginOperations::registry_auth();
                let oci_auth = match &host_auth {
                    RegistryAuth::Anonymous => oci_client::secrets::RegistryAuth::Anonymous,
                    RegistryAuth::Basic { username, password } => {
                        oci_client::secrets::RegistryAuth::Basic(username.clone(), password.clone())
                    }
                };

                // Build batch: (oci_reference, filename) from lockfile
                let batch: Vec<(String, String)> = lockfile
                    .plugins
                    .values()
                    .map(|p| (p.reference.clone(), p.filename.clone()))
                    .collect();

                // Verify all plugins in parallel against the registry
                let results = verifier.verify_batch(batch, &oci_auth).await;

                let allowed: std::collections::HashSet<String> = results
                    .into_iter()
                    .filter_map(|(filename, status)| match status {
                        SignatureStatus::Verified(v)
                            if matches_trusted_identity(&v, &trusted) =>
                        {
                            info!(
                                "✓ {filename} — trusted (issuer={}, subject={})",
                                v.issuer, v.subject
                            );
                            Some(filename)
                        }
                        SignatureStatus::Verified(v) => {
                            warn!(
                                "✗ {filename} — signed but not from a trusted identity (issuer={}, subject={})",
                                v.issuer, v.subject
                            );
                            None
                        }
                        SignatureStatus::Tampered(reason) => {
                            log::error!(
                                "⚠ {filename} — TAMPERED: {reason}"
                            );
                            None
                        }
                        SignatureStatus::Unsigned => None,
                    })
                    .collect();

                Some(allowed)
            }
        } else {
            None
        };

        // Verify file integrity against lockfile hashes
        if plugins_dir.exists() {
            let lockfile = crate::plugin_lockfile::PluginLockfile::read(&plugins_dir)
                .ok()
                .flatten()
                .unwrap_or_default();

            if !lockfile.is_empty() {
                use crate::plugin_lockfile::FileIntegrityStatus;
                let integrity = lockfile.verify_file_integrity(&plugins_dir);
                for (filename, status) in &integrity {
                    match status {
                        FileIntegrityStatus::Ok => {
                            debug!("✓ {filename} — integrity verified");
                        }
                        FileIntegrityStatus::Tampered { expected, actual } => {
                            log::error!(
                                "⚠ {filename} — TAMPERED: expected hash {expected}, got {actual}"
                            );
                            // Remove from allowed files if signature verification is enabled
                            if let Some(ref mut allowed) = verified_files {
                                allowed.remove(filename);
                            }
                        }
                        FileIntegrityStatus::NoHash => {
                            warn!("{filename} — no integrity hash in lockfile; cannot verify the local binary");
                            if let Some(ref mut allowed) = verified_files {
                                allowed.remove(filename);
                            }
                        }
                        FileIntegrityStatus::Missing => {
                            debug!("{filename} — file not on disk");
                        }
                        FileIntegrityStatus::Error(e) => {
                            warn!("{filename} — integrity check error: {e}");
                            if let Some(ref mut allowed) = verified_files {
                                allowed.remove(filename);
                            }
                        }
                    }
                }
            }
        }

        let mut records = Vec::new();
        if plugins_dir.exists() {
            let load_stats = crate::dynamic_loading::load_plugins(
                &plugins_dir,
                &mut plugin_registry,
                verified_files.as_ref(),
            )?;
            records = load_stats.loaded_plugins;
        }
        Ok((plugin_registry, records))
    }

    async fn prepare_file_inner(
        config_path: PathBuf,
        port: u16,
        plugins: PluginSource,
        enable_ui: bool,
        cleanup: ServerCleanupHandle,
        telemetry: FileTelemetry,
    ) -> Result<Self> {
        let mut config = crate::config::loader::load_config_file_with_overrides(
            &config_path,
            Some(port),
            Some(enable_ui),
        )?;
        let resolved_settings = map_server_settings(&config, &DtoMapper::new())?;
        let new_telemetry =
            config.telemetry.is_some() || matches!(&telemetry, FileTelemetry::Borrowed(_));
        anyhow::ensure!(
            !matches!(&telemetry, FileTelemetry::Borrowed(_)) || config.telemetry.is_none(),
            "Configured telemetry and borrowed telemetry bindings are mutually exclusive"
        );
        let effective = config.resolved_telemetry(&DtoMapper::new(), port, enable_ui)?;
        if let Some(effective) = &effective {
            effective.ensure_runtime_available()?;
        }
        let runtime_registry = InstanceRegistry::new();
        cleanup.retain_registry(runtime_registry.clone())?;
        let mut prometheus = None;
        let mut inspection = None;
        let bindings = match telemetry {
            FileTelemetry::Borrowed(bindings) => {
                cleanup.retain_bindings(bindings.clone())?;
                bindings
            }
            owned => {
                let bindings = match owned {
                    FileTelemetry::Initialized(bindings) => bindings,
                    _ => StandaloneTelemetry::initialize_logging(
                        &cleanup,
                        resolved_settings.log_level.clone(),
                    )?,
                };
                if let Some(effective) = effective {
                    let collection = crate::telemetry::runtime::prepare_collection(
                        &cleanup,
                        effective,
                        &runtime_registry,
                        bindings,
                    )
                    .await?;
                    prometheus = collection.prometheus;
                    inspection = collection.inspection;
                    collection.bindings
                } else {
                    bindings
                }
            }
        };
        let runtime_registry =
            runtime_registry.with_runtime_context(bindings.clone(), cleanup.clone());

        let (plugin_registry, startup_plugin_records, plugins_dir) = match plugins {
            PluginSource::Directory {
                dir,
                skip_verification,
            } => {
                let (registry, records) =
                    Self::load_plugin_directory(&mut config, &dir, skip_verification).await?;
                (registry, records, Some(dir))
            }
            PluginSource::Registry(registry) => (registry, Vec::new(), None),
        };
        let plugin_registry = Arc::new(RwLock::new(plugin_registry));

        // Create the plugin lifecycle and orchestration layers
        let lifecycle = Arc::new(PluginLifecycleManager::new(plugin_registry.clone()));
        let plugin_orchestrator = Arc::new(match &plugins_dir {
            Some(plugins_dir) => PluginOrchestrator::with_ops(
                lifecycle,
                plugins_dir.clone(),
                crate::plugin_operations::PluginOperations::from_config(
                    &config,
                    plugins_dir.clone(),
                ),
                crate::plugin_operations::PluginOperations::verification_config(&config),
            ),
            None => PluginOrchestrator::new(lifecycle),
        });
        plugin_orchestrator
            .bind_instances(runtime_registry.clone())
            .await?;
        cleanup.retain_runtime(
            runtime_registry.clone(),
            plugin_registry.clone(),
            plugin_orchestrator.clone(),
        )?;

        // Register startup-loaded plugins in the orchestrator
        plugin_orchestrator
            .record_startup_plugins(&startup_plugin_records)
            .await;

        let instance_host = InstanceHost::new(
            plugin_registry.clone(),
            crate::managed_configuration::ConfigurationStores::default(),
        );

        // Start plugin hot-reload watcher if configured
        let start_watcher = || async {
            if let (true, Some(plugins_dir)) = (config.hot_reload_plugins, &plugins_dir) {
                use drasi_host_sdk::watcher::{PluginWatcher, PluginWatcherConfig};

                let watcher_config = PluginWatcherConfig {
                    plugins_dir: plugins_dir.clone(),
                    debounce: std::time::Duration::from_millis(config.hot_reload_debounce_ms),
                };
                let watcher = PluginWatcher::new(watcher_config);
                let mut rx = watcher.subscribe();
                let orchestrator_for_watcher = plugin_orchestrator.clone();
                let watcher_admission = cleanup.admit()?;
                let cleanup_for_watcher = cleanup.clone();

                let backend = watcher.prepare_owned_polling();
                cleanup.retain_watcher(backend.clone())?;
                backend.start().await.map_err(anyhow::Error::new)?;

                // Spawn a task that receives file events and applies the configured policy
                cleanup.start_watcher(watcher_admission, async move {
                    loop {
                        let event = tokio::select! {
                            biased;
                            _ = cleanup_for_watcher.admission_closed() => break,
                            event = rx.recv() => event,
                        };
                        match event {
                            Ok(event) => {
                                use drasi_host_sdk::plugin_types::PluginFileEvent;
                                match event {
                                    PluginFileEvent::Added(path)
                                    | PluginFileEvent::Changed(path) => {
                                        info!("Plugin file change detected: {}", path.display());
                                        match orchestrator_for_watcher
                                            .load_plugin_locked(&path)
                                            .await
                                        {
                                            Ok(info) => info!(
                                                "Hot-reloaded plugin: {} ({})",
                                                info.id, info.status
                                            ),
                                            Err(e) => warn!(
                                                "Failed to hot-reload plugin {}: {e}",
                                                path.display()
                                            ),
                                        }
                                    }
                                    PluginFileEvent::Removed(path) => {
                                        info!("Plugin file removed: {}", path.display());
                                    }
                                }
                            }
                            Err(tokio::sync::broadcast::error::RecvError::Lagged(n)) => {
                                warn!("Plugin watcher lagged, missed {n} events");
                            }
                            Err(tokio::sync::broadcast::error::RecvError::Closed) => {
                                break;
                            }
                        }
                    }
                })?;
                info!(
                    "Plugin hot-reload enabled (owned polling, debounce/scan interval: {}ms)",
                    config.hot_reload_debounce_ms
                );
                Ok::<_, anyhow::Error>(())
            } else {
                Ok(())
            }
        };

        // Read-only mode is ONLY enabled when the config file is not writable;
        // persistConfig: false means "don't save changes" but still allows API mutations.
        let file_writable = Self::check_write_access(&config_path);
        let read_only = !file_writable;
        if !file_writable {
            warn!("Config file is not writable. API in READ-ONLY mode.");
        } else if !resolved_settings.persist_config {
            info!("YAML persistence disabled by configuration (persistConfig: false).");
        } else {
            info!("Persistence ENABLED. API modifications will be saved to config file.");
        }

        let mut instances = Vec::new();
        let preparation = async {
            for instance in &config.instances {
                let core = instance_host
                    .build(instance, |builder| runtime_registry.bind_builder(builder))
                    .await?;
                let id = core.config().id.clone();
                cleanup.retain_core(Arc::new(core.clone()))?;
                runtime_registry
                    .publish_instance(id.clone(), Arc::new(core.clone()))
                    .await?;
                info!("Prepared instance '{id}' ({:?})", core.seed_outcome());
                instances.push(PreparedInstance {
                    id_hint: Some(id),
                    core,
                    config: Some(instance.clone()),
                    published: true,
                });
            }
            Ok::<_, anyhow::Error>(())
        }
        .await;
        preparation?;
        start_watcher().await?;

        Ok(Self {
            instances,
            enable_api: true,
            enable_ui,
            host: resolved_settings.host,
            port,
            config_file_path: Some(config_path.to_string_lossy().to_string()),
            read_only: Arc::new(read_only),
            plugin_registry,
            plugin_orchestrator,
            cors_allowed_origins: config.cors_allowed_origins.clone(),
            instance_host,
            instance_registry: runtime_registry,
            metrics_config: config.metrics.clone(),
            loaded_configuration: Some(config),
            cleanup,
            new_telemetry,
            prometheus,
            inspection,
        })
    }

    /// Create a DrasiServer from a pre-built core (for use with builder)
    pub fn from_core(
        core: DrasiLib,
        enable_api: bool,
        enable_ui: bool,
        host: String,
        port: u16,
        config_file_path: Option<String>,
    ) -> Self {
        Self::from_cores(
            vec![(core, None)],
            enable_api,
            enable_ui,
            host,
            port,
            config_file_path,
        )
    }

    /// Create a DrasiServer from multiple pre-built cores (for builder multi-instance usage)
    pub fn from_cores(
        cores: Vec<(DrasiLib, Option<String>)>,
        enable_api: bool,
        enable_ui: bool,
        host: String,
        port: u16,
        config_file_path: Option<String>,
    ) -> Self {
        let cleanup = ServerCleanupHandle::prepared(
            cores
                .iter()
                .map(|(core, _)| Arc::new(core.clone()))
                .collect(),
        );
        Self::assemble(
            cores,
            enable_api,
            enable_ui,
            host,
            port,
            config_file_path,
            cleanup,
            false,
            None,
            None,
        )
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn from_prepared_cores(
        cores: Vec<(DrasiLib, Option<String>)>,
        enable_api: bool,
        enable_ui: bool,
        host: String,
        port: u16,
        config_file_path: Option<String>,
        cleanup: ServerCleanupHandle,
        new_telemetry: bool,
        registry: InstanceRegistry,
        live_view_token: Option<Arc<str>>,
    ) -> Self {
        let cores = cores
            .into_iter()
            .map(|(core, _)| {
                let id = core.config().id.clone();
                (core, Some(id))
            })
            .collect();
        Self::assemble(
            cores,
            enable_api,
            enable_ui,
            host,
            port,
            config_file_path,
            cleanup,
            new_telemetry,
            Some(registry),
            live_view_token,
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn assemble(
        cores: Vec<(DrasiLib, Option<String>)>,
        enable_api: bool,
        enable_ui: bool,
        host: String,
        port: u16,
        config_file_path: Option<String>,
        cleanup: ServerCleanupHandle,
        new_telemetry: bool,
        registry: Option<InstanceRegistry>,
        live_view_token: Option<Arc<str>>,
    ) -> Self {
        let instances = cores
            .into_iter()
            .map(|(core, id_hint)| PreparedInstance {
                id_hint,
                core,
                config: None,
                published: registry.is_some(),
            })
            .collect();

        let plugin_registry = Arc::new(RwLock::new(PluginRegistry::new()));
        let lifecycle = Arc::new(PluginLifecycleManager::new(plugin_registry.clone()));
        let plugin_orchestrator = Arc::new(PluginOrchestrator::new(lifecycle));
        // Instances the program built get live views only when the Server's
        // builder gave them its host and secret store (`live_view_token`).
        let instance_host = InstanceHost::with_live_view_token(
            plugin_registry.clone(),
            Default::default(),
            live_view_token.unwrap_or_else(crate::live_view::new_token),
        );
        let instance_registry = registry.unwrap_or_else(|| match cleanup.bindings() {
            Some(bindings) => {
                InstanceRegistry::new().with_runtime_context(bindings, cleanup.clone())
            }
            None => InstanceRegistry::new().with_cleanup_context(cleanup.clone()),
        });
        Self {
            instances,
            enable_api,
            enable_ui,
            host,
            port,
            config_file_path,
            read_only: Arc::new(false),
            plugin_registry,
            plugin_orchestrator,
            cors_allowed_origins: Vec::new(), // No cross-origin access unless origins are listed
            instance_host,
            instance_registry,
            loaded_configuration: None,
            metrics_config: None,
            cleanup,
            new_telemetry,
            prometheus: None,
            inspection: None,
        }
    }

    pub(crate) fn with_prepared_prometheus(
        mut self,
        prometheus: Option<crate::telemetry::prometheus::PreparedPrometheus>,
    ) -> Self {
        self.prometheus = prometheus;
        self
    }

    pub(crate) fn with_prepared_inspection(
        mut self,
        inspection: Option<Arc<api::v1::telemetry_handlers::TelemetryInspection>>,
    ) -> Self {
        self.inspection = inspection;
        self
    }

    /// Address retained instance cleanup independently of Server serving.
    pub fn cleanup_handle(&self) -> ServerCleanupHandle {
        self.cleanup.clone()
    }

    /// Check an already-configured Core without injecting or replacing handles.
    ///
    /// The caller owns borrowed providers. Exposed policy, scope, capability
    /// and logging identity are checked; opaque collector/recorder identity
    /// and exporter health remain the caller's preconfiguration obligations.
    ///
    /// ```no_run
    /// use drasi_server::{DrasiLib, DrasiServer, TelemetryBindings};
    /// use std::time::Duration;
    /// use tokio::time::Instant;
    ///
    /// # async fn example(core: DrasiLib, bindings: TelemetryBindings) -> anyhow::Result<()> {
    /// let server = DrasiServer::from_core_with_telemetry(
    ///     core, false, false, "127.0.0.1".into(), 8080, None, bindings,
    /// ).await?;
    /// server.cleanup_handle()
    ///     .wait_until(Instant::now() + Duration::from_secs(30)).await?;
    /// // Borrowed providers are still open and remain application-owned.
    /// # Ok(())
    /// # }
    /// ```
    pub async fn from_core_with_telemetry(
        core: DrasiLib,
        enable_api: bool,
        enable_ui: bool,
        host: String,
        port: u16,
        config_file_path: Option<String>,
        bindings: crate::TelemetryBindings,
    ) -> Result<Self> {
        Self::from_cores_with_telemetry(
            vec![(core, None)],
            enable_api,
            enable_ui,
            host,
            port,
            config_file_path,
            bindings,
        )
        .await
    }

    /// Retain all supplied Cores through checked validation and any rollback.
    pub async fn from_cores_with_telemetry(
        cores: Vec<(DrasiLib, Option<String>)>,
        enable_api: bool,
        enable_ui: bool,
        host: String,
        port: u16,
        config_file_path: Option<String>,
        bindings: crate::TelemetryBindings,
    ) -> Result<Self> {
        let cleanup = ServerCleanupHandle::prepared(
            cores
                .iter()
                .map(|(core, _)| Arc::new(core.clone()))
                .collect(),
        );
        let submitted = (|| {
            let admission = cleanup.admit()?;
            ServerPreparation::start(admission, move |owner| async move {
                owner.retain_bindings(bindings.clone())?;
                let registry =
                    InstanceRegistry::new().with_runtime_context(bindings.clone(), owner.clone());
                owner.retain_registry(registry.clone())?;
                let mut ids = std::collections::HashSet::new();
                for (core, _) in &cores {
                    bindings.validate_prebuilt(core).await?;
                    anyhow::ensure!(
                        ids.insert(core.config().id.clone()),
                        "Duplicate prebuilt Core instance ID"
                    );
                    registry
                        .publish_instance(core.config().id.clone(), Arc::new(core.clone()))
                        .await?;
                }
                Ok(Self::from_prepared_cores(
                    cores,
                    enable_api,
                    enable_ui,
                    host,
                    port,
                    config_file_path,
                    owner,
                    true,
                    registry,
                    None,
                ))
            })
        })();
        match submitted {
            Ok(preparation) => preparation,
            Err(error) => ServerPreparation::failed(cleanup, error),
        }
        .finish()
        .await
    }

    /// Check if we have write access to the config file
    fn check_write_access(path: &PathBuf) -> bool {
        // Try to open the file with write permissions
        OpenOptions::new().append(true).open(path).is_ok()
    }

    /// Configure optional OTLP progress metrics for a programmatically built server.
    pub fn with_metrics(mut self, config: crate::telemetry::MetricsConfig) -> Result<Self> {
        anyhow::ensure!(
            !self.new_telemetry,
            "Legacy progress metrics cannot be combined with configured telemetry or borrowed telemetry bindings"
        );
        config.validate()?;
        self.metrics_config = Some(config);
        Ok(self)
    }

    /// Request the same cleanup attempt as signals, cancellation and startup
    /// rollback. The first request anchors the overall 30-second wait.
    pub async fn shutdown(&self) -> Result<()> {
        self.cleanup.shutdown().await
    }

    /// Consume the Server, retaining a cleanup address before calling this if
    /// the embedding application may cancel its wait or keep Tokio alive later.
    pub async fn run(self) -> Result<()> {
        let cleanup = self.cleanup.clone();
        let _waiter = RunningWait(cleanup.clone());
        let work = cleanup.start_management(move || async move {
            let mut server = self;
            if let Err(error) = server.run_until_shutdown().await {
                server.cleanup.record_failure(error);
            }
        })?;
        cleanup.admission_closed().await;
        let outcome = cleanup.shutdown().await;
        if outcome.is_ok() {
            work.finish().await?;
            info!("Drasi Server shutdown complete");
        }
        outcome
    }

    #[allow(clippy::print_stdout)]
    async fn run_until_shutdown(&mut self) -> Result<()> {
        let startup = self.cleanup.admit()?;
        #[cfg(unix)]
        let (mut interrupt, mut terminate) = {
            use tokio::signal::unix::{signal, SignalKind};
            (
                signal(SignalKind::interrupt()).context("Failed to register SIGINT handler")?,
                signal(SignalKind::terminate()).context("Failed to register SIGTERM handler")?,
            )
        };
        let signal_cleanup = self.cleanup.clone();
        self.cleanup.start_signal(async move {
            #[cfg(unix)]
            {
                tokio::select! {
                    _ = signal_cleanup.admission_closed() => Ok(()),
                    received = interrupt.recv() => received.context("SIGINT signal stream closed"),
                    received = terminate.recv() => received.context("SIGTERM signal stream closed"),
                }
            }
            #[cfg(not(unix))]
            {
                tokio::select! {
                    _ = signal_cleanup.admission_closed() => Ok(()),
                    result = tokio::signal::ctrl_c() => result.context("Failed to listen for Ctrl+C"),
                }
            }
        })?;

        println!("Starting Drasi Server");
        println!("  Version: {}", env!("CARGO_PKG_VERSION"));
        println!("  Rust: {}", env!("DRASI_RUSTC_VERSION"));
        println!("  Plugin SDK crate: {}", env!("DRASI_PLUGIN_SDK_VERSION"));
        println!("  Plugin ABI: {}", drasi_host_sdk::plugins::ABI_VERSION);
        if let Some(config_file) = &self.config_file_path {
            println!("  Config file: {config_file}");
        }
        println!("  API Port: {}", self.port);
        println!(
            "  Log level: {}",
            std::env::var("RUST_LOG").unwrap_or_else(|_| "info".to_string())
        );
        info!("Initializing Drasi Server");

        let registry = self.instance_registry.clone();
        self.cleanup.retain_runtime(
            registry.clone(),
            self.plugin_registry.clone(),
            self.plugin_orchestrator.clone(),
        )?;
        let mut instance_configs = Vec::new();
        let mut starting = Vec::new();

        // Every instance is published before the API serves and is started
        // after it, so a slow or failing start never keeps the API away.
        let instances = std::mem::take(&mut self.instances);
        for instance in instances {
            let core = instance.core;
            let id = match instance.id_hint {
                Some(id) => id,
                None => core
                    .current_config()
                    .await
                    .map(|c| c.id.clone())
                    .map_err(|e| anyhow::anyhow!("Failed to resolve DrasiLib id: {e}"))?,
            };

            let core = Arc::new(core);
            println!("  Instance '{id}': ComputationGraph");
            if let Some(config) = instance.config {
                instance_configs.push((id.clone(), config));
            }
            if !instance.published {
                registry.publish_instance(id.clone(), core.clone()).await?;
            }
            starting.push((id, core));
        }

        if let Some(config) = &self.metrics_config {
            let metrics = Arc::new(tokio::sync::Mutex::new(
                crate::telemetry::MetricsRuntime::default(),
            ));
            self.cleanup.retain_metrics(metrics.clone())?;
            metrics
                .lock()
                .await
                .start(config.clone(), &registry)
                .await?;
        }
        self.plugin_orchestrator
            .bind_instances(registry.clone())
            .await?;

        // Initialize persistence if a config file is provided
        let config_persistence = if let Some(config_file) = &self.config_file_path {
            if !*self.read_only {
                let config = match &self.loaded_configuration {
                    Some(config) => config.clone(),
                    None => load_config_file(PathBuf::from(config_file))?,
                };
                let mapper = DtoMapper::new();
                let resolved_settings = map_server_settings(&config, &mapper)?;
                let persistence_enabled = resolved_settings.persist_config;

                if persistence_enabled {
                    // Persistence is enabled - create ConfigPersistence instance
                    let persistence = Arc::new(ConfigPersistence::new(
                        PathBuf::from(config_file),
                        registry.clone(),
                        self.host.clone(),
                        self.port,
                        resolved_settings.log_level,
                        true, // persist_config = true
                        &config,
                    ));
                    for (id, instance) in instance_configs {
                        persistence.register_instance(id, instance).await;
                    }

                    info!("Configuration persistence enabled");
                    Some(persistence)
                } else {
                    info!("Configuration persistence disabled (persist_config: false)");
                    None
                }
            } else {
                info!("Configuration persistence disabled (read-only mode)");
                None
            }
        } else {
            info!("No config file provided - persistence disabled");
            None
        };

        let management = if self.enable_api {
            let app = self
                .management_router(registry.clone(), config_persistence.clone())
                .await?;
            let socket = tokio::net::TcpListener::bind((self.host.as_str(), self.port)).await?;
            Some((socket, app))
        } else {
            None
        };
        let prometheus = match &self.prometheus {
            Some(prometheus) => prometheus.bind_separate(&self.host).await?,
            None => None,
        };
        // All required sockets are bound before either listener can serve or
        // collection is activated. Failure above drops every partial binding.
        if let Some((socket, app)) = management {
            self.cleanup
                .serve_listener(lifecycle::ApiListener::Management, socket, app)?;
        }
        if let Some((socket, app)) = prometheus {
            self.cleanup
                .serve_listener(lifecycle::ApiListener::Prometheus, socket, app)?;
        }
        if self.metrics_config.is_none() {
            self.cleanup.activate_collection().await?;
        }
        for (id, core) in starting {
            info!("Starting ComputationGraph instance '{id}'");
            // A stalled start must still observe shutdown requests. Server
            // cleanup owns every prepared core and shuts them down.
            let started = tokio::select! {
                result = crate::managed_configuration::start_instance(&core) => Some(result),
                _ = self.cleanup.admission_closed() => None,
            };
            match started {
                Some(result) => result?,
                None => {
                    warn!("Shutdown requested while starting instance '{id}'");
                    anyhow::bail!("Drasi Server shutdown requested during startup");
                }
            }
        }
        if self.cleanup.admission_is_open() {
            self.cleanup.running()?;
            if self.enable_api {
                info!(
                    "Drasi Server started successfully with API on port {}",
                    self.port
                );
            } else {
                info!("Drasi Server started successfully (API disabled)");
            }
        }
        drop(startup);

        self.cleanup.admission_closed().await;

        info!("Shutting down Drasi Server");
        Ok(())
    }

    async fn management_router(
        &self,
        registry: InstanceRegistry,
        config_persistence: Option<Arc<ConfigPersistence>>,
    ) -> Result<Router> {
        let openapi_v1 = api::ApiDocV1::openapi();

        // Build the v1 API router
        let v1_router = api::build_v1_router(
            registry.clone(),
            self.read_only.clone(),
            config_persistence.clone(),
            self.instance_host.clone(),
        );

        // Build the plugin management sub-router
        let plugin_router = api::v1::build_plugin_router(
            self.plugin_orchestrator.clone(),
            registry.clone(),
            self.read_only.clone(),
        );

        // Build the main application router
        let cleanup = self.cleanup.clone();
        let mut app = Router::new()
            // Health check at root level (operational endpoint, not versioned)
            .route("/health", get(move || api::health_check(cleanup.clone())))
            // API versions endpoint
            .route("/api/versions", get(api::list_api_versions))
            // Nest v1 API under /api/v1
            .nest("/api/v1", v1_router)
            // Nest plugin management API under /api/v1/plugins
            .nest("/api/v1/plugins", plugin_router)
            .route(
                "/api/v1/openapi.json",
                get(move || {
                    let spec = openapi_v1.clone();
                    async move { axum::Json(spec) }
                }),
            )
            .merge(
                SwaggerUi::new("/api/v1/docs")
                    .config(utoipa_swagger_ui::Config::from("/api/v1/openapi.json")),
            );

        // Serve the Drasi Server Admin UI if enabled
        let ui_dir = std::path::Path::new("ui/dist");
        let has_filesystem_ui = ui_dir.join("index.html").exists();
        let has_embedded_ui = crate::ui_assets::has_embedded_ui();

        if self.enable_ui {
            if has_filesystem_ui {
                // Prefer filesystem for development (hot-reload)
                info!("Drasi Server Admin UI found on filesystem, serving at /ui/");
                app = app
                    .nest_service(
                        "/ui",
                        ServeDir::new(ui_dir).append_index_html_on_directories(true),
                    )
                    .route(
                        "/",
                        get(|| async { axum::response::Redirect::temporary("/ui/") }),
                    );
            } else if has_embedded_ui {
                // Fall back to embedded assets (release binary)
                info!("Drasi Server Admin UI (embedded), serving at /ui/");
                app = app.merge(crate::ui_assets::embedded_ui_routes()).route(
                    "/",
                    get(|| async { axum::response::Redirect::temporary("/ui/") }),
                );
            } else {
                warn!(
                    "Web UI is enabled but no UI assets found. \
                     The /ui route will return 404. \
                     To build the UI, run `make build-ui` (or `make build-release`) from the \
                     repository root — `cargo build` alone does not build the UI. \
                     To suppress this warning, start the server with `--disable-ui` or set \
                     `enableUi: false` in the config file."
                );
            }
        } else {
            info!("Web UI is disabled by configuration");
        }

        let cors_layer = cors_layer(&self.cors_allowed_origins);

        if let Some(prometheus) = &self.prometheus {
            if prometheus.config.port.is_none() {
                app = app.merge(prometheus.router()?);
            }
        }
        if let Some(inspection) = &self.inspection {
            // route_layer applies management admission to both routes, including
            // their 405 responses, without wrapping the listener-wide 404 fallback.
            app = app.merge(
                api::v1::telemetry_handlers::telemetry_router(inspection.clone()).route_layer(
                    axum::middleware::from_fn_with_state(
                        registry.clone(),
                        api::v1::routes::management_admission,
                    ),
                ),
            );
        }
        let app = app.layer(cors_layer);

        let addr = format!("{}:{}", self.host, self.port);
        info!("Starting web API on {addr}");
        info!("API v1 available at http://{addr}/api/v1/");
        info!("Swagger UI available at http://{addr}/api/v1/docs/");
        if self.enable_ui && (has_filesystem_ui || has_embedded_ui) {
            info!("Drasi Server Admin UI at http://{addr}/ui/");
        }

        Ok(app)
    }
}

/// The REST API's CORS layer: the listed origins and no other, so an empty
/// list allows no cross-origin access.
fn cors_layer(origins: &[String]) -> CorsLayer {
    use tower_http::cors::{AllowOrigin, Any};
    let origins: Vec<axum::http::HeaderValue> =
        origins.iter().filter_map(|o| o.parse().ok()).collect();
    CorsLayer::new()
        .allow_origin(AllowOrigin::list(origins))
        .allow_methods(Any)
        .allow_headers(Any)
}

#[cfg(test)]
mod cors_tests {
    use super::cors_layer;
    use axum::{body::Body, http::Request, routing::get, Router};
    use tower::ServiceExt;

    /// The `Access-Control-Allow-Origin` a page on `origin` receives, for a
    /// preflight and for the request itself.
    async fn allowed(origins: &[&str], origin: &str) -> [Option<String>; 2] {
        let origins: Vec<String> = origins.iter().map(|o| o.to_string()).collect();
        let app = Router::new()
            .route("/api/v1/health", get(|| async { "ok" }))
            .layer(cors_layer(&origins));
        let mut answers = [None, None];
        for (index, method) in ["OPTIONS", "GET"].into_iter().enumerate() {
            let mut request = Request::builder()
                .method(method)
                .uri("/api/v1/health")
                .header("origin", origin);
            if method == "OPTIONS" {
                request = request.header("access-control-request-method", "GET");
            }
            let response = app
                .clone()
                .oneshot(request.body(Body::empty()).unwrap())
                .await
                .unwrap();
            answers[index] = response
                .headers()
                .get("access-control-allow-origin")
                .map(|value| value.to_str().unwrap().to_owned());
        }
        answers
    }

    #[tokio::test]
    async fn the_api_allows_no_cross_origin_access_unless_the_origin_is_listed() {
        let origin = "http://dashboard.example:3000";
        assert_eq!(allowed(&[], origin).await, [None, None]);
        assert_eq!(
            allowed(&["http://other.example"], origin).await,
            [None, None]
        );
        let listed = Some(origin.to_string());
        assert_eq!(
            allowed(&["http://other.example", origin], origin).await,
            [listed.clone(), listed]
        );
    }
}

#[cfg(test)]
#[path = "server/definition_tests.rs"]
mod definition_tests;

#[cfg(test)]
#[path = "server/component_api_tests.rs"]
mod component_api_tests;

#[cfg(test)]
#[path = "server/persistence_tests.rs"]
mod persistence_tests;
