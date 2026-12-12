// Copyright 2026 The Drasi Authors.
// Licensed under the Apache License, Version 2.0.

//! Checking each instance's definition against the registered plugins.

use drasi_lib::definition::{
    check_configuration, compile, CheckContext, CompileContext, DefinitionError, HostFacts,
    RoleSection,
};

use super::{DrasiLibInstanceConfig, DrasiServerConfig};
use crate::plugin_registry::PluginRegistry;

/// Every problem of a definition, one per line, each with its location.
pub fn describe(error: &DefinitionError) -> String {
    match error.issues.as_slice() {
        [issue] => format!("invalid graph definition: {issue}"),
        issues => std::iter::once(format!(
            "invalid graph definition ({} problems):",
            issues.len()
        ))
        .chain(issues.iter().map(|issue| format!("  - {issue}")))
        .collect::<Vec<_>>()
        .join("\n"),
    }
}

/// The outcome of compiling one instance's definition.
#[derive(Debug)]
pub struct DefinitionReport {
    /// The instance's position in `instances`.
    pub index: usize,
    /// The instance ID the definition names, if any.
    pub instance_id: Option<String>,
    /// The number of components the definition declares.
    pub components: usize,
    /// Why the definition does not compile, when it does not.
    pub error: Option<String>,
}

/// Compiles every instance's definition with the registered plugins, the
/// instance's parameter values and its temporary directory, as a start
/// would, and checks each component by its plugin's own rules, without
/// building the instance. An instance without a definition
/// has nothing to check.
pub fn check_definitions(
    config: &DrasiServerConfig,
    plugins: &PluginRegistry,
) -> Vec<DefinitionReport> {
    config
        .instances
        .iter()
        .enumerate()
        .map(|(index, instance)| check(index, instance, plugins))
        .collect()
}

fn check(
    index: usize,
    instance: &DrasiLibInstanceConfig,
    plugins: &PluginRegistry,
) -> DefinitionReport {
    let mut report = DefinitionReport {
        index,
        instance_id: None,
        components: 0,
        error: None,
    };
    let result = (|| -> anyhow::Result<()> {
        let source = instance.definition_source()?;
        let Some(definition) = source.definition() else {
            return Ok(());
        };
        report.instance_id = definition.instance.as_ref().and_then(|i| i.id.clone());
        report.components = RoleSection::ALL
            .into_iter()
            .map(|section| definition.section(section).len())
            .sum();
        let factories = plugins.factory_registry()?;
        let providers = plugins.provider_registry()?.definition_registry()?;
        let id = report
            .instance_id
            .clone()
            .unwrap_or_else(|| "drasi-lib".into());
        let mut host = HostFacts::new();
        if instance.configuration_store.is_some() {
            host = host
                .with_configuration_store(drasi_lib::management::persistent_configuration_claims());
        }
        if let Some(directory) = &instance.temporary_directory {
            host = host.with_temporary_directory(directory);
        }
        let context = CompileContext::new(&factories, &id)
            .with_provider_registry(&providers)
            .with_parameters(&instance.parameters)
            .with_host_facts(&host);
        let desired =
            compile(definition, &context).map_err(|error| anyhow::anyhow!(describe(&error)))?;
        check_configuration(&desired, &CheckContext::new(&factories, &providers, &host))
            .map_err(|error| anyhow::anyhow!(describe(&error)))?;
        Ok(())
    })();
    report.error = result.err().map(|error| format!("{error:#}"));
    report
}
