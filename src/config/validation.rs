// Copyright 2026 The Drasi Authors.
// Licensed under the Apache License, Version 2.0.

//! Checking each instance's definition against the registered plugins.

use std::collections::BTreeSet;

use drasi_lib::definition::{
    check_configuration, compile, CheckContext, CompileContext, DefinitionError, DefinitionIssue,
    HostFacts, RoleSection,
};

use super::{DrasiLibInstanceConfig, DrasiServerConfig};
use crate::plugin_registry::PluginRegistry;

/// Every problem of a definition, one per line, each with its location and
/// the compatibility rule that refuses it, if any.
pub fn describe(error: &DefinitionError) -> String {
    match error.issues.as_slice() {
        [issue] => format!("invalid graph definition: {}", line(issue)),
        issues => std::iter::once(format!(
            "invalid graph definition ({} problems):",
            issues.len()
        ))
        .chain(issues.iter().map(|issue| format!("  - {}", line(issue))))
        .collect::<Vec<_>>()
        .join("\n"),
    }
}

/// One problem: DrasiLib's message names its rule in brackets; a rule the
/// message does not name is added.
fn line(issue: &DefinitionIssue) -> String {
    match &issue.rule {
        Some(rule) if !issue.message.contains(&format!("[{rule}]")) => {
            format!("{issue} [{rule}]")
        }
        _ => issue.to_string(),
    }
}

/// What the Server contributes to the environment of the instance
/// `instance` describes (5.5), as a start of it would: its configuration
/// store's claims, its temporary directory and whether its components get
/// predictable IDs. The Server runs no child instances and supplies no
/// application objects to a configured instance.
pub fn host_facts(instance: &DrasiLibInstanceConfig) -> HostFacts {
    let mut host =
        HostFacts::new().with_predictable_component_ids(instance.predictable_component_ids);
    if let Some(store) = &instance.configuration_store {
        host = host.with_configuration_store(store.capabilities());
    }
    if let Some(directory) = &instance.temporary_directory {
        host = host.with_temporary_directory(directory);
    }
    host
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
    /// The problems of a definition that does not compile, each at its
    /// location and with the compatibility rule that refuses it, if any.
    pub issues: Vec<DefinitionIssue>,
}

/// Compiles every instance's definition with the registered plugins and the
/// instance's parameter values, and matches it (check point 1, 5.5) with
/// the host facts a start of it would have ([`host_facts`]), as a start
/// seeds it: every requirement in all three dimensions, and each
/// component's own rules through its plugin's declaration. Nothing is
/// built. An instance without a definition has nothing to check.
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
        issues: Vec::new(),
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
        let host = host_facts(instance);
        let owners = BTreeSet::from([crate::live_view::LIVE_VIEW_OWNER.to_string()]);
        let context = CompileContext::new(&factories, &id)
            .with_provider_registry(&providers)
            .with_parameters(&instance.parameters)
            .with_host_facts(&host)
            .with_host_owners(&owners);
        let desired = compile(definition, &context)?;
        check_configuration(&desired, &CheckContext::new(&factories, &providers, &host))?;
        Ok(())
    })();
    if let Err(error) = result {
        match error.downcast::<DefinitionError>() {
            Ok(refused) => {
                report.error = Some(describe(&refused));
                report.issues = refused.issues;
            }
            Err(error) => report.error = Some(format!("{error:#}")),
        }
    }
    report
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The report of `definition` in an instance with `settings`, the
    /// instance's Server settings besides its definition.
    fn check(settings: serde_json::Value, definition: &str) -> DefinitionReport {
        let mut instance = settings;
        instance["definition"] = serde_yaml::from_str(definition).expect("definition");
        let config: DrasiServerConfig = serde_json::from_value(serde_json::json!({
            "instances": [instance],
        }))
        .expect("configuration");
        check_definitions(&config, &crate::test_support::plugins())
            .pop()
            .expect("one report")
    }

    const PERSISTENT_QUERY: &str = r#"
version: 1
stateStores:
  main: {kind: drasi.state-store/rocksdb, config: {path: ./data}}
sources:
  ticks: {kind: drasi.source/mock, config: {dataType: {type: counter}}}
