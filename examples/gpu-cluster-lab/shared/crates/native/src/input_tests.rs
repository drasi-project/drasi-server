use super::*;
use crate::inputs::{
    partition_records, BootstrapBoundary, DatabaseInputs, QueryBootstrapRow,
    QueryBootstrapWatermark, DATABASE_QUERY,
};
use drasi_core::evaluation::variable_value::VariableValue;
use drasi_plugin_sdk::contracts::{
    ChangeOperation, QueryChangeCodec, QueryRowKind, ResultNodeProjector, ResultOperationMetadata,
};
use serde_json::{json, Value};
use std::collections::BTreeMap;

fn boundary(epoch: Uuid, records: Option<Value>) -> BootstrapBoundary {
    BootstrapBoundary {
        epoch,
        queries: BTreeMap::from([(
            DATABASE_QUERY.into(),
            QueryBootstrapWatermark {
                sequence: 0,
                row_count: 1,
                rows: records.map(|records| {
                    vec![QueryBootstrapRow {
                        signature: 1,
                        records: records.as_array().unwrap().clone(),
                    }]
                }),
            },
        )]),
    }
}

fn aggregate(signature: u64, records: Value) -> Result<(ChangeOperation, ResultOperationMetadata)> {
    let dataset = drasi_plugin_sdk::contracts::output::identity::dataset_namespace(
        "test",
        "graph",
        &crate::test_contexts::component_id(DATABASE_QUERY)?,
        &drasi_plugin_sdk::contracts::PortId::try_new("out")?,
    )?;
    let projector = ResultNodeProjector::try_new(&dataset, None)?;
    let after = QueryChangeCodec::encode_row(
        &projector,
        signature,
        &BTreeMap::from([("records".into(), VariableValue::from(records))]),
        0,
    )?;
    let row_identity = ResultNodeProjector::signature_identity(signature)
        .to_vec()
        .into();
    Ok((
        ChangeOperation::Added {
            ordinal: signature,
            after,
        },
        ResultOperationMetadata {
            ordinal: signature,
            row_identity,
            kind: QueryRowKind::Aggregation {
                grouping_keys: vec![],
                default_before: false,
                default_after: false,
            },
        },
    ))
}

fn apply(
    inputs: &mut DatabaseInputs,
    query: &str,
    sequence: u64,
    changes: &[(ChangeOperation, ResultOperationMetadata)],
) -> Result<()> {
    let (operations, projection): (Vec<_>, Vec<_>) = changes.iter().cloned().unzip();
    inputs.update(query, sequence, &operations, &projection)
}

pub(super) fn fixture_rows(
    fixture: &fixtures::Fixture,
    epoch: Uuid,
) -> Result<BTreeMap<&'static str, Value>> {
    let configuration = serde_json::to_value(&fixture.configuration)?;
    let mut records = Vec::new();
    for (table, field) in [
        ("regional_clusters", "clusters"),
        ("placement_policies", "policies"),
        ("data_profiles", "data_profiles"),
        ("gpu_inventory", "gpus"),
        ("workload_requirements", "workloads"),
    ] {
        for value in configuration[field].as_object().unwrap().values() {
            records.push(json!({"table":table,"value":value}));
        }
    }
    for value in fixture.settings.values() {
        records.push(json!({"table":"gpu_telemetry","value":value}));
    }
    let Message::Bootstrap { plan, .. } = bootstrap(fixture, epoch)? else {
        unreachable!()
    };
    records.push(json!({"table":"gpu_placements","value":plan}));
    Ok(BTreeMap::from([(DATABASE_QUERY, Value::Array(records))]))
}

fn records(epoch: Uuid) -> Result<Value> {
    Ok(fixture_rows(&fixtures::load("baseline")?, epoch)?
        .remove(DATABASE_QUERY)
        .unwrap())
}

