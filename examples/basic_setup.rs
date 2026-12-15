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

//! Example: Basic Drasi Configuration Setup
//!
//! Writes a Drasi Server configuration whose one instance is described by a
//! graph definition: two mock sources, two queries and a log reaction.

use drasi_lib::definition::{GraphDefinition, GraphDefinitionExt};
use drasi_server::{DrasiLibInstanceConfig, DrasiServerConfig};

const DEFINITION: &str = r#"
version: 1
sources:
  vehicle-location-source:
    kind: drasi.source/mock
    config:
      intervalMs: 5000
      dataType:
        type: sensorReading
        sensorCount: 10
continuousModels:
  available-drivers-query:
    kind: drasi.continuous-model/query
    inputs: [vehicle-location-source]
    config:
      query: |
        MATCH (d:Driver {status: 'available'})
        WHERE d.latitude IS NOT NULL AND d.longitude IS NOT NULL
        RETURN elementId(d) AS driverId, d.driver_name AS driverName,
               d.latitude AS lat, d.longitude AS lng, d.status AS status
  pending-orders-query:
    kind: drasi.continuous-model/query
    inputs: [vehicle-location-source]
    config:
      query: |
        MATCH (o:Order)
        WHERE o.status IN ['pending', 'preparing', 'ready']
        RETURN elementId(o) AS orderId, o.status AS status,
               o.restaurant AS restaurant, o.delivery_address AS address
reactions:
  driver-availability-logger:
    kind: drasi.reaction/log
    inputs: [available-drivers-query]
"#;

#[tokio::main]
#[allow(clippy::print_stdout)]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    println!("Creating example Drasi configuration...");
    let mut definition = GraphDefinition::from_yaml(DEFINITION)?;
    definition.instance = Some(drasi_lib::definition::InstanceSettings {
        id: Some(uuid::Uuid::new_v4().to_string()),
        ..Default::default()
    });
    let config = DrasiServerConfig {
        instances: vec![DrasiLibInstanceConfig::inline(&definition)?],
        ..DrasiServerConfig::default()
    };

    std::fs::create_dir_all("config")?;
    config.save_to_file("config/server-example.yaml")?;

    println!("Configuration saved to: config/server-example.yaml");
    println!("It needs the mock source, query and log reaction plugins.");
    Ok(())
}