continuousModels:
  kept:
    kind: drasi.continuous-model/query
    stateStore: main
    inputs: [{from: ticks, pipe: {kind: qos, stateStore: main, capacity: 64}}]
    config: {query: 'MATCH (c:Counter) RETURN c.value AS value'}
"#;

    const TEMPORARY_STORE: &str = r#"
version: 1
stateStores:
  scratch: {kind: drasi.state-store/rocksdb, temporary: true}
sources:
  ticks: {kind: drasi.source/mock, config: {dataType: {type: counter}}}
continuousModels:
  counted:
    kind: drasi.continuous-model/query
    stateStore: scratch
    inputs: [ticks]
    config: {query: 'MATCH (c:Counter) RETURN count(c) AS count'}
"#;

    /// `validate` matches each definition with the facts a start of the
    /// instance would have: a requirement the Server's settings answer is
    /// met with the setting and refused without it, at its field and
    /// naming its rule.
    #[test]
    fn definitions_are_matched_with_the_host_facts_of_their_instance() {
        let store = serde_json::json!({
            "configurationStore": {"kind": "redb", "path": "./c.redb", "keyFile": "./c.key"},
        });
        let predictable = serde_json::json!({"predictableComponentIds": true});
        let unpredictable = serde_json::json!({"predictableComponentIds": false});
        let directory = serde_json::json!({"temporaryDirectory": "./scratch"});
        let none = serde_json::json!({});
        let cases = [
            (
                none.clone(),
                PERSISTENT_QUERY,
                Some(("continuousModels.kept.stateStore", "M1.i")),
            ),
            (
                unpredictable,
                PERSISTENT_QUERY,
                Some(("continuousModels.kept.stateStore", "M1.i")),
            ),
            (store, PERSISTENT_QUERY, None),
            (predictable, PERSISTENT_QUERY, None),
            (
                none,
                TEMPORARY_STORE,
                Some(("stateStores.scratch.temporary", "M1.m")),
            ),
            (directory, TEMPORARY_STORE, None),
        ];
        for (settings, definition, refused) in cases {
            let report = check(settings.clone(), definition);
            match refused {
                Some((location, rule)) => {
                    let issues: Vec<_> = report
                        .issues
                        .iter()
                        .map(|issue| (issue.location.as_str(), issue.rule.as_deref()))
                        .collect();
                    assert_eq!(issues, [(location, Some(rule))], "{settings}");
                    let error = report.error.unwrap_or_default();
                    assert!(error.contains(location), "{settings}: {error}");
                }
                None => {
                    assert_eq!(report.error, None, "{settings}");
                    assert!(report.issues.is_empty(), "{settings}");
                }
            }
        }
    }

    /// The description names each problem's rule: as DrasiLib's message
    /// names it, or added when the message does not.
    #[test]
    fn a_description_names_each_rule_once() {
        let error = DefinitionError {
            issues: vec![
                DefinitionIssue::new(
                    "continuousModels.q.stateStore",
                    "`q` keeps data [M1.i]; ...",
                ),
                DefinitionIssue {
                    location: "reactions.r.inputs[0].from".into(),
                    message: "`r` cannot read `q`".into(),
                    rule: Some("R3".into()),
                },
                DefinitionIssue::new("sources.s.kind", "unknown kind"),
            ],
        };
        assert_eq!(
            describe(&error),
            "invalid graph definition (3 problems):\n  \
             - continuousModels.q.stateStore: `q` keeps data [M1.i]; ...\n  \
             - reactions.r.inputs[0].from: `r` cannot read `q` [R3]\n  \
             - sources.s.kind: unknown kind"
        );
    }

    /// The Server's own components are named `drasi-server.*`; a definition
    /// may not use that prefix, in `validate` as at a start.
    #[test]
    fn the_servers_own_names_are_refused() {
        let report = check(
            serde_json::json!({}),
            "version: 1\nsources:\n  drasi-server.mine: {kind: drasi.source/mock, config: {dataType: {type: counter}}}\n",
        );
        let error = report.error.unwrap_or_default();
        assert!(
            error.contains("sources.drasi-server.mine") && error.contains("reserved"),
            "{error}"
        );
    }
}
