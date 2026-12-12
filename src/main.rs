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

// Allow println! in main.rs for CLI user-facing output (validate, doctor, init commands)
#![allow(clippy::print_stdout)]

use anyhow::Result;
use clap::{Parser, Subcommand};
use log::{debug, info, warn};
use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::sync::OnceLock;

use drasi_server::api::mappings::{map_server_settings, DtoMapper};
use drasi_server::api::models::ConfigValue;
use drasi_server::telemetry::StandaloneTelemetry;
use drasi_server::{load_config_file, save_config_file, DrasiServer, DrasiServerConfig};

mod cli_styles;
mod init;
mod plugin;

fn long_version() -> &'static str {
    static LONG_VERSION: OnceLock<String> = OnceLock::new();
    LONG_VERSION
        .get_or_init(|| {
            format!(
                "{}\nrustc: {}\nplugin-sdk: {}\nplugin ABI: {}",
                env!("CARGO_PKG_VERSION"),
                env!("DRASI_RUSTC_VERSION"),
                env!("DRASI_PLUGIN_SDK_VERSION"),
                drasi_host_sdk::plugins::ABI_VERSION,
            )
        })
        .as_str()
}

#[derive(Parser)]
#[command(name = "drasi-server")]
#[command(about = "Standalone Drasi server for data change processing")]
#[command(
    after_help = "ComputationGraph is the only runtime. Remove obsolete --execution-mode flags and executionMode configuration fields."
)]
#[command(version = env!("CARGO_PKG_VERSION"))]
#[command(long_version = long_version())]
struct Cli {
    #[command(subcommand)]
    command: Option<Commands>,

    /// Path to the configuration file
    #[arg(short, long, default_value = "config/server.yaml", global = true)]
    config: PathBuf,

    /// Override the server port
    #[arg(short, long, global = true)]
    port: Option<u16>,

    /// Directory to scan for plugin shared libraries (defaults to binary directory)
    #[arg(long, global = true)]
    plugins_dir: Option<PathBuf>,

    /// Disable cosign signature verification for plugins (verification is on by default)
    #[arg(long, global = true)]
    skip_verification: bool,

    /// Enable the web UI (overrides config file)
    #[arg(long, global = true, conflicts_with = "disable_ui")]
    enable_ui: bool,

    /// Disable the web UI (overrides config file)
    #[arg(long, global = true, conflicts_with = "enable_ui")]
    disable_ui: bool,
}

#[derive(Subcommand)]
enum Commands {
    /// Run the server (default if no subcommand specified)
    Run {
        /// Path to the configuration file
        #[arg(short, long, default_value = "config/server.yaml")]
        config: PathBuf,

        /// Override the server port
        #[arg(short, long)]
        port: Option<u16>,

        /// Directory to scan for plugin shared libraries (defaults to binary directory)
        #[arg(long)]
        plugins_dir: Option<PathBuf>,

        /// Disable cosign signature verification for plugins (verification is on by default)
        #[arg(long)]
        skip_verification: bool,
    },

    /// Validate a configuration file without starting the server
    Validate {
        /// Path to the configuration file to validate
        #[arg(short, long, default_value = "config/server.yaml")]
        config: PathBuf,

        /// Show resolved configuration with environment variables expanded
        #[arg(long)]
        show_resolved: bool,

        /// Directory to scan for plugin shared libraries
        #[arg(long)]
        plugins_dir: Option<PathBuf>,
    },

    /// Check system dependencies and requirements
    Doctor {
        /// Check for optional dependencies (Docker, etc.)
        #[arg(long)]
        all: bool,
    },

    /// Initialize a new configuration file interactively
    Init {
        /// Output path for the configuration file
        #[arg(short, long, default_value = "config/server.yaml")]
        output: PathBuf,

        /// Overwrite existing configuration file
        #[arg(long)]
        force: bool,
    },

    /// Manage plugins from OCI registries
    Plugin {
        #[command(subcommand)]
        action: plugin::PluginAction,
    },
}

#[tokio::main]
async fn main() -> Result<()> {
    // The registry and fetcher clients use the process-wide rustls provider.
    let _ = rustls::crypto::ring::default_provider().install_default();
    let cli = Cli::parse();

    match cli.command {
        Some(Commands::Run {
            config,
            port,
            plugins_dir,
            skip_verification,
        }) => {
            let ui_override = if cli.enable_ui {
                Some(true)
            } else if cli.disable_ui {
                Some(false)
            } else {
                None
            };
            run_server(config, port, plugins_dir, skip_verification, ui_override).await
        }
        Some(Commands::Validate {
            config,
            show_resolved,
            plugins_dir,
        }) => {
            let effective_plugins_dir = plugins_dir.or(cli.plugins_dir);
            validate_config(config, show_resolved, effective_plugins_dir).await
        }
        Some(Commands::Doctor { all }) => run_doctor(all),
        Some(Commands::Init { output, force }) => init::run_init(output, force).await,
        Some(Commands::Plugin { action }) => {
            plugin::run_plugin_command(action, cli.config, cli.plugins_dir).await
        }
        None => {
            // Default behavior: run the server (backward compatible)
            let ui_override = if cli.enable_ui {
                Some(true)
            } else if cli.disable_ui {
                Some(false)
            } else {
                None
            };
            run_server(
                cli.config,
                cli.port,
                cli.plugins_dir,
                cli.skip_verification,
                ui_override,
            )
            .await
        }
    }
}

