//! Opt-in diagnostics: the envelope recorder and its predicate queries
//! (`GPU_LAB_DIAGNOSTICS=1`) and the query log (`GPU_LAB_LOG_QUERIES`). Both
//! are application reactions the runtime adds to the instance's definition
//! and supplies.

use anyhow::{ensure, Context, Result};
use drasi_lib::application::{ApplicationContext, ApplicationReaction};
use drasi_lib::graph::{ConstructedComponent, InputEnvelope, QueryChangeCodec};
use drasi_lib::DrasiLibBuilder;
use drasi_plugin_sdk::contracts::{EnvelopeCodec, GraphChangeCodec};
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, BTreeSet},
    num::NonZeroUsize,
    path::PathBuf,
    sync::Arc,
};
use tokio::{fs, io::AsyncWriteExt, sync::Mutex};

/// The envelope recorder.
pub const RECORDER: &str = "diagnostic-envelopes";
/// The query log.
pub const QUERY_LOG: &str = "gpu-query-log";
pub const DIRECTORY: &str = "/tmp/gpu-lab-trace";
pub const QUERIES: [&str; 3] = [
    "diagnostic-contexts",
    "diagnostic-workload-predicates",
    "diagnostic-placement-predicates",
];
/// The lab's components whose graph changes the recorder keeps.
const PRODUCERS: [&str; 7] = [
    "configuration",
    "simulator",
    "placement",
    "runtime-status",
    "policy",
    "solver",
    "capacity-check",
];
const MAX_BYTES: u64 = 256 * 1024 * 1024;

/// The names of the queries of the lab's definition.
fn query_inventory() -> Result<BTreeSet<String>> {
    let definition: Value = serde_yaml::from_str(super::DEFINITION)?;
    Ok(definition["continuousModels"]
        .as_object()
        .context("the lab's definition has no continuous models")?
        .iter()
        .filter(|(_, entry)| entry["kind"] == "drasi.query/indexed")
        .map(|(name, _)| name.clone())
        .collect())
}

fn log_queries(value: Option<&str>) -> Result<Vec<String>> {
    let Some(value) = value else {
        return Ok(Vec::new());
    };
    let all = query_inventory()?;
    let queries = if value == "*" {
        all.iter().cloned().collect::<Vec<_>>()
    } else {
        value
            .split(',')
            .map(|query| query.trim().to_owned())
            .collect()
    };
    let mut seen = BTreeSet::new();
    for query in &queries {
        ensure!(
            all.contains(query),
            "unknown GPU_LAB_LOG_QUERIES query: {query:?}"
        );
        ensure!(
            seen.insert(query.clone()),
            "duplicate GPU_LAB_LOG_QUERIES query: {query}"
        );
    }
    Ok(queries)
}

pub fn configured_log_queries() -> Result<Vec<String>> {
    let value = match std::env::var("GPU_LAB_LOG_QUERIES") {
        Ok(value) => Some(value),
        Err(std::env::VarError::NotPresent) => None,
        Err(error) => return Err(error).context("invalid GPU_LAB_LOG_QUERIES"),
    };
    log_queries(value.as_deref())
}

pub fn enabled() -> Result<bool> {
    match std::env::var("GPU_LAB_DIAGNOSTICS") {
        Err(std::env::VarError::NotPresent) => Ok(false),
        Ok(value) if value == "0" => Ok(false),
        Ok(value) if value == "1" => Ok(true),
        _ => anyhow::bail!("GPU_LAB_DIAGNOSTICS must be 0 or 1"),
    }
}

