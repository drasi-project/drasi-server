//! Lifecycle contexts for driving components directly in tests and tools,
//! outside a graph.

use drasi_plugin_sdk::lifecycle::{CancellationToken, OperationScope, StopMode};

fn scope() -> OperationScope {
    OperationScope::new("test", "component", 1, None, CancellationToken::new())
}

/// Contexts for native SDK components.
pub mod sdk {
    use drasi_plugin_sdk::lifecycle::{
        DisposeContext, DisposeReason, InitializeContext, StartContext, StateIntent, StopContext,
    };

    pub fn initialize() -> InitializeContext {
        InitializeContext::new(super::scope())
    }
    pub fn start() -> StartContext {
        StartContext::new(super::scope(), None).with_output_incarnations(
            [(
                drasi_plugin_sdk::contracts::PortId::output(),
                super::incarnation(),
            )]
            .into(),
        )
    }
    pub fn stop() -> StopContext {
        StopContext::new(super::scope(), super::StopMode::Drain)
    }
    pub fn dispose() -> DisposeContext {
        DisposeContext::new(
            super::scope(),
            DisposeReason::Shutdown,
            StateIntent::Preserve,
            1,
        )
        .expect("shutdown preserves state")
    }
}

/// An output incarnation as a graph assigns one, for components driven
/// outside a graph.
pub fn incarnation() -> u64 {
    use drasi_plugin_sdk::contracts::{incarnation_clock, next_incarnation};
    next_incarnation(incarnation_clock(), 0)
}

/// An emitter numbering its output as a started component's, for tests and
/// tools that drive one outside a graph.
pub fn emitter(
    stream: drasi_plugin_sdk::contracts::StreamId,
    component: drasi_plugin_sdk::contracts::ComponentId,
    scope: Option<&drasi_plugin_sdk::wire::Scope>,
) -> anyhow::Result<crate::wire::Emitter> {
    let mut emitter = crate::wire::Emitter::new(stream, component, scope)?;
    emitter.assign_incarnation(incarnation())?;
    Ok(emitter)
}

/// The deterministic component ID the lab assigns to a readable name.
pub fn component_id(
    name: impl AsRef<str>,
) -> anyhow::Result<drasi_plugin_sdk::contracts::ComponentId> {
    Ok(drasi_plugin_sdk::contracts::ComponentId::try_new(
        gpu_contracts::component_id(name.as_ref()),
    )?)
}