/// Run the Drasi Server
async fn run_server(
    config_path: PathBuf,
    port_override: Option<u16>,
    plugins_dir: Option<PathBuf>,
    skip_verification: bool,
    ui_override: Option<bool>,
) -> Result<()> {
    // Load .env file if it exists (for environment variable interpolation)
    // Look for .env in the same directory as the config file
    let env_file_loaded = if let Some(config_dir) = config_path.parent() {
        let env_file = config_dir.join(".env");
        if env_file.exists() {
            match dotenvy::from_path(&env_file) {
                Ok(_) => true,
                Err(e) => {
                    eprintln!("Warning: Failed to load .env file: {e}");
                    false
                }
            }
        } else {
            false
        }
    } else {
        false
    };

    // Check if config file exists, create default if it doesn't
    let missing = !config_path.exists();
    let mut config = if missing {
        let mut config = DrasiServerConfig::default();
        if let Some(port) = port_override {
            config.port = ConfigValue::Static(port);
        }
        config
    } else {
        drasi_server::config::loader::load_config_file_with_overrides(
            &config_path,
            port_override,
            ui_override,
        )?
    };
    if let Some(enable_ui) = ui_override {
        config.enable_ui = enable_ui;
    }
    let mapper = DtoMapper::new();
    let resolved_settings = map_server_settings(&config, &mapper)?;
    let preparation = StandaloneTelemetry::prepare(resolved_settings.log_level.clone());
    let cleanup = preparation.cleanup_handle();
    let runtime = match preparation.finish().await {
        Ok(runtime) => runtime,
        Err(error) => return retain_command_cleanup(Err(error), cleanup).await,
    };
    let outcome = async {
        if missing {
            warn!(
                "Config file '{}' not found. Creating default configuration.",
                config_path.display()
            );

            // Create parent directories if they don't exist
            if let Some(parent) = config_path.parent() {
                fs::create_dir_all(parent)?;
            }

            if let Some(port) = port_override {
                info!("Using command line port {port} in default configuration");
            }

            save_config_file(&config, &config_path)?;

            info!(
                "Default configuration created at: {}",
                config_path.display()
            );
            info!("Please edit the configuration file to add instances and their definitions.");
        }

        info!("Starting Drasi Server");
        debug!("Debug logging is enabled");

        if env_file_loaded {
            info!("Loaded environment variables from .env file");
        }

        info!("Config file: {}", config_path.display());

        let final_port = port_override.unwrap_or(resolved_settings.port);
        let final_enable_ui = ui_override.unwrap_or(resolved_settings.enable_ui);
        if let Some(telemetry) = config.resolved_telemetry(&mapper, final_port, final_enable_ui)? {
            telemetry.ensure_runtime_available()?;
        }
        info!("Port: {final_port}");
        info!(
            "Web UI: {}",
            if final_enable_ui {
                "enabled"
            } else {
                "disabled"
            }
        );
        debug!("Server configuration: {resolved_settings:?}");

        // Resolve the plugins directory: use CLI arg if provided, otherwise default to ./plugins under binary directory
        let plugins_dir = match plugins_dir {
            Some(dir) => dir,
            None => std::env::current_exe()
                .ok()
                .and_then(|exe| exe.parent().map(|p| p.join("plugins")))
                .unwrap_or_else(|| {
                    warn!("Could not determine binary directory for plugin loading");
                    PathBuf::from("plugins")
                }),
        };
        info!("Plugins directory: {}", plugins_dir.display());

        let server = DrasiServer::prepare_new_with_runtime(
            config_path,
            final_port,
            plugins_dir,
            skip_verification,
            final_enable_ui,
            runtime,
        )
        .finish()
        .await?;
        server.run().await?;

        Ok::<_, anyhow::Error>(())
    }
    .await;
    retain_command_cleanup(outcome, cleanup).await
}