/// The diagnostic predicate queries, over the lab's UI query texts.
fn definitions(definition: &Value) -> Result<Vec<(&'static str, String)>> {
    let text = |name: &str| {
        definition["continuousModels"][name]["config"]["query"]
            .as_str()
            .with_context(|| format!("{name} has no query text"))
            .map(str::to_owned)
    };
    let flags = "epoch_current, inputs_current, plan_applied, workload_matches, policy_current, report_current, assignment_matches";
    let workloads = text("ui-workloads")?
        .split_once("WITH w, a, r, e, epoch_current")
        .map(|(prefix, _)| prefix.to_owned())
        .context("workload predicate prefix missing")?
        .replace("WITH w, a, r, e,\n", "WITH w, a, p, c, r, e, s,\n");
    let placements = text("ui-placements")?
        .split_once("WITH p, a, c, r, e, epoch_current")
        .map(|(prefix, _)| prefix.to_owned())
        .context("placement predicate prefix missing")?
        .replace("WITH p, a, c, r, e,\n", "WITH p, a, c, r, e, s,\n");
    let operands = "toString(p.plan_version) AS saved_version, size(p.assignments) AS saved_count,
        a.application.applied_plan_version AS application_version, e.applied_plan_version AS execution_version,
        s.applied_plan_version AS sample_version, s.report_time_ms AS sample_time, e.acknowledged_at_ms AS acknowledged_time,
        a.observation_epoch AS applied_epoch, r.observation_epoch AS readiness_epoch, c.observation_epoch AS context_epoch,
        c.current AS scheduling_current,
        a.config_fingerprint AS applied_config, c.config_fingerprint AS context_config,
        r.scheduling_signature AS readiness_scheduling, c.scheduling_signature AS context_scheduling,
        r.policy_signature AS readiness_policy, c.policy_signature AS context_policy";
    Ok(vec![
        (QUERIES[0], "MATCH (a:AppliedPlan) OPTIONAL MATCH (c:SchedulingContext) OPTIONAL MATCH (r:DemoReadiness)
          RETURN a.source_ready AS source_ready, r.inputs_ready AS inputs_ready, c.current AS context_current,
          a.observation_epoch AS applied_epoch, c.observation_epoch AS context_epoch, r.observation_epoch AS readiness_epoch,
          a.config_fingerprint AS applied_config, c.config_fingerprint AS context_config,
          c.required_replicas AS required_replicas, a.application AS application,
          c.scheduling_signature AS context_scheduling, r.scheduling_signature AS readiness_scheduling,
          c.policy_signature AS context_policy, r.policy_signature AS readiness_policy".into()),
        (QUERIES[1], format!("{workloads} RETURN w.workload_id AS workload_id, e.id AS execution_id,
          a IS NOT NULL AS applied_present, r IS NOT NULL AS readiness_present,
          a.source_ready AS source_ready, r.inputs_ready AS inputs_ready, {flags}, {operands}")),
        (QUERIES[2], format!("{placements} RETURN e.id AS execution_id,
          a IS NOT NULL AS applied_present, c IS NOT NULL AS context_present, r IS NOT NULL AS readiness_present,
          a.source_ready AS source_ready, c.current AS context_current, r.inputs_ready AS inputs_ready, {flags}, {operands}")),
    ])
}

/// Adds the enabled diagnostics to the lab's definition.
pub fn extend(definition: &mut Value) -> Result<()> {
    if enabled()? {
        let joins = definition["continuousModels"]["ui-workloads"]["config"]["joins"].clone();
        for (name, query) in definitions(definition)? {
            let mut config = json!({"query": query, "outboxCapacity": 128});
            if name != QUERIES[0] {
                config["joins"] = joins.clone();
            }
            definition["continuousModels"][name] = json!({
                "kind": "drasi.query/indexed",
                "inputs": PRODUCERS,
                "config": config,
            });
        }
        let inputs: Vec<String> = PRODUCERS
            .iter()
            .map(|producer| (*producer).to_owned())
            .chain(query_inventory()?)
            .chain(QUERIES.iter().map(|query| (*query).to_owned()))
            .collect();
        definition["reactions"][RECORDER] =
            json!({"kind": "application", "completion": "handled", "inputs": inputs});
    }
    let logged = configured_log_queries()?;
    if !logged.is_empty() {
        definition["reactions"][QUERY_LOG] =
            json!({"kind": "application", "completion": "handled", "inputs": logged});
    }
    Ok(())
}

/// Supplies the constructors of the enabled diagnostics.
pub fn supply(mut builder: DrasiLibBuilder) -> Result<DrasiLibBuilder> {
    if enabled()? {
        builder = builder.with_application_component(RECORDER, |context: ApplicationContext| {
            let recorder = Arc::new(Mutex::new(Recorder::new()?));
            let reaction = ApplicationReaction::callback_for(&context, move |input| {
                let recorder = recorder.clone();
                async move { recorder.lock().await.handle(input).await }
            })?;
            Ok(ConstructedComponent::reaction(Box::new(reaction)))
        });
    }
    if !configured_log_queries()?.is_empty() {
        builder = builder.with_application_component(QUERY_LOG, |context: ApplicationContext| {
            let reaction = ApplicationReaction::callback_for(&context, |input: InputEnvelope| async move {
                let result = QueryChangeCodec::to_query_result(&input.envelope)?;
                tracing::info!(query=%result.query_id, result=%serde_json::to_string(&result)?, "GPU query result");
                Ok(())
            })?;
            Ok(ConstructedComponent::reaction(Box::new(reaction)))
        });
    }
    Ok(builder)
}

/// Writes every envelope it receives, as one JSON line, to a new file in
/// [`DIRECTORY`] for each construction.
pub struct Recorder {
    codec: EnvelopeCodec,
    directory: PathBuf,
    path: PathBuf,
    file: Option<fs::File>,
    bytes: u64,
    sequences: BTreeMap<String, u64>,
}
impl Recorder {
    pub fn new() -> Result<Self> {
        Self::in_directory(PathBuf::from(DIRECTORY))
    }
    fn in_directory(directory: PathBuf) -> Result<Self> {
        let mut codec = EnvelopeCodec::new(NonZeroUsize::new(8 * 1024 * 1024).context("bound")?);
        codec.register_schema(GraphChangeCodec::schema())?;
        Ok(Self {
            codec,
            path: directory.join(format!("{}.ndjson", uuid::Uuid::new_v4())),
            directory,
            file: None,
            bytes: 0,
            sequences: BTreeMap::new(),
        })
    }

    /// Opens a new trace file, refusing when the directory holds too much.
    async fn open(&mut self) -> Result<()> {
        fs::create_dir_all(&self.directory).await?;
        let mut files = fs::read_dir(&self.directory).await?;
        let mut count = 0;
        self.bytes = 0;
        while let Some(entry) = files.next_entry().await? {
            let metadata = entry.metadata().await?;
            ensure!(metadata.is_file(), "unexpected diagnostic directory entry");
            self.bytes = self
                .bytes
                .checked_add(metadata.len())
                .context("trace size overflow")?;
            count += 1;
        }
        ensure!(
            count < 32 && self.bytes < MAX_BYTES,
            "diagnostic storage limit reached"
        );
        self.file = Some(
            fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&self.path)
                .await?,
        );
        Ok(())
    }

    async fn handle(&mut self, input: InputEnvelope) -> Result<()> {
        if self.file.is_none() {
            self.open().await?;
        }
        let stream = input.envelope.system().stream().as_str().to_owned();
        let sequence = input.envelope.system().sequence();
        ensure!(
            self.sequences
                .get(&stream)
                .is_none_or(|previous| sequence > *previous),
            "diagnostic stream did not advance"
        );
        let frame: Value = serde_json::from_slice(&self.codec.encode(&input.envelope)?)?;
        // Traces tell query outputs from the lab's graph changes as `query`
        // and `graph`, as the inspection tools read them.
        let port = if QueryChangeCodec::is_query_output(&input.envelope) {
            "query"
        } else {
            "graph"
        };
        let mut line = serde_json::to_vec(&json!({
            "observed_at_ms": chrono::Utc::now().timestamp_millis(),
            "port": port, "frame": frame,
        }))?;
        line.push(b'\n');
        let bytes = self
            .bytes
            .checked_add(line.len() as u64)
            .context("trace size overflow")?;
        ensure!(bytes <= MAX_BYTES, "diagnostic storage limit reached");
        let file = self
            .file
            .as_mut()
            .context("diagnostic recorder is closed")?;
        file.write_all(&line).await?;
        file.flush().await?;
        self.bytes = bytes;
        self.sequences.insert(stream, sequence);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use drasi_plugin_sdk::contracts::{PortId, StreamId};
    use drasi_plugin_sdk::types::models::{ElementMetadata, ElementReference, SourceChange};

    #[test]
    fn query_logging_is_opt_in_and_uses_the_real_query_inventory() -> Result<()> {
        assert!(log_queries(None)?.is_empty());
        assert_eq!(log_queries(Some("*"))?.len(), 19);
        assert_eq!(
            log_queries(Some("input-configuration, ui-gpus"))?,
            ["input-configuration", "ui-gpus"]
        );
        for invalid in [
            "",
            "missing",
            "input-settings",
            "ui-gpus,",
            "ui-gpus,ui-gpus",
            "*,ui-gpus",
        ] {
            assert!(log_queries(Some(invalid)).is_err(), "{invalid:?}");
        }
        Ok(())
    }

    fn input(envelope: drasi_plugin_sdk::contracts::ChangeEnvelope) -> Result<InputEnvelope> {
        Ok(InputEnvelope {
            execution_context: Default::default(),
            port: PortId::try_new("in")?,
            envelope,
        })
    }

    #[tokio::test]
    async fn recorder_preserves_envelopes_and_rejects_repeated_sequences() -> Result<()> {
        let directory = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/native")
            .join(format!("diagnostic-test-{}", uuid::Uuid::new_v4()));
        let mut recorder = Recorder::in_directory(directory.clone())?;
        let envelope = GraphChangeCodec::encode_changes(
            &[SourceChange::Delete {
                metadata: ElementMetadata {
                    reference: ElementReference::new("source", "node"),
                    labels: vec!["Test".into()].into(),
                    effective_from: 1,
                },
            }],
            StreamId::try_new("test/out")?,
            3,
            None,
        )?;
        recorder.handle(input(envelope.clone())?).await?;
        assert!(recorder.handle(input(envelope.clone())?).await.is_err());
        let recorded: Value = serde_json::from_slice(&fs::read(&recorder.path).await?)?;
        assert_eq!(recorded["port"], "graph");
        let decoded = recorder
            .codec
            .decode(&serde_json::to_vec(&recorded["frame"])?)?;
        assert_eq!(decoded.id(), envelope.id());
        assert_eq!(decoded.system(), envelope.system());
        assert_eq!(
            GraphChangeCodec::decode_changes(&decoded)?,
            GraphChangeCodec::decode_changes(&envelope)?
        );
        fs::remove_file(&recorder.path).await?;
        fs::remove_dir(directory).await?;
        Ok(())
    }

    #[tokio::test]
    async fn recorder_rejects_storage_exhaustion_before_writing() -> Result<()> {
        let directory = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/native")
            .join(format!("diagnostic-test-{}", uuid::Uuid::new_v4()));
        let mut recorder = Recorder::in_directory(directory.clone())?;
        recorder.open().await?;
        recorder.bytes = MAX_BYTES;
        let envelope =
            GraphChangeCodec::encode_changes(&[], StreamId::try_new("test/out")?, 1, None)?;
        let error = recorder.handle(input(envelope)?).await.unwrap_err();
        assert!(error.to_string().contains("storage limit"), "{error}");
        fs::remove_file(&recorder.path).await?;
        fs::remove_dir(directory).await?;
        Ok(())
    }
}
