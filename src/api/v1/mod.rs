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

//! API Version 1 (v1) implementation.
//!
//! This module contains the v1 API handlers, routes, and OpenAPI documentation.
//! All v1 endpoints are accessible under the `/api/v1/` prefix.
//!
//! ## Endpoint Structure
//!
//! - `GET /api/v1/instances` - List all DrasiLib instances
//! - `GET /api/v1/instances/{instanceId}/{collection}` - List the components
//!   of a collection: `sources`, `continuous-models`, `reactions`,
//!   `bootstrap-providers` or `services`
//! - `POST /api/v1/instances/{instanceId}/{collection}` - Create a component
//! - `GET`, `PUT`, `PATCH`, `DELETE /api/v1/instances/{instanceId}/{collection}/{id}` -
//!   Read, replace, update or remove a component
//! - `GET /api/v1/instances/{instanceId}/{collection}/{id}/status` - Its running state
//! - `POST /api/v1/instances/{instanceId}/{collection}/{id}/start` and `/stop` -
//!   Start or stop it
//! - `GET /api/v1/instances/{instanceId}/{collection}/{id}/events` and `/logs`
//!   (each also as `/stream`) - Its lifecycle events and logs
//!
//! Instance IDs are required for component operations. An empty Server remains
//! available through its health, instance-management, and plugin routes.

pub mod handlers;
pub mod openapi;
pub mod plugin_handlers;
pub mod routes;
pub(crate) mod telemetry_handlers;

pub use handlers::*;
pub use openapi::ApiDocV1;
pub use plugin_handlers::build_plugin_router;
pub use plugin_handlers::plugin_routes;
pub use routes::build_v1_router;