async fn retain_command_cleanup(
    outcome: Result<()>,
    cleanup: drasi_server::server::ServerCleanupHandle,
) -> Result<()> {
    cleanup.request_shutdown()?;
    let deadline = cleanup
        .shutdown_deadline()
        .ok_or_else(|| anyhow::anyhow!("Server cleanup request has no deadline"))?;
    let stopped = cleanup.wait_until(deadline).await;
    if cleanup.status().phase != drasi_server::server::CleanupPhase::Complete {
        eprintln!("Server cleanup is incomplete; retaining the runtime and cleanup handle");
        let _terminal = cleanup.wait_for_completion().await;
        if cleanup.status().retry_required {
            eprintln!("Server cleanup requires explicit retry; ownership remains retained");
            // A failed unfinished phase is not an automatic retry loop. Do not
            // tear down Tokio underneath the reachable owner.
            std::future::pending::<()>().await;
        }
    }
    match (outcome, stopped) {
        (Ok(()), cleanup) => cleanup,
        (Err(error), Ok(())) => Err(error),
        (Err(error), Err(cleanup)) => Err(drasi_lib::error::OperationFailures::new(
            "Server command and cleanup failures",
            vec![error, cleanup],
        )
        .into()),
    }
}

/// Validate a configuration file
async fn validate_config(
    config_path: PathBuf,
    show_resolved: bool,
    plugins_dir: Option<PathBuf>,
) -> Result<()> {
    let log_level = load_config_file(&config_path)
        .ok()
        .and_then(|config| map_server_settings(&config, &DtoMapper::new()).ok())
        .map_or_else(|| "info".into(), |settings| settings.log_level);
    let preparation = StandaloneTelemetry::prepare(log_level);
    let cleanup = preparation.cleanup_handle();
    let runtime = preparation.finish().await?;
    let outcome =
        validate_config_body(config_path, show_resolved, plugins_dir, &runtime.bindings());
    let stopped = cleanup
        .wait_until(tokio::time::Instant::now() + std::time::Duration::from_secs(30))
        .await;
    drop(runtime);
    match (outcome, stopped) {
        (Ok(()), cleanup) => cleanup,
        (Err(error), Ok(())) => Err(error),
        (Err(error), Err(cleanup)) => Err(drasi_lib::error::OperationFailures::new(
            "Validation and cleanup failures",
            vec![error, cleanup],
        )
        .into()),
    }
}

fn validate_config_body(
    config_path: PathBuf,
    show_resolved: bool,
    plugins_dir: Option<PathBuf>,
    bindings: &drasi_server::TelemetryBindings,
) -> Result<()> {
    println!("Validating: {}", config_path.display());
    println!();

    // Check if file exists
    if !config_path.exists() {
        println!(
            "[ERROR] Configuration file not found: {}",
            config_path.display()
        );
        anyhow::bail!("Configuration file was not found");
    }

    // Load .env file if it exists (same as run_server)
    if let Some(config_dir) = config_path.parent() {
        let env_file = config_dir.join(".env");
        if env_file.exists() {
            let _ = dotenvy::from_path(&env_file);
        }
    }

    // Try to load and parse the config
    let config = match load_config_file(&config_path) {
        Ok(c) => c,
        Err(e) => {
            println!("Structure:");
            println!("  [ERR] {e}");
            return Err(e.into());
        }
    };

    // Phase 1: structure & server settings
    println!("Structure:");
    println!("  [OK] YAML syntax valid");

    let mapper = DtoMapper::new();
    match map_server_settings(&config, &mapper) {
        Ok(resolved) => {
            println!(
                "  [OK] Server settings valid (host: {}, port: {}, logLevel: {})",
                resolved.host, resolved.port, resolved.log_level
            );
        }
        Err(e) => {
            println!("  [WARN] Could not resolve server settings: {e}");
        }
    }
    println!();

    if let Some(telemetry) = config.resolved_telemetry(
        &mapper,
        mapper.resolve_typed(&config.port)?,
        config.enable_ui,
    )? {
        println!("Telemetry:");
        println!("  [OK] Configuration policy valid (restart required for changes)");
        if let Err(error) = telemetry.ensure_runtime_available() {
            println!("  [WARN] {error}");
        } else {
            println!("  [OK] No unavailable telemetry capabilities requested");
        }
        println!();
    }

    // Resolve plugins_dir: provided > default (binary dir + /plugins)
    let effective_plugins_dir = plugins_dir.or_else(|| {
        std::env::current_exe()
            .ok()
            .and_then(|exe| exe.parent().map(|p| p.join("plugins")))
    });

    let _ = bindings;
    let mut plugins = drasi_server::PluginRegistry::new();
    drasi_server::register_core_plugins(&mut plugins)?;
    let mut error_count = 0;
    println!("Plugins:");
    match &effective_plugins_dir {
        Some(dir) if dir.exists() => {
            for (path, error) in drasi_server::plugin_install::plugin_compatibility_errors(dir) {
                println!("  [ERR] {} — {error}", path.display());
                error_count += 1;
            }
            let stats = drasi_server::dynamic_loading::load_plugins(dir, &mut plugins, None)?;
            println!(
                "  [OK] {} plugin(s) loaded from {}",
                stats.plugins_loaded,
                dir.display()
            );
        }
        _ => println!("  [WARN] No plugins directory; definitions are checked for structure only"),
    }
    println!();

    println!("Definitions:");
    let reports = drasi_server::config::validation::check_definitions(&config, &plugins);
    let checked = effective_plugins_dir
        .as_ref()
        .is_some_and(|dir| dir.exists());
    for report in &reports {
        let name = report
            .instance_id
            .clone()
            .unwrap_or_else(|| format!("instances[{}]", report.index));
        match (&report.error, checked) {
            (Some(error), true) => {
                println!("  [ERR] instance '{name}': {error}");
                error_count += 1;
            }
            (_, true) => println!(
                "  [OK] instance '{name}' ({} component(s))",
                report.components
            ),
            (_, false) => println!(
                "  [OK] instance '{name}' ({} component(s), structure only)",
                report.components
            ),
        }
    }
    if reports.is_empty() {
        println!("  (no instances)");
    }
    println!();

    print!("Summary: {} instance(s)", reports.len());
    if error_count > 0 {
        println!(" — {error_count} error(s)");
    } else {
        println!(" — all valid");
    }

    if show_resolved {
        println!();
        println!("Resolved server settings:");
        match map_server_settings(&config, &mapper) {
            Ok(resolved) => {
                println!("  Host: {}", resolved.host);
                println!("  Port: {}", resolved.port);
                println!("  Log Level: {}", resolved.log_level);
            }
            Err(e) => {
                println!("  [WARN] Could not resolve: {e}");
            }
        }
    }

    if error_count > 0 {
        anyhow::bail!("Configuration validation failed");
    }

    Ok(())
}

