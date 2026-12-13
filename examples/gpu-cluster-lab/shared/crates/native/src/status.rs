use crate::wire::Emitter;
use anyhow::{Context, Result};
use async_trait::async_trait;
use drasi_plugin_sdk::contracts::{ComponentDescriptor, OutputEnvelope, PortId, StreamId};
use drasi_plugin_sdk::lifecycle::{
    nothing_to_do, DisposeContext, InitializeContext, LifecycleResult, PauseContext, ResumeContext,
    StartContext, StopContext,
};
use drasi_plugin_sdk::{PluginComponent, PluginSource};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    sync::{Arc, Mutex},
};
use tokio::sync::watch;
use uuid::Uuid;

#[derive(Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct RuntimeComponent {
    pub component_id: String,
    pub status: String,
    pub error: Option<String>,
}

/// Supplied by the lifecycle owner after observing source/query bootstrap and host statuses.
#[derive(Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct RuntimeObservation {
    #[serde(with = "gpu_contracts::decimal")]
    pub sequence: u64,
    pub observation_epoch: Uuid,
    pub scenario: String,
    pub scheduling_signature: String,
    pub policy_signature: String,
    pub source_bootstrap_complete: bool,
    pub query_bootstrap_complete: bool,
    #[serde(default)]
    pub query_results_current: bool,
    pub reset_in_progress: bool,
    pub detail: String,
    pub required_components: BTreeSet<String>,
    pub components: Vec<RuntimeComponent>,
}

impl RuntimeObservation {
    fn inputs_ready(&self) -> bool {
        self.source_bootstrap_complete
            && self.query_bootstrap_complete
            && !self.reset_in_progress
            && !self.scheduling_signature.is_empty()
            && !self.policy_signature.is_empty()
            && !self.required_components.is_empty()
            && self.required_components.iter().all(|id| {
                self.components
                    .iter()
                    .any(|component| &component.component_id == id)
            })
            && self
                .components
                .iter()
                .all(|component| component.status == "running" && component.error.is_none())
    }

    pub fn projections_current(
        &self,
        required_replicas: u64,
        snapshots: &BTreeMap<&str, Vec<serde_json::Value>>,
    ) -> Result<bool> {
        let get = |name| {
            snapshots
                .get(name)
                .with_context(|| format!("missing readiness query {name}"))
        };
        let placements = get("ui-placements")?;
        let resilience = get("ui-resilience")?;
        let policies = get("ui-policy")?;
        let workloads = get("ui-workloads")?;
        let decisions = get("ui-decisions")?;
        anyhow::ensure!(
            placements.len() <= 1 && resilience.len() <= 1,
            "duplicate readiness context"
        );
        let epoch = self.observation_epoch.to_string();
        let same_policy = |row: &serde_json::Value| {
            row["observation_epoch"].as_str() == Some(epoch.as_str())
                && row["policy_signature"].as_str() == Some(self.policy_signature.as_str())
        };
        let same_context = |row: &serde_json::Value| {
            same_policy(row)
                && row["scheduling_signature"].as_str() == Some(self.scheduling_signature.as_str())
        };
        let Some(plan) = placements.first() else {
            return Ok(false);
        };
        let Some(assessment) = resilience.first() else {
            return Ok(false);
        };
        if !same_context(plan)
            || !same_context(assessment)
            || assessment["status"] != "current"
            || (required_replicas > 0 && policies.is_empty())
            || !policies.iter().all(|row| {
                row["observation_epoch"].as_str() == Some(epoch.as_str())
                    && row["current"] == true
                    && matches!(row["authorization"].as_str(), Some("allow" | "deny"))
            })
        {
            return Ok(false);
        }
        let mut required = 0_u64;
        let mut all_confirmed = true;
        for workload in workloads {
            let replicas = u16::try_from(
                workload["replicas"]
                    .as_u64()
                    .context("invalid required replica count")?,
            )?;
            required = required
                .checked_add(u64::from(replicas))
                .context("replica count overflow")?;
            all_confirmed &= workload["ready_replicas"].as_f64() == Some(f64::from(replicas));
            if workload["fencing_pending_replicas"].as_f64() != Some(0.0)
                || workload["suspended_replicas"].as_f64() != Some(0.0)
            {
                return Ok(false);
            }
        }
        if required != required_replicas {
            return Ok(false);
        }
        let desired = plan["desired"]
            .as_array()
            .context("missing desired assignments")?;
        let confirmed = plan["status"] == "confirmed"
            && all_confirmed
            && u64::try_from(desired.len())? == required_replicas
            && plan["desired_plan_version"].is_string()
            && plan["desired_plan_version"] == plan["applied_plan_version"]
            && plan["applied_plan_version"] == plan["confirmed_plan_version"];
        let infeasible = decisions.iter().any(|row| {
            same_context(row) && row["stage"] == "diagnostic" && row["outcome"] == "infeasible"
        });
        Ok(confirmed || infeasible)
    }
}

