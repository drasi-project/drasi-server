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

//! Interactive prompt functions for configuration initialization.

use anyhow::Result;
use inquire::{Confirm, Select, Text};

/// Print a dim-colored description line before a prompt, with a blank line separator.
fn hint(description: &str) {
    use console::Style;
    let dim = Style::new().dim();
    println!();
    println!("  {}", dim.apply_to(description));
}

/// Server settings collected from user prompts.
pub struct ServerSettings {
    pub host: String,
    pub port: u16,
    pub log_level: String,
    pub instance_id: String,
    pub hot_reload_plugins: bool,
    pub plugin_registry: String,
    pub auto_install_plugins: bool,
    pub verify_plugins: bool,
}

pub fn prompt_server_settings() -> Result<ServerSettings> {
    println!("Server Settings");
    println!("---------------");

    hint("IP address to bind to (127.0.0.1: this machine only; 0.0.0.0: all interfaces, as in a container; the API has no authentication)");
    let host = Text::new("Server host:")
        .with_default("127.0.0.1")
        .prompt()?;

    hint("Port for the REST API");
    let port_str = Text::new("Server port:").with_default("8080").prompt()?;

    let port: u16 = port_str.parse().unwrap_or(8080);

    hint("Logging verbosity");
    let log_levels = vec!["info", "debug", "warn", "error", "trace"];
    let log_level = Select::new("Log level:", log_levels).prompt()?.to_string();

    hint("The ID of the DrasiLib instance the Server hosts");
    let instance_id = Text::new("Instance ID:")
        .with_default("drasi-server")
        .prompt()?;

    // Prompt for plugin settings
    hint("Default registry for downloading plugins");
    let plugin_registry = Text::new("Plugin registry (OCI URL or local path):")
        .with_default("ghcr.io/drasi-project")
        .prompt()?;

    hint("Verify cosign signatures on downloaded plugins for supply-chain security");
    let verify_plugins = Confirm::new("Enable plugin signature verification (cosign)?")
        .with_default(false)
        .prompt()?;

    hint("Automatically download missing plugins when the server starts");
    let auto_install_plugins = Confirm::new("Auto-install plugins from registry on startup?")
        .with_default(false)
        .prompt()?;

    // Prompt for hot-reload settings
    hint("Automatically detect and reload plugins when files change on disk");
    let hot_reload_plugins = Confirm::new("Enable hot-reload for plugins?")
        .with_default(false)
        .prompt()?;

    println!();

    Ok(ServerSettings {
        host,
        port,
        log_level,
        instance_id,
        hot_reload_plugins,
        plugin_registry,
        auto_install_plugins,
        verify_plugins,
    })
}