/// Check system dependencies
fn run_doctor(check_all: bool) -> Result<()> {
    println!("Drasi Server Dependency Check");
    println!("==============================");
    println!();

    let mut all_ok = true;

    // Required dependencies
    println!("Required:");

    // Rust
    if let Ok(output) = Command::new("rustc").arg("--version").output() {
        if output.status.success() {
            let version = String::from_utf8_lossy(&output.stdout);
            println!("  [OK] {}", version.trim());
        } else {
            println!("  [MISSING] Rust - https://rustup.rs");
            all_ok = false;
        }
    } else {
        println!("  [MISSING] Rust - https://rustup.rs");
        all_ok = false;
    }

    // Git
    if let Ok(output) = Command::new("git").arg("--version").output() {
        if output.status.success() {
            let version = String::from_utf8_lossy(&output.stdout);
            println!("  [OK] {}", version.trim());
        } else {
            println!("  [MISSING] Git");
            all_ok = false;
        }
    } else {
        println!("  [MISSING] Git");
        all_ok = false;
    }

    // Submodules
    if std::path::Path::new("drasi-core/lib").exists() {
        println!("  [OK] Git submodules initialized");
    } else {
        println!("  [MISSING] Submodules - run: git submodule update --init --recursive");
        all_ok = false;
    }

    if check_all {
        println!();
        println!("Optional (for examples and Docker deployment):");

        // Docker
        if let Ok(output) = Command::new("docker").arg("--version").output() {
            if output.status.success() {
                let version = String::from_utf8_lossy(&output.stdout);
                println!("  [OK] {}", version.trim());
            } else {
                println!("  [SKIP] Docker - https://docs.docker.com/get-docker/");
            }
        } else {
            println!("  [SKIP] Docker - https://docs.docker.com/get-docker/");
        }

        // Docker Compose
        let compose_ok = Command::new("docker")
            .args(["compose", "version"])
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false)
            || Command::new("docker-compose")
                .arg("--version")
                .output()
                .map(|o| o.status.success())
                .unwrap_or(false);

        if compose_ok {
            println!("  [OK] Docker Compose");
        } else {
            println!("  [SKIP] Docker Compose");
        }

        // curl
        if Command::new("curl")
            .arg("--version")
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false)
        {
            println!("  [OK] curl");
        } else {
            println!("  [SKIP] curl");
        }

        // psql
        if Command::new("psql")
            .arg("--version")
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false)
        {
            println!("  [OK] psql (PostgreSQL client)");
        } else {
            println!("  [SKIP] psql (PostgreSQL client)");
        }
    }

    println!();

    if all_ok {
        println!("All required dependencies are available.");
        Ok(())
    } else {
        println!("Some required dependencies are missing.");
        std::process::exit(1);
    }
}
