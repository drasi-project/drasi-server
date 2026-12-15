// Copyright 2026 The Drasi Authors.
// Licensed under the Apache License, Version 2.0.

//! Test hosts: statically linked plugins and instances seeded from
//! definitions with an application source the test feeds.

use std::num::NonZeroUsize;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use drasi_host_sdk::plugins::PluginLibrary;
use drasi_lib::application::{ApplicationContext, ApplicationSource, ApplicationSourceHandle};
use drasi_lib::graph::ConstructedComponent;
use drasi_lib::DrasiLibBuilder;

use crate::plugin_registry::PluginRegistry;

/// A registry with the RocksDB store and the query, mock source, HTTP
/// source, log reaction and SSE reaction plugins.
pub(crate) fn plugins() -> PluginRegistry {
    let mut plugins = PluginRegistry::new();
    crate::plugin_registry::register_core_plugins(&mut plugins).expect("core plugins");
    for definition in [
        drasi_continuous_model_query::plugin(),
        drasi_mock::plugin(),
        drasi_source_http::plugin(),
        drasi_reaction_log::plugin(),
        drasi_reaction_sse::plugin(),
    ] {
        let library = PluginLibrary::from_definition(definition.expect("plugin definition"))
            .expect("plugin library");
        plugins
            .register_plugin(library)
            .expect("plugin registration");
    }
    plugins
}

/// A builder with the test plugins' factories and the Host SDK's resolver.
pub(crate) fn builder() -> DrasiLibBuilder {
    let plugins = plugins();
    DrasiLibBuilder::new()
        .with_component_factories(plugins.factory_registry().expect("factories"))
        .with_provider_registry(
            plugins
                .provider_registry()
                .and_then(|registry| registry.definition_registry())
                .expect("providers"),
        )
        .with_management_resources(Arc::new(
            drasi_host_sdk::management::HostManagementResources::new(
                &plugins,
                crate::instance_host::middleware_registry(),
            )
            .expect("resources"),
        ))
}

/// The handle of an application source, once DrasiLib has constructed it.
#[derive(Clone, Default)]
pub(crate) struct InputSlot(Arc<Mutex<Option<ApplicationSourceHandle>>>);

impl InputSlot {
    /// The source's handle, waiting for its construction.
    pub(crate) async fn handle(&self) -> anyhow::Result<ApplicationSourceHandle> {
        tokio::time::timeout(Duration::from_secs(10), async {
            loop {
                if let Some(handle) = self.0.lock().expect("input slot").clone() {
                    return handle;
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .map_err(|_| anyhow::anyhow!("the application source was not constructed"))
    }
}

/// Seeds `builder` with an application source `input` and a query `items`
/// that reads it without starting state.
pub(crate) fn with_input_query(
    builder: DrasiLibBuilder,
    query: &str,
) -> (DrasiLibBuilder, InputSlot) {
    let definition = format!(
        "version: 1\nsources:\n  input: {{kind: drasi.source/application}}\ncontinuousModels:\n  items:\n    kind: drasi.continuous-model/query\n    bootstrap: none\n    inputs: [input]\n    config:\n      query: {}\n",
        serde_json::to_string(query).expect("query text")
    );
    let slot = InputSlot::default();
    let constructed = slot.clone();
    let builder = builder
        .with_definition_yaml(definition)
        .with_application_component("input", move |context: ApplicationContext| {
            let (source, handle) =
                ApplicationSource::channel_for(&context, NonZeroUsize::new(64).expect("capacity"))?;
            *constructed.0.lock().expect("input slot") = Some(handle);
            Ok(ConstructedComponent::source(Box::new(source)))
        });
    (builder, slot)
}

/// Seeds `builder` with only an application source `input`; `calls`
/// counts its constructions.
pub(crate) fn with_input(
    builder: DrasiLibBuilder,
    calls: Arc<std::sync::atomic::AtomicUsize>,
) -> (DrasiLibBuilder, InputSlot) {
    let slot = InputSlot::default();
    let constructed = slot.clone();
    let builder = builder
        .with_definition_yaml("version: 1\nsources:\n  input: {kind: drasi.source/application}\n")
        .with_application_component("input", move |context: ApplicationContext| {
            calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            let (source, handle) =
                ApplicationSource::channel_for(&context, NonZeroUsize::new(64).expect("capacity"))?;
            *constructed.0.lock().expect("input slot") = Some(handle);
            Ok(ConstructedComponent::source(Box::new(source)))
        });
    (builder, slot)
}
