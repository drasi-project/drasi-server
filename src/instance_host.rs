// Copyright 2026 The Drasi Authors.
// Licensed under the Apache License, Version 2.0.

//! Builds each DrasiLib instance the Server hosts from its graph definition.
//!
//! The Server gives every instance the host objects of its run: the
//! registered component and provider factories, the Host SDK's resource
//! resolver, the parameter values, the temporary directory and, when
//! configured, the durable configuration store. Everything else is in the
//! definition, which DrasiLib compiles and stores; the Server keeps no copy.
//! The Server's own secret store, which holds the live-view token of this
//! run, is supplied to every instance's resolver (`crate::live_view`).

use std::sync::Arc;

use anyhow::{Context, Result};
use drasi_host_sdk::management::HostManagementResources;
use drasi_lib::{DrasiLib, DrasiLibBuilder};
use tokio::sync::RwLock;

use crate::config::{DefinitionSource, DrasiLibInstanceConfig};
use crate::managed_configuration::ConfigurationStores;
use crate::plugin_registry::PluginRegistry;

/// The middleware types the Host SDK's resolver offers transformers.
pub fn middleware_registry() -> Arc<drasi_core::middleware::MiddlewareTypeRegistry> {
    let mut registry = drasi_core::middleware::MiddlewareTypeRegistry::new();
    for factory in drasi_middleware::source_middleware_factories() {
        registry.register(factory);
    }
    Arc::new(registry)
}

/// The host objects every instance is built with.
#[derive(Clone)]
pub struct InstanceHost {
    plugins: Arc<RwLock<PluginRegistry>>,
    stores: ConfigurationStores,
    /// The token of the live-view reactions, new at every start.
    live_view_token: Arc<str>,
}

impl InstanceHost {
    pub fn new(plugins: Arc<RwLock<PluginRegistry>>, stores: ConfigurationStores) -> Self {
        Self::with_live_view_token(plugins, stores, crate::live_view::new_token())
    }

    /// A host whose live-view reactions require `token`, which the program
    /// already gave the instances it built.
    pub fn with_live_view_token(
        plugins: Arc<RwLock<PluginRegistry>>,
        stores: ConfigurationStores,
        live_view_token: Arc<str>,
    ) -> Self {
        Self {
            plugins,
            stores,
            live_view_token,
        }
    }

    /// The token the live-view reactions of this run require; the Server's
    /// relay presents it.
    pub fn live_view_token(&self) -> Arc<str> {
        self.live_view_token.clone()
    }

    pub fn plugins(&self) -> &Arc<RwLock<PluginRegistry>> {
        &self.plugins
    }

    /// A builder for the instance `config` describes: its definition, the
    /// registered factories, the parameter values of this run, its temporary
    /// directory and its configuration store.
    pub async fn builder(&self, config: &DrasiLibInstanceConfig) -> Result<DrasiLibBuilder> {
        let source = config.definition_source()?;
        let (factories, providers, resources) = {
            let plugins = self.plugins.read().await;
            (
                plugins.factory_registry()?,
                plugins.provider_registry()?.definition_registry()?,
                crate::live_view::with_live_view_secrets(
                    HostManagementResources::new(&plugins, middleware_registry())?,
                    &self.live_view_token,
                )?,
            )
        };
        let mut builder = DrasiLib::builder()
            .with_component_factories(factories)
            .with_provider_registry(providers)
            .with_management_resources(Arc::new(resources))
            .with_parameters(config.parameters.clone())
            .with_host_owner(crate::live_view::LIVE_VIEW_OWNER);
        if let Some(directory) = &config.temporary_directory {
            builder = builder.with_temporary_directory(directory);
        }
        let named = source
            .definition()
            .and_then(|definition| definition.instance.as_ref())
            .is_some_and(|instance| instance.id.is_some());
        if let Some(store) = &config.configuration_store {
            if !named {
                if let Some(id) = self.stores.stored_instance_id(store).await? {
                    builder = builder.with_id(id);
                }
            }
            builder = builder.with_configuration_store(self.stores.open(store).await?);
        }
        Ok(match source {
            DefinitionSource::None => builder,
            DefinitionSource::Inline(definition) => builder.with_definition(*definition),
            DefinitionSource::File(path, _) => builder.with_definition_file(path),
        })
    }

    /// Builds the instance `config` describes, with `bind` applying the
    /// Server's telemetry to the builder.
    pub async fn build(
        &self,
        config: &DrasiLibInstanceConfig,
        bind: impl FnOnce(DrasiLibBuilder) -> Result<DrasiLibBuilder>,
    ) -> Result<DrasiLib> {
        let builder = bind(self.builder(config).await?)?;
        builder
            .build()
            .await
            .context("Failed to create the DrasiLib instance")
    }
}
