// Copyright 2025 The Drasi Authors.
//
// Licensed under the Apache License, Version 2.0 (the "License");
// you may not use this file except in compliance with the License.
// You may obtain a copy of the License at
//
//     http://www.apache.org/licenses/LICENSE-2.0
//
// Unless required by applicable law or agreed to in writing, software
// distributed under the License is distributed on an "AS IS" BASIS,
// WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
// See the License for the specific language governing permissions and
// limitations under the License.

//! The Server's plugin registry: the Host SDK's.

pub use drasi_host_sdk::plugin_registry::PluginRegistry;

/// Registers what is linked into the Server: the RocksDB state store
/// (`drasi.state-store/rocksdb`), so that a definition's `stateStores` can name it
/// without a plugin library, and DrasiLib's built-in bridge
/// (`drasi.source/bridge`, `drasi.reaction/bridge`), which links this Server's
/// instances to separately hosted ones and is never a plugin library.
pub fn register_core_plugins(registry: &mut PluginRegistry) -> anyhow::Result<()> {
    for definition in [
        drasi_state_store_rocksdb::provider::plugin()?,
        drasi_bridge::built_in()?,
    ] {
        registry.register_plugin(drasi_host_sdk::plugins::PluginLibrary::from_definition(
            definition,
        )?)?;
    }
    Ok(())
}