#[derive(Clone, Serialize, PartialEq, Eq)]
struct Status {
    schema_version: u32,
    component_id: String,
    status: String,
    error: Option<String>,
    observation_epoch: Option<Uuid>,
}
#[derive(Clone, Serialize)]
struct Event {
    event_id: String,
    observation_epoch: Uuid,
    #[serde(with = "gpu_contracts::decimal")]
    event_sequence: u64,
    time_ms: u64,
    component_id: String,
    kind: String,
    message: String,
    decision_id: Option<Uuid>,
    plan_version: Option<String>,
}
#[derive(Default)]
struct State {
    sequence: u64,
    producer_active: bool,
    had_runtime: bool,
    statuses: BTreeMap<String, Status>,
    events: VecDeque<Event>,
    receipt: Option<serde_json::Value>,
    writes: VecDeque<serde_json::Value>,
    observation: Option<RuntimeObservation>,
}
pub struct Hub {
    state: Mutex<State>,
    changed: watch::Sender<u64>,
}
impl Default for Hub {
    fn default() -> Self {
        Self {
            state: Mutex::new(State::default()),
            changed: watch::channel(0).0,
        }
    }
}
impl Hub {
    fn begin_runtime(&self) -> Result<()> {
        let mut state = self
            .state
            .lock()
            .map_err(|_| anyhow::anyhow!("status hub lock poisoned"))?;
        anyhow::ensure!(
            !state.producer_active,
            "a runtime status producer is already active"
        );
        let sequence = Self::advance(&mut state)?;
        if state.had_runtime {
            *state = State {
                sequence,
                producer_active: true,
                had_runtime: true,
                ..Default::default()
            };
        } else {
            state.producer_active = true;
            state.had_runtime = true;
        }
        self.changed.send_replace(sequence);
        Ok(())
    }

    fn end_runtime(&self) -> Result<()> {
        self.state
            .lock()
            .map_err(|_| anyhow::anyhow!("status hub lock poisoned"))?
            .producer_active = false;
        Ok(())
    }

    pub fn observe_runtime(&self, observation: RuntimeObservation) -> Result<()> {
        anyhow::ensure!(
            observation.sequence > 0,
            "runtime observation sequence must be positive"
        );
        anyhow::ensure!(
            gpu_contracts::fixtures::NAMES.contains(&observation.scenario.as_str()),
            "unknown starting scenario"
        );
        gpu_contracts::nonempty(&observation.detail)?;
        anyhow::ensure!(
            observation.components.len() <= 128 && observation.required_components.len() <= 128,
            "runtime component limit exceeded"
        );
        for id in &observation.required_components {
            gpu_contracts::nonempty(id)?;
        }
        let mut ids = BTreeSet::new();
        for component in &observation.components {
            gpu_contracts::nonempty(&component.component_id)?;
            gpu_contracts::nonempty(&component.status)?;
            anyhow::ensure!(
                ids.insert(&component.component_id),
                "duplicate runtime component"
            );
        }
        let mut state = self
            .state
            .lock()
            .map_err(|_| anyhow::anyhow!("status hub lock poisoned"))?;
        if let Some(previous) = &state.observation {
            if previous == &observation {
                return Ok(());
            }
            anyhow::ensure!(
                observation.sequence > previous.sequence,
                "stale runtime observation"
            );
        }
        state.observation = Some(observation);
        Self::advance(&mut state)?;
        self.changed.send_replace(state.sequence);
        Ok(())
    }

