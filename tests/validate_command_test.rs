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

//! Integration tests for the `drasi-server validate` command.

#![allow(clippy::unwrap_used)]

use std::fs;
use std::path::Path;
use std::process::Command;
use tempfile::TempDir;

fn run(args: &[&str]) -> (bool, String) {
    let output = Command::new(env!("CARGO_BIN_EXE_drasi-server"))
        .arg("validate")
        .args(args)
        .output()
        .expect("Failed to execute validate command");
    let stdout = String::from_utf8_lossy(&output.stdout).to_string();
    let stderr = String::from_utf8_lossy(&output.stderr).to_string();
    (output.status.success(), format!("{stdout}{stderr}"))
}

fn write(directory: &TempDir, name: &str, text: &str) -> String {
    let path = directory.path().join(name);
    fs::write(&path, text).unwrap();
    path.to_str().unwrap().to_string()
}

const MOCK_INSTANCE: &str = r#"
host: 0.0.0.0
port: 8080
logLevel: info
instances:
  - definition:
      version: 1
      instance: {id: test-server}
      sources:
        sensors:
          kind: drasi.standard/mock
          config: {dataType: {type: counter}, intervalMs: 1000}
"#;

#[test]
fn a_configuration_with_a_definition_is_valid() {
    let directory = TempDir::new().unwrap();
    let config = write(&directory, "config.yaml", MOCK_INSTANCE);
    // Without a plugins directory the check is of structure only, whatever
    // lies next to the test binary.
    let plugins = directory.path().join("no-plugins");
    let (success, output) = run(&[
        "--config",
        &config,
        "--plugins-dir",
        plugins.to_str().unwrap(),
    ]);
    assert!(success, "{output}");
    assert!(
        output.contains("instance 'test-server' (1 component(s), structure only)"),
        "{output}"
    );
    assert!(
        output.contains("Summary: 1 instance(s) — all valid"),
        "{output}"
    );
}

#[test]
fn a_definition_file_is_read() {
    let directory = TempDir::new().unwrap();
    write(
        &directory,
        "graph.yaml",
        "version: 1\ninstance: {id: from-file}\n",
    );
    let config = write(
        &directory,
        "config.yaml",
        &format!(
            "instances:\n  - definitionFile: {}\n",
            directory.path().join("graph.yaml").display()
        ),
    );
    let (success, output) = run(&["--config", &config]);
    assert!(success, "{output}");
    assert!(output.contains("instance 'from-file'"), "{output}");
}

#[test]
fn definitions_compile_against_the_plugins_directory() {
    let directory = TempDir::new().unwrap();
    let plugins = directory.path().join("plugins");
    fs::create_dir(&plugins).unwrap();
    let config = write(&directory, "config.yaml", MOCK_INSTANCE);
    let (success, output) = run(&[
        "--config",
        &config,
        "--plugins-dir",
        plugins.to_str().unwrap(),
    ]);
    assert!(!success, "an unregistered kind is refused: {output}");
    assert!(output.contains("[ERR] instance 'test-server'"), "{output}");
    assert!(output.contains("sources.sensors.kind"), "{output}");
}

#[test]
fn an_invalid_definition_is_refused_with_its_location() {
    let directory = TempDir::new().unwrap();
    let config = write(
        &directory,
        "config.yaml",
        "instances:\n  - definition:\n      version: 1\n      queries: {}\n",
    );
    let (success, output) = run(&["--config", &config]);
    assert!(!success, "{output}");
    assert!(output.contains("queries"), "{output}");
}

#[test]
fn retired_instance_fields_are_refused() {
    let directory = TempDir::new().unwrap();
    let config = write(
        &directory,
        "config.yaml",
        "instances:\n  - id: legacy\n    sources: []\n",
    );
    let (success, output) = run(&["--config", &config]);
    assert!(!success, "{output}");
    assert!(output.contains("unknown field"), "{output}");
}

#[test]
fn invalid_server_settings_are_refused() {
    let directory = TempDir::new().unwrap();
    for (name, text, expected) in [
        ("port.yaml", "port: 0\n", "Invalid port"),
        ("level.yaml", "logLevel: chatty\n", "Invalid log level"),
    ] {
        let config = write(&directory, name, text);
        let (success, output) = run(&["--config", &config]);
        assert!(!success, "{output}");
        assert!(output.contains(expected), "{output}");
    }
}

#[test]
fn a_missing_file_is_reported() {
    let (success, output) = run(&["--config", "/nonexistent/config.yaml"]);
    assert!(!success);
    assert!(output.contains("not found"), "{output}");
}

#[test]
fn show_resolved_expands_environment_defaults() {
    let directory = TempDir::new().unwrap();
    let config = write(
        &directory,
        "config.yaml",
        "host: ${DRASI_VALIDATE_TEST_HOST:-127.0.0.1}\nport: 8080\n",
    );
    let (success, output) = run(&["--config", &config, "--show-resolved"]);
    assert!(success, "{output}");
    assert!(output.contains("Host: 127.0.0.1"), "{output}");
    assert!(!Path::new(&config).with_extension("tmp").exists());
}
