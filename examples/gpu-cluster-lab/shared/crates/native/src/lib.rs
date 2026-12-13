pub mod bootstrap;
mod evidence;
pub mod inputs;
pub mod lifecycle;
mod planner;
#[cfg(any(test, feature = "runtime"))]
pub mod postgres;
mod processor;
mod reaction;
mod status;
#[doc(hidden)]
pub mod test_contexts;
pub mod wire;
pub use status::{RuntimeComponent, RuntimeObservation};

use anyhow::Result;
use drasi_plugin_sdk::contracts::{
    definition::DerivedSetting, GraphChangeCodec, InstanceDeclaration, PermanentFailurePolicy,
    PortId, ReactionCompletion,
};
use drasi_plugin_sdk::{
    config::{Field, Schema, ValueType},
    wire::{CreateRequest, DeclareRequest},
    Capabilities, Component, ControlSender, CreatedComponent, Factory, FactoryMetadata,
    PluginDefinition, ServiceBindings,
};
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Simulator,
    Configuration,
    Placement,
}
impl Kind {
    pub fn name(self) -> &'static str {
        match self {
            Self::Simulator => "gpu.lab/telemetry-simulator",
            Self::Configuration => "gpu.lab/configuration",
            Self::Placement => "gpu.lab/placement-planner",
        }
    }
}
#[derive(Default)]
pub struct Workers {
    hub: Arc<status::Hub>,
}
impl Workers {
    pub fn observe_runtime(&self, observation: RuntimeObservation) -> Result<()> {
        self.hub.observe_runtime(observation)
    }
}
pub struct NativeFactory {
    pub kind: Kind,
    pub workers: Arc<Workers>,
}
/// The derived `stream` setting of a component with one output.
fn stream() -> Field {
    Field::new("stream", ValueType::String, true, "The output stream.")
        .derived(DerivedSetting::Stream)
}
impl Factory for NativeFactory {
    fn declare(&self, request: &DeclareRequest) -> Result<InstanceDeclaration> {
        Ok(request.volatile_continuous_model())
    }
    fn configuration(&self) -> Schema {
        Schema::new([stream()])
    }
    fn metadata(&self) -> FactoryMetadata {
        FactoryMetadata::continuous_model(self.kind.name(), &self.configuration())
            .with_capabilities(Capabilities {
                control: true,
                wakeups: true,
                ..Capabilities::default()
            })
            .with_kind_capabilities(drasi_plugin_sdk::wire::kind_lists::volatile_continuous_model())
    }
    fn create(
        &self,
        request: &CreateRequest,
        _control: ControlSender,
        _services: ServiceBindings,
    ) -> Result<CreatedComponent> {
        let processor = processor::Processor::new(
            self.kind,
            self.metadata().descriptor(request.id.clone())?,
            request.configuration.clone(),
            self.workers.clone(),
            request.scope.as_ref(),
        )?;
        let control_handler = Some(Arc::new(lifecycle::Handler {
            signals: Some(processor.signals.clone()),
            hub: self.workers.hub.clone(),
        })
            as Arc<dyn drasi_plugin_sdk::PluginControlHandler>);
        Ok(CreatedComponent {
            component: Component::ContinuousModel(Box::new(processor)),
            control_handler,
        })
    }
}
pub fn plugin() -> Result<PluginDefinition> {
    plugin_with_workers(Arc::new(Workers::default()))
}

/// The plugin, with its components sharing `workers`.
pub(crate) fn plugin_with_workers(workers: Arc<Workers>) -> Result<PluginDefinition> {
    let mut factories: Vec<Arc<dyn Factory>> =
        [Kind::Simulator, Kind::Configuration, Kind::Placement]
            .into_iter()
            .map(|kind| {
                Arc::new(NativeFactory {
                    kind,
                    workers: workers.clone(),
                }) as Arc<dyn Factory>
            })
            .collect();
    factories.push(Arc::new(AuxiliaryFactory {
        reaction: false,
        hub: workers.hub.clone(),
    }));
    factories.push(Arc::new(AuxiliaryFactory {
        reaction: true,
        hub: workers.hub.clone(),
    }));
    PluginDefinition::new(
        "gpu-cluster-lab",
        env!("CARGO_PKG_VERSION"),
        factories,
        vec![GraphChangeCodec::schema()],
    )
}

pub struct AuxiliaryFactory {
    reaction: bool,
    hub: Arc<status::Hub>,
}
/// The plan writer's kind.
pub const PLAN_WRITER: &str = "gpu.lab/plan-writer";
/// The runtime status source's kind.
pub const RUNTIME_STATUS: &str = "gpu.lab/runtime-status";

impl Factory for AuxiliaryFactory {
    fn declare(&self, request: &DeclareRequest) -> Result<InstanceDeclaration> {
        Ok(if self.reaction {
            request.unkeyed_reaction(PermanentFailurePolicy::Stall)
        } else {
            request.volatile_outputs()
        })
    }
    fn configuration(&self) -> Schema {
        if self.reaction {
            Schema::new([
                Field::new(
                    "endpoint",
                    ValueType::String,
                    true,
                    "The control service's plan endpoint.",
                ),
                Field::new(
                    "token",
                    ValueType::String,
                    true,
                    "The control service's bearer token.",
                )
                .secret(),
            ])
        } else {
            Schema::new([stream()])
        }
    }
    fn metadata(&self) -> FactoryMetadata {
        if self.reaction {
            FactoryMetadata::reaction(
                PLAN_WRITER,
                &self.configuration(),
                ReactionCompletion::Accepted,
            )
            .with_capabilities(Capabilities {
                snapshot_inputs: vec![PortId::input()],
                ..Capabilities::default()
            })
        } else {
            FactoryMetadata::source(RUNTIME_STATUS, &self.configuration())
                .with_capabilities(Capabilities {
                    control: true,
                    ..Capabilities::default()
                })
                .with_kind_capabilities(drasi_plugin_sdk::wire::kind_lists::volatile_source())
        }
    }
    fn create(
        &self,
        request: &CreateRequest,
        _control: ControlSender,
        _services: ServiceBindings,
    ) -> Result<CreatedComponent> {
        let descriptor = self.metadata().descriptor(request.id.clone())?;
        Ok(if self.reaction {
            Component::Reaction(Box::new(reaction::Reaction::new(
                descriptor,
                request.configuration.clone(),
                self.hub.clone(),
            )?))
            .into()
        } else {
            CreatedComponent {
                component: Component::Source(Box::new(status::Producer::new(
                    descriptor,
                    request.configuration.clone(),
                    self.hub.clone(),
                    request.scope.as_ref(),
                )?)),
                control_handler: Some(Arc::new(lifecycle::Handler {
                    signals: None,
                    hub: self.hub.clone(),
                })),
            }
        })
    }
}
#[cfg(feature = "dynamic-plugin")]
drasi_plugin_sdk::export_plugin!(plugin());
#[cfg(test)]
mod tests;
