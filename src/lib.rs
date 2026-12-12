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

pub mod api;
pub mod builder;
pub mod builder_result;
pub mod config;
pub mod dynamic_loading;
pub mod instance_host;
pub mod instance_registry;
pub mod live_view;
pub mod managed_configuration;
pub mod persistence;
pub mod plugin_install;
pub mod plugin_lockfile;
pub mod plugin_operations;
pub mod plugin_orchestrator;
pub mod plugin_registry;
pub mod server;
pub mod telemetry;
pub mod ui_assets;

#[cfg(test)]
mod test_support;

// Main exports for library users
pub use builder::DrasiServerBuilder;
pub use builder_result::{DrasiServerWithHandles, DrasiServerWithOwnedHandles};
pub use config::telemetry::{MetricsBackend, TelemetryConfig};
pub use config::{
    default_plugin_registry, load_config_file, save_config_file, ConfigError,
    DrasiLibInstanceConfig, DrasiServerConfig, PluginDependency,
};
pub use drasi_lib::observability::TelemetryProfile;
pub use instance_host::InstanceHost;
pub use plugin_registry::{register_core_plugins, PluginRegistry};
pub use server::DrasiServer;
pub use server::{PluginSource, ServerCleanupHandle, ServerPreparation};
pub use telemetry::TelemetryBindings;

// Re-export the Plugin SDK for library users
pub use drasi_plugin_sdk;

// Re-export API models and mappings for external use
pub use api::mappings;
pub use api::models;

// Re-export from drasi-lib (public API only)
pub use drasi_lib::{ComponentStatus, DrasiError, DrasiLib, DrasiLibConfig as ServerConfig};
