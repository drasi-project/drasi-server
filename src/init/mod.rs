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

//! Interactive configuration initialization module.
//!
//! This module provides an interactive questionnaire for creating Drasi Server
//! configuration files. Users can select sources, bootstrap providers, and
//! reactions through a series of prompts.

// Allow println! in init module for CLI user-facing output
#![allow(clippy::print_stdout)]

mod builder;
mod prompts;
mod telemetry;

use anyhow::Result;
use std::fs;
use std::path::PathBuf;

/// Resolve the default plugins directory (next to the current executable).
/// Run the interactive configuration initialization.
///
/// This function guides the user through selecting:
/// 1. Server settings (host, port, log level, hot-reload)
/// 2. Data sources via select-or-install pattern
/// 3. Configuration + bootstrap provider for each source
/// 4. Reactions via select-or-install pattern
/// 5. Configuration for each reaction
///
/// When a `plugins_dir` is provided (or defaulted), the wizard scans for
/// locally installed plugins and presents them as selection options. Users
/// can also install additional plugins from a registry at each step.
///
/// The resulting configuration is written to the specified output file.
pub async fn run_init(output_path: PathBuf, force: bool) -> Result<()> {
    let preparation = drasi_server::telemetry::StandaloneTelemetry::prepare("info".into());
    let cleanup = preparation.cleanup_handle();
    let runtime = preparation.finish().await?;
    let outcome = run_init_body(output_path, force).await;
    let stopped = cleanup
        .wait_until(tokio::time::Instant::now() + std::time::Duration::from_secs(30))
        .await;
    drop(runtime);
    match (outcome, stopped) {
        (Ok(()), cleanup) => cleanup,
        (Err(error), Ok(())) => Err(error),
        (Err(error), Err(cleanup)) => Err(drasi_lib::error::OperationFailures::new(
            "Initialization and cleanup failures",
            vec![error, cleanup],
        )
        .into()),
    }
}

async fn run_init_body(output_path: PathBuf, force: bool) -> Result<()> {
    // Check if file already exists
    if output_path.exists() && !force {
        println!(
            "Configuration file already exists: {}",
            output_path.display()
        );
        println!("Use --force to overwrite.");
        anyhow::bail!("Configuration file already exists");
    }

    println!();
    println!("Welcome to Drasi Server Configuration!");
    println!("======================================");
    println!();
    println!("This wizard will help you create a configuration file.");
    println!();

    let server_settings = prompts::prompt_server_settings()?;
    let server_port = server_settings.port;
    let telemetry = telemetry::prompt_telemetry(server_port)?;

    let mut config = builder::build_config(server_settings)?;
    config.telemetry = telemetry;
    config.validate()?;
    if let Some(policy) = config.resolved_telemetry(
        &drasi_server::api::mappings::DtoMapper::new(),
        server_port,
        config.enable_ui,
    )? {
        if let Err(error) = policy.ensure_runtime_available() {
            println!("Notice: {error}");
        }
    }

    // Create parent directories
    if let Some(parent) = output_path.parent() {
        fs::create_dir_all(parent)?;
    }

    // Serialize and write
    let yaml_content = builder::generate_yaml(&config)?;
    fs::write(&output_path, yaml_content)?;

    println!();
    println!("Configuration saved to: {}", output_path.display());
    println!();
    println!("Next steps:");
    println!("  1. Review and edit {} as needed", output_path.display());
    println!("  2. Install the plugins its definition names (drasi-server plugin install ...)");
    println!("  3. Run: drasi-server --config {}", output_path.display());

    Ok(())
}
