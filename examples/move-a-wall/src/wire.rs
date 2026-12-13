use anyhow::{Context, Result};
use drasi_plugin_sdk::contracts::*;
use drasi_plugin_sdk::types::models::{
    Element, ElementMetadata, ElementPropertyMap, ElementReference, SourceChange,
};
use drasi_plugin_sdk::wire::Scope;
use serde_json::Value;
use std::{
    collections::BTreeMap,
    sync::{Arc, OnceLock},
};

/// One published node: its labels and complete plain properties.
#[derive(Clone, Debug, PartialEq)]
pub struct Record {
    pub labels: Vec<&'static str>,
    pub properties: Value,
}

/// The source's complete current view, keyed by element ID.
pub type Records = BTreeMap<String, Record>;

pub fn metadata(
    stream: &str,
    element_id: &str,
    labels: &[&'static str],
    effective_from: u64,
) -> ElementMetadata {
    ElementMetadata {
        reference: ElementReference::new(stream, element_id),
        labels: labels.iter().map(|label| Arc::from(*label)).collect(),
        effective_from,
    }
}

pub fn diff(stream: &str, before: &Records, after: &Records, revision: u64) -> Vec<SourceChange> {
    let mut changes = Vec::new();
    for (id, record) in before.iter().filter(|(id, _)| !after.contains_key(*id)) {
        changes.push(SourceChange::Delete {
            metadata: metadata(stream, id, &record.labels, revision),
        });
    }
    for (id, record) in after {
        if before.get(id) == Some(record) {
            continue;
        }
        let element = Element::Node {
            metadata: metadata(stream, id, &record.labels, revision),
            properties: ElementPropertyMap::from(record.properties.clone()),
        };
        changes.push(if before.contains_key(id) {
            SourceChange::Replace { element }
        } else {
            SourceChange::Insert { element }
        });
    }
    changes
}

pub struct Emitter {
    stream: StreamId,
    component: ComponentId,
    scope: (String, String),
    /// The incarnation the host's graph assigns the output at its first start.
    incarnation: Arc<OnceLock<u64>>,
    identity: Option<GraphProducerIdentity>,
    sequence: u64,
    records: Records,
}
impl Emitter {
    pub fn new(
        stream: StreamId,
        component: ComponentId,
        scope: Option<&Scope>,
        incarnation: Arc<OnceLock<u64>>,
    ) -> Self {
        Self {
            stream,
            component,
            scope: (
                scope
                    .map_or("volatile", |scope| scope.instance_id.as_str())
                    .into(),
                scope
                    .map_or("volatile", |scope| scope.graph_id.as_str())
                    .into(),
            ),
            incarnation,
            identity: None,
            sequence: 0,
            records: Records::new(),
        }
    }

    /// The output's identity, numbered from the incarnation of its first start.
    fn identity(&mut self) -> Result<&GraphProducerIdentity> {
        if self.identity.is_none() {
            let incarnation = *self
                .incarnation
                .get()
                .context("the scene source has not started: its output has no incarnation")?;
            self.identity = Some(GraphProducerIdentity::volatile(
                self.scope.0.clone(),
                self.scope.1.clone(),
                self.component.clone(),
                self.stream.clone(),
                incarnation,
            )?);
        }
        self.identity.as_ref().context("output identity")
    }
    pub fn replace(&mut self, records: Records) -> Result<Vec<OutputEnvelope>> {
        let next = self
            .sequence
            .checked_add(1)
            .context("output sequence exhausted")?;
        let now = chrono::Utc::now();
        let effective_from = u64::try_from(now.timestamp_millis())?;
        let changes = diff(
            self.stream.as_str(),
            &self.records,
            &records,
            effective_from,
        );
        if changes.is_empty() {
            return Ok(vec![]);
        }
        let mut envelope =
            GraphChangeCodec::encode_changes(&changes, self.stream.clone(), next, Some(now))?;
        GraphProducerProgress::annotate(&mut envelope, self.identity()?, next)?;
        self.records = records;
        self.sequence = next;
        Ok(vec![OutputEnvelope {
            execution_context: Default::default(),
            port: PortId::try_new("out")?,
            envelope,
        }])
    }
}

pub fn port(name: &str, direction: PortDirection) -> Result<PortDescriptor> {
    Ok(PortDescriptor::new(
        PortId::try_new(name)?,
        direction,
        GraphChangeCodec::schema().descriptor().clone(),
        PipeRequirements::default(),
    ))
}

#[cfg(test)]
mod replacement_tests {
    use super::*;

    #[test]
    fn complete_views_replace_fields_instead_of_leaving_omitted_properties() {
        let record = |properties| Record {
            labels: vec!["Room"],
            properties,
        };
        let key = "Room/one".to_string();
        let before = Records::from([(
            key.clone(),
            record(serde_json::json!({"kept":1,"removed":2})),
        )]);
        let after = Records::from([(key, record(serde_json::json!({"kept":1})))]);
        let changes = diff("rooms/out", &before, &after, 2);
        let [SourceChange::Replace { element }] = changes.as_slice() else {
            panic!("a changed complete view must produce one full replacement");
        };
        assert!(element.properties().get("removed").is_none());
        assert_eq!(element.effective_from(), 2);
    }
}