    fn push_event(state: &mut State, event: Event) {
        state.events.push_back(event);
        while state.events.len() > 128 {
            state.events.pop_front();
        }
    }
    pub fn receipt(&self, value: &gpu_control::writer::CommitReceipt) -> Result<()> {
        let mut state = self
            .state
            .lock()
            .map_err(|_| anyhow::anyhow!("status hub lock poisoned"))?;
        state.receipt = Some(serde_json::to_value(value)?);
        state.sequence = state
            .sequence
            .checked_add(1)
            .context("status sequence exhausted")?;
        self.changed.send_replace(state.sequence);
        Ok(())
    }
    pub fn write_outcome(
        &self,
        candidate: &gpu_contracts::Candidate,
        outcome: &str,
        detail: &str,
    ) -> Result<()> {
        let epoch = Self::candidate_epoch(candidate)?;
        let value = json!({
            "decision_id":candidate.decision_id, "observation_epoch":epoch,
            "outcome":outcome, "detail":detail
        });
        let mut state = self
            .state
            .lock()
            .map_err(|_| anyhow::anyhow!("status hub lock poisoned"))?;
        state
            .writes
            .retain(|old| old["decision_id"] != value["decision_id"]);
        state.writes.push_back(value);
        while state.writes.len() > 64 {
            state.writes.pop_front();
        }
        Self::advance(&mut state)?;
        self.changed.send_replace(state.sequence);
        Ok(())
    }
    fn advance(state: &mut State) -> Result<u64> {
        state.sequence = state
            .sequence
            .checked_add(1)
            .context("status sequence exhausted")?;
        Ok(state.sequence)
    }
    pub fn event(
        &self,
        epoch: Uuid,
        id: &str,
        kind: &str,
        message: String,
        decision_id: Option<Uuid>,
        plan_version: Option<String>,
    ) -> Result<()> {
        let id = &gpu_contracts::component_label(id);
        let mut state = self
            .state
            .lock()
            .map_err(|_| anyhow::anyhow!("status hub lock poisoned"))?;
        let sequence = Self::advance(&mut state)?;
        Self::push_event(
            &mut state,
            Event {
                event_id: format!("{epoch}/{sequence}"),
                observation_epoch: epoch,
                event_sequence: sequence,
                time_ms: crate::wire::utc_millis()?,
                component_id: id.into(),
                kind: kind.into(),
                message,
                decision_id,
                plan_version,
            },
        );
        self.changed.send_replace(sequence);
        Ok(())
    }
    pub fn publish(
        &self,
        id: &str,
        status: &str,
        error: Option<String>,
        epoch: Option<Uuid>,
    ) -> Result<()> {
        let id = &gpu_contracts::component_label(id);
        let status = Status {
            schema_version: 1,
            component_id: id.into(),
            status: status.into(),
            error,
            observation_epoch: epoch,
        };
        let mut state = self
            .state
            .lock()
            .map_err(|_| anyhow::anyhow!("status hub lock poisoned"))?;
        if state.statuses.get(id) == Some(&status) {
            return Ok(());
        }
        let sequence = Self::advance(&mut state)?;
        if let Some(epoch) = epoch {
            Self::push_event(
                &mut state,
                Event {
                    event_id: format!("{epoch}/{sequence}"),
                    observation_epoch: epoch,
                    event_sequence: sequence,
                    time_ms: crate::wire::utc_millis()?,
                    component_id: id.into(),
                    kind: "component-status".into(),
                    message: match &status.error {
                        Some(error) => format!("{id}: {}. {error}", status.status),
                        None => format!("{id}: {}", status.status),
                    },
                    decision_id: None,
                    plan_version: None,
                },
            );
        }
        state.statuses.insert(id.into(), status);
        self.changed.send_replace(sequence);
        Ok(())
    }

