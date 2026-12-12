//! The runtime's own application reaction over the queries it reads. Query
//! results leave the graph only through reactions; this one holds the
//! current rows of each of its inputs, with the output sequence they
//! reflect, as the starting state of a snapshot input and the changes after
//! it.

use anyhow::{Context, Result};
use drasi_lib::application::{
    snapshot_input, ApplicationConstructor, ApplicationContext, ApplicationReaction,
};
use drasi_lib::graph::{ConstructedComponent, GraphChangeCodec, InputEnvelope, QueryChangeCodec};
use drasi_plugin_sdk::types::models::SourceChange;
use serde_json::Value;
use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex},
};

/// The rows of one query, by element ID, and the output sequence they reflect.
#[derive(Clone, Debug, Default)]
pub struct Rows {
    pub sequence: u64,
    pub rows: BTreeMap<String, Value>,
}

impl Rows {
    pub fn values(&self) -> Vec<Value> {
        self.rows.values().cloned().collect()
    }

    /// Each row with its evaluator signature: a query result's element ID is
    /// the signature's big-endian bytes in hexadecimal.
    pub fn signed(&self) -> Result<Vec<(u64, Value)>> {
        self.rows
            .iter()
            .map(|(id, row)| {
                Ok((
                    u64::from_str_radix(id, 16)
                        .with_context(|| format!("query result {id} has no row signature"))?,
                    row.clone(),
                ))
            })
            .collect()
    }
}

/// The current rows of the reaction's inputs, by input stream.
#[derive(Clone, Default)]
pub struct Results(Arc<Mutex<BTreeMap<String, Rows>>>);

impl Results {
    /// The constructor of the reaction, whose input is a snapshot input.
    pub fn constructor(&self) -> impl ApplicationConstructor {
        let results = self.clone();
        snapshot_input(move |context: ApplicationContext| {
            let results = results.clone();
            let reaction = ApplicationReaction::callback_for(&context, move |input| {
                let results = results.clone();
                async move { results.apply(input) }
            })?;
            Ok(ConstructedComponent::reaction(Box::new(reaction)))
        })
    }

    /// The rows of the query named `query`.
    pub fn rows(&self, query: &str) -> Result<Rows> {
        let stream = format!("{}/out", gpu_contracts::component_id(query));
        Ok(self
            .0
            .lock()
            .map_err(|_| anyhow::anyhow!("query results lock poisoned"))?
            .get(&stream)
            .cloned()
            .unwrap_or_default())
    }

    /// Applies a starting state (on the snapshot port) or a change.
    fn apply(&self, input: InputEnvelope) -> Result<()> {
        let stream = input.envelope.system().stream().to_string();
        let sequence = QueryChangeCodec::query_sequence(&input.envelope)
            .unwrap_or_else(|_| input.envelope.system().sequence());
        let changes = GraphChangeCodec::decode_changes(&input.envelope)?;
        let mut all = self
            .0
            .lock()
            .map_err(|_| anyhow::anyhow!("query results lock poisoned"))?;
        let held = all.entry(stream).or_default();
        if input.port.as_str() != "in" {
            held.rows.clear();
        }
        for change in changes {
            match change {
                SourceChange::Insert { element } | SourceChange::Replace { element } => {
                    held.rows.insert(
                        element.metadata().reference.element_id.to_string(),
                        Value::Object(element.properties().into()),
                    );
                }
                SourceChange::Update {
                    element,
                    removed_properties,
                } => {
                    let id = element.metadata().reference.element_id.to_string();
                    let mut row = held
                        .rows
                        .get(&id)
                        .and_then(Value::as_object)
                        .cloned()
                        .unwrap_or_default();
                    row.retain(|name, _| !removed_properties.contains(name));
                    if let Value::Object(changed) = Value::Object(element.properties().into()) {
                        row.extend(changed);
                    }
                    held.rows.insert(id, Value::Object(row));
                }
                SourceChange::Delete { metadata } => {
                    held.rows.remove(metadata.reference.element_id.as_ref());
                }
                SourceChange::Future { .. } => {}
            }
        }
        held.sequence = held.sequence.max(sequence);
        Ok(())
    }
}
