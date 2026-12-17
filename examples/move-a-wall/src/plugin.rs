use crate::source::SceneSource;
use anyhow::Result;
use drasi_plugin_sdk::contracts::{GraphChangeCodec, InstanceDeclaration};
use drasi_plugin_sdk::{
    config::{Field, Schema, ValueType},
    contracts::definition::DerivedSetting,
    wire::CreateRequest,
    wire::DeclareRequest,
    Component, ControlSender, CreatedComponent, Factory, FactoryMetadata, PluginDefinition,
    ServiceBindings,
};
use std::sync::Arc;

/// The kind of the scene source.
pub const SCENE_KIND: &str = "move-a-wall.source/scene";

/// The demo's only plugin component: the volatile scene source. Geometry is
/// computed by the Continuous Geometry (`drasi.continuous-model/geometry`).
struct SceneSourceFactory;
impl Factory for SceneSourceFactory {
    /// Declares nothing: the scene numbers its changes again in every
    /// process and owns no state.
    fn declare(&self, request: &DeclareRequest) -> Result<InstanceDeclaration> {
        Ok(request.declaration())
    }
    fn configuration(&self) -> Schema {
        Schema::new([Field::new(
            "stream",
            ValueType::String,
            true,
            "The scene's output stream.",
        )
        .derived(DerivedSetting::Stream)])
    }
    fn metadata(&self) -> FactoryMetadata {
        FactoryMetadata::source(SCENE_KIND, &self.configuration())
    }
    fn create(
        &self,
        request: &CreateRequest,
        _: ControlSender,
        _: ServiceBindings,
    ) -> Result<CreatedComponent> {
        Ok(Component::Source(Box::new(SceneSource::hosted(
            self.metadata().descriptor(request.id.clone())?,
            request.configuration.clone(),
            request.scope.as_ref(),
        )?))
        .into())
    }
}
pub fn plugin() -> Result<PluginDefinition> {
    PluginDefinition::new(
        "move-a-wall",
        env!("CARGO_PKG_VERSION"),
        vec![Arc::new(SceneSourceFactory)],
        vec![GraphChangeCodec::schema()],
    )
}