#[test]
fn bootstrap_requires_complete_single_query_identity_and_epoch() -> Result<()> {
    let epoch = Uuid::new_v4();
    let mut inputs = DatabaseInputs::default();
    inputs.bootstrap(boundary(epoch, None))?;
    assert!(
        inputs.take()?.is_none(),
        "undelivered sequence zero is not empty"
    );
    apply(
        &mut inputs,
        DATABASE_QUERY,
        0,
        &[aggregate(1, records(epoch)?)?],
    )?;
    assert!(inputs.take()?.is_some());
    assert!(inputs.take()?.is_none());
    inputs.unavailable();
    assert!(inputs.bootstrap(boundary(Uuid::new_v4(), None)).is_err());
    let mut invalid = boundary(epoch, None);
    invalid.queries.clear();
    assert!(invalid.validate().is_err());
    let mut invalid = boundary(epoch, None);
    invalid.queries.values_mut().next().unwrap().row_count = 2;
    assert!(invalid.validate().is_err());
    Ok(())
}

#[test]
fn bootstrap_preserves_complete_configuration_and_empty_tables() -> Result<()> {
    for empty_workloads in [false, true] {
        let mut fixture = fixtures::load("baseline")?;
        if empty_workloads {
            fixture.configuration.workloads.clear();
            fixture.assignments.clear();
        }
        let epoch = Uuid::new_v4();
        let records = fixture_rows(&fixture, epoch)?
            .remove(DATABASE_QUERY)
            .unwrap();
        let tables = partition_records(records.as_array().unwrap())?;
        let mut inputs = DatabaseInputs::default();
        inputs.bootstrap(boundary(epoch, Some(records)))?;
        let actual = inputs.take()?.context("bootstrap did not complete")?;
        assert_eq!(
            serde_json::to_value(actual.configuration)?,
            serde_json::to_value(fixture.configuration)?
        );
        assert_eq!(
            serde_json::to_value(actual.settings)?,
            serde_json::to_value(fixture.settings)?
        );
        assert_eq!(serde_json::to_value(actual.plan)?, tables["input-plan"][0]);
    }
    Ok(())
}

#[test]
fn rejects_missing_plan_duplicates_unknown_tables_and_row_bounds() -> Result<()> {
    let epoch = Uuid::new_v4();
    for mode in 0..5 {
        let mut records = records(epoch)?.as_array().unwrap().clone();
        match mode {
            0 => records.retain(|r| r["table"] != "gpu_placements"),
            1 => records.push(records[0].clone()),
            2 => records[0]["table"] = json!("unknown"),
            3 => records[0]["value"] = Value::Null,
            _ => records.extend(vec![records[0].clone(); 65]),
        }
        let mut inputs = DatabaseInputs::default();
        inputs.bootstrap(boundary(epoch, Some(json!(records))))?;
        assert!(inputs.take().is_err(), "invalid mode {mode} accepted");
    }
    Ok(())
}

#[test]
fn aggregate_identity_and_sequence_errors_are_atomic() -> Result<()> {
    let epoch = Uuid::new_v4();
    let first = aggregate(1, records(epoch)?)?;
    let mut inputs = DatabaseInputs::default();
    apply(&mut inputs, DATABASE_QUERY, 1, std::slice::from_ref(&first))?;
    apply(&mut inputs, DATABASE_QUERY, 1, std::slice::from_ref(&first))?;
    assert!(apply(&mut inputs, DATABASE_QUERY, 0, std::slice::from_ref(&first)).is_err());
    assert!(apply(&mut inputs, DATABASE_QUERY, 2, &[aggregate(2, json!([]))?]).is_err());
    assert!(apply(&mut inputs, DATABASE_QUERY, 1, &[aggregate(1, json!([]))?]).is_err());
    assert!(apply(&mut inputs, "input-plan", 2, std::slice::from_ref(&first)).is_err());
    apply(&mut inputs, DATABASE_QUERY, 2, &[first])?;
    inputs.bootstrap(boundary(epoch, None))?;
    assert!(inputs.take()?.is_some());
    Ok(())
}