    pub fn candidate_epoch(candidate: &gpu_contracts::Candidate) -> Result<Uuid> {
        serde_json::from_value(
            candidate
                .decision_details
                .get("observation_epoch")
                .context("candidate observation epoch missing")?
                .clone(),
        )
        .context("invalid candidate observation epoch")
    }
}
pub struct Producer {
    descriptor: ComponentDescriptor,
    configuration: serde_json::Value,
    hub: Arc<Hub>,
    changed: watch::Receiver<u64>,
    emitter: Emitter,
    observed: Option<u64>,
    running: bool,
    stopped: bool,
    queued: VecDeque<OutputEnvelope>,
}
impl Producer {
    pub fn new(
        descriptor: ComponentDescriptor,
        configuration: serde_json::Value,
        hub: Arc<Hub>,
        scope: Option<&drasi_plugin_sdk::wire::Scope>,
    ) -> Result<Self> {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Config {
            stream: StreamId,
        }
        let config: Config = serde_json::from_value(configuration.clone())?;
        let emitter = Emitter::new(config.stream, descriptor.id().clone(), scope)?;
        Ok(Self {
            descriptor,
            configuration,
            changed: hub.changed.subscribe(),
            hub,
            emitter,
            observed: None,
            running: false,
            stopped: false,
            queued: VecDeque::new(),
        })
    }
}
#[async_trait]
impl PluginComponent for Producer {
    fn descriptor(&self) -> &ComponentDescriptor {
        &self.descriptor
    }
    fn configuration(&self) -> Result<serde_json::Value> {
        Ok(self.configuration.clone())
    }
    async fn initialize(&mut self, _ctx: &InitializeContext) -> LifecycleResult {
        nothing_to_do()
    }
    async fn start(&mut self, ctx: &mut StartContext) -> LifecycleResult {
        async {
            anyhow::ensure!(!self.running, "status producer already running");
            anyhow::ensure!(
                !self.stopped,
                "stopped status producer requires fresh factory construction"
            );
            self.emitter
                .assign_incarnation(ctx.output_incarnation(&PortId::output())?)?;
            self.hub.begin_runtime()?;
            self.running = true;
            self.observed = None;
            self.hub
                .publish(self.descriptor.id().as_str(), "running", None, None)
        }
        .await
        .map_err(Into::into)
    }
    // The host pulls work, so paused components produce nothing.
    async fn pause(&mut self, _ctx: &PauseContext) -> LifecycleResult {
        nothing_to_do()
    }
    async fn resume(&mut self, _ctx: &ResumeContext) -> LifecycleResult {
        nothing_to_do()
    }
    async fn stop(&mut self, _ctx: &StopContext) -> LifecycleResult {
        async {
            if !self.running {
                return Ok(());
            }
            self.running = false;
            self.stopped = true;
            let published = self
                .hub
                .publish(self.descriptor.id().as_str(), "stopped", None, None);
            let released = self.hub.end_runtime();
            published.and(released)
        }
        .await
        .map_err(Into::into)
    }
    async fn dispose(&mut self, _ctx: &DisposeContext) -> LifecycleResult {
        nothing_to_do()
    }
}
#[async_trait]
impl PluginSource for Producer {
    async fn next(&mut self) -> Result<Option<OutputEnvelope>> {
        anyhow::ensure!(self.running, "status producer is stopped");
        loop {
            if let Some(output) = self.queued.pop_front() {
                return Ok(Some(output));
            }
            self.changed.borrow_and_update();
            let snapshot = {
                let state = self
                    .hub
                    .state
                    .lock()
                    .map_err(|_| anyhow::anyhow!("status hub lock poisoned"))?;
                if self.observed == Some(state.sequence) {
                    None
                } else {
                    Some((
                        state.sequence,
                        state.statuses.values().cloned().collect::<Vec<_>>(),
                        state.events.clone(),
                        state.receipt.clone(),
                        state.writes.clone(),
                        state.observation.clone(),
                    ))
                }
            };
            if let Some((sequence, statuses, events, receipt, writes, observation)) = snapshot {
                let mut changes = Vec::new();
                let current_statuses: Vec<_> = statuses
                    .iter()
                    .filter(|status| {
                        observation.as_ref().is_none_or(|observation| {
                            status
                                .observation_epoch
                                .is_none_or(|epoch| epoch == observation.observation_epoch)
                        })
                    })
                    .collect();
                let mut components: BTreeMap<_, _> = current_statuses
                    .iter()
                    .map(|status| {
                        (
                            status.component_id.clone(),
                            RuntimeComponent {
                                component_id: status.component_id.clone(),
                                status: status.status.clone(),
                                error: status.error.clone(),
                            },
                        )
                    })
                    .collect();
                if let Some(observation) = &observation {
                    for component in &observation.components {
                        // Host failures outrank older plugin-local diagnostics.
                        if component.status != "running"
                            || component.error.is_some()
                            || !components.contains_key(&component.component_id)
                        {
                            components.insert(component.component_id.clone(), component.clone());
                        }
                    }
                }
                let inputs_ready = observation.as_ref().is_some_and(|observation| {
                    observation.inputs_ready()
                        && !current_statuses.iter().any(|status| {
                            observation
                                .required_components
                                .contains(&status.component_id)
                                && matches!(
                                    status.status.as_str(),
                                    "stopped"
                                        | "unavailable"
                                        | "initialization-error"
                                        | "awaiting-source-bootstrap"
                                        | "awaiting-source-reauthorization"
                                        | "awaiting-policy-bootstrap"
                                )
                        })
                });
                let ready = inputs_ready
                    && observation
                        .as_ref()
                        .is_some_and(|observation| observation.query_results_current);
                let readiness = json!({
                    "fleet_id":"demo",
                    "observation_sequence":observation.as_ref().map(|o| o.sequence.to_string()),
                    "source_bootstrap_complete":observation.as_ref().map(|o| o.source_bootstrap_complete),
                    "query_bootstrap_complete":observation.as_ref().map(|o| o.query_bootstrap_complete),
                    "observation_epoch":observation.as_ref().map(|o| o.observation_epoch.to_string()).unwrap_or_default(),
                    "scheduling_signature":observation.as_ref().map(|o| o.scheduling_signature.as_str()).unwrap_or_default(),
                    "policy_signature":observation.as_ref().map(|o| o.policy_signature.as_str()).unwrap_or_default(),
                    "scenario":observation.as_ref().map(|o| o.scenario.as_str()).unwrap_or("unknown"),
                    "scenario_ready":ready,
                    "inputs_ready":inputs_ready,
                    "state":if ready { "ready" } else if observation.as_ref().is_some_and(|o| o.reset_in_progress) { "resetting" } else { "not-ready" },
                    "detail":observation.as_ref().map(|o| o.detail.as_str()).unwrap_or("No lifecycle observation: source and query bootstrap readiness are unknown."),
                    "components":components.into_values().collect::<Vec<_>>(),
                });
                changes.extend(self.emitter.record("DemoReadiness", "demo", &readiness)?);
                for status in statuses {
                    if let Some(change) =
                        self.emitter
                            .record("RuntimeStatus", &status.component_id, &status)?
                    {
                        changes.push(change);
                    }
                }
                let keys = events
                    .iter()
                    .map(|event| event.event_id.clone())
                    .collect::<BTreeSet<_>>();
                changes.extend(self.emitter.retain("DemoEvent", &keys)?);
                for event in events {
                    if let Some(change) =
                        self.emitter.record("DemoEvent", &event.event_id, &event)?
                    {
                        changes.push(change);
                    }
                }
                let keys = writes
                    .iter()
                    .map(|write| {
                        write["decision_id"]
                            .as_str()
                            .map(str::to_owned)
                            .context("write decision identity missing")
                    })
                    .collect::<Result<BTreeSet<_>>>()?;
                changes.extend(self.emitter.retain("PlanWriteOutcome", &keys)?);
                for write in writes {
                    let key = write["decision_id"]
                        .as_str()
                        .context("write decision identity missing")?;
                    if let Some(change) = self.emitter.record("PlanWriteOutcome", key, &write)? {
                        changes.push(change);
                    }
                }
                if let Some(receipt) = receipt {
                    if let Some(change) =
                        self.emitter.record("PlanWriteReceipt", "demo", &receipt)?
                    {
                        changes.push(change);
                    }
                }
                self.observed = Some(sequence);
                self.queued.extend(self.emitter.emit(changes, None)?);
            } else {
                self.changed.changed().await.context("status hub closed")?;
            }
        }
    }
}