#[test]
fn snapshot_watermark_never_overwrites_a_newer_complete_configuration() -> Result<()> {
    let epoch = Uuid::new_v4();
    let original = records(epoch)?;
    let mut complete = boundary(epoch, Some(original.clone()));
    complete.queries.get_mut(DATABASE_QUERY).unwrap().sequence = 4;
    let mut inputs = DatabaseInputs::default();
    inputs.bootstrap(complete.clone())?;
    inputs.take()?;
    apply(&mut inputs, DATABASE_QUERY, 3, &[aggregate(1, json!([]))?])?;
    assert!(inputs.take()?.is_none());
    apply(
        &mut inputs,
        DATABASE_QUERY,
        4,
        &[aggregate(1, original.clone())?],
    )?;
    let mut newer = original;
    for record in newer.as_array_mut().unwrap() {
        if record["table"] == "gpu_inventory" {
            record["value"]["scheduling_enabled"] = json!(false);
        }
    }
    let mut raced = DatabaseInputs::default();
    apply(&mut raced, DATABASE_QUERY, 5, &[aggregate(1, newer)?])?;
    raced.bootstrap(complete)?;
    assert!(raced
        .take()?
        .unwrap()
        .configuration
        .gpus
        .values()
        .all(|gpu| !gpu.scheduling_enabled));
    Ok(())
}

#[tokio::test]
async fn single_configuration_query_projects_every_table_and_live_settings() -> Result<()> {
    let epoch = Uuid::new_v4();
    let fixture = fixtures::load("baseline")?;
    let records = fixture_rows(&fixture, epoch)?
        .remove(DATABASE_QUERY)
        .unwrap();
    let text = graph::defined_query(DATABASE_QUERY)?["query"].clone();
    let mut query = TestQuery::new(DATABASE_QUERY, json!({"query": text})).await?;
    let mut source = crate::test_contexts::emitter(
        StreamId::try_new("database-input-test")?,
        crate::test_contexts::component_id("database-input-fixture")?,
        None,
    )?;
    let mut changes = Vec::new();
    for (index, record) in records.as_array().unwrap().iter().enumerate() {
        let mut value = record["value"].clone();
        value["__gpu_table"] = record["table"].clone();
        changes.extend(source.record(
            record["table"].as_str().unwrap(),
            &index.to_string(),
            &value,
        )?);
    }
    let outputs = source.emit(changes, None)?;
    project(&mut query, &outputs).await?;
    let snapshot = query.results().await?;
    assert_eq!(snapshot.rows.len(), 1);
    let (signature, row) = snapshot.rows.iter().next().unwrap();
    let actual: Value = row["records"].clone();
    let mut inputs = DatabaseInputs::default();
    inputs.bootstrap(boundary(epoch, Some(actual)))?;
    assert_eq!(
        serde_json::to_value(inputs.take()?.unwrap().configuration)?,
        serde_json::to_value(&fixture.configuration)?
    );
    let mut policy = processor(Kind::Configuration, Arc::new(Workers::default()))?;
    policy
        .start(&mut crate::test_contexts::sdk::start())
        .await?;
    let mut complete = boundary(epoch, None);
    complete.queries.insert(
        DATABASE_QUERY.into(),
        QueryBootstrapWatermark {
            sequence: snapshot.as_of_sequence,
            row_count: 1,
            rows: Some(vec![QueryBootstrapRow {
                signature: *signature,
                records: serde_json::from_value(row["records"].clone())?,
            }]),
        },
    );
    policy.signals.lock().unwrap().bootstrap = Some(complete);
    assert_eq!(
        payloads(&policy.on_wakeup().await?, "FleetConfiguration")?.len(),
        1
    );
    let (index, record) = records
        .as_array()
        .unwrap()
        .iter()
        .enumerate()
        .find(|(_, record)| record["table"] == "gpu_telemetry")
        .unwrap();
    let mut settings = record["value"].clone();
    settings["revision"] = json!(2);
    settings["background_compute_units"] = json!(35);
    settings["__gpu_table"] = json!("gpu_telemetry");
    let gpu = settings["gpu_id"].as_str().unwrap().to_owned();
    let change = source
        .record("gpu_telemetry", &index.to_string(), &settings)?
        .unwrap();
    let mut published = Vec::new();
    let outputs = query.send(&source.emit(vec![change], None)?).await?;
    for output in &outputs {
        published.extend(payloads(
            &policy
                .transform(InputEnvelope {
                    execution_context: Default::default(),
                    port: PortId::try_new("in")?,
                    envelope: output.envelope.clone(),
                })
                .await?,
            "FleetConfiguration",
        )?);
    }
    assert!(published
        .iter()
        .any(|row| row["settings"][&gpu]["background_compute_units"] == 35));
    policy.stop(&crate::test_contexts::sdk::stop()).await?;
    query.stop().await?;
    Ok(())
}
