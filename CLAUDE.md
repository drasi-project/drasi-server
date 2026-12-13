# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

## Repository Overview

This is the Drasi Server repository - a standalone server wrapper around DrasiLib that provides REST API, configuration management, and server lifecycle features for Microsoft's Drasi data processing system. Core functionality is provided by `drasi-lib` at `../drasi-core/lib/`. All Drasi dependencies use paths into the existing sibling `drasi-core` checkout, so local core edits are compiled directly without committing or fetching another revision.

## Development Commands

### Build and Run
- This branch uses path dependencies in the existing sibling Core checkout and requires Rust 1.95.0. `make prepare-build` checks the selected dependency origin without fetching another checkout; historical registry-release configurations are not this branch's default.
- Build: `cargo build`
- Build release: `cargo build --release`
- Cross-compile: `make build-cross TARGET=x86_64-pc-windows-gnu`
- Run server: `cargo run` or `cargo run -- --config config/server.yaml`
- Run with custom port: `cargo run -- --port 8080`
- Run with plugin verification disabled: `cargo run -- --skip-verification --config config/server.yaml`
- Run with UI disabled: `cargo run -- --disable-ui`
- Run with UI enabled (override config): `cargo run -- --enable-ui`
- Validate config (structure only): `cargo run -- validate --config config/server.yaml`
- Validate config (with plugins): `cargo run -- validate --config config/server.yaml --plugins-dir ./plugins`; it matches each definition (compatibility check point 1) with the host facts a start of that instance has: its `configurationStore`, `temporaryDirectory` and `predictableComponentIds`; each refused problem gives its location and the rule (`DefinitionIssue::rule`) that refuses it
- Check compilation: `cargo check`

### Plugin Loading
Plugins are loaded at runtime as cdylib shared libraries (`.so`/`.dylib`/`.dll`) from a `plugins/` directory next to the binary. Source/Reaction/Bootstrap SDK ABI 0.19.0 and independent native ComputationGraph ABI 0.2.0 coexist in the same host. Rebuild plugins against the selected local SDK; do not infer compatibility from an older crate version. Shared family discovery must verify candidates before opening any library; an invalid native declaration never falls back to the legacy ABI. Plugin building is managed by drasi-core, not this repository.

**Important: path dependencies do NOT rebuild plugins.** Plugins are separate shared libraries loaded at runtime and must be built separately. `scripts/plugin_origin.py` checks the locked Cargo graph: this branch's sibling SDK, host and FFI path dependencies select local mode, so use `make build-local-plugins` to rebuild plugins from the same sibling checkout. Do not assume registry-downloaded plugins (`autoInstallPlugins: true`) match a locally modified SDK.

- Build all plugins from local drasi-core (release): `make build-local-plugins`
- Build all plugins from local drasi-core (debug): `make build-local-plugins-debug`
- Build test-only plugins (mock, log, scriptfile): `make build-local-test-plugins`
- Download test plugins from OCI registry (no drasi-core needed): `make download-test-plugins`
- Check plugin origin without building: `python3 scripts/plugin_origin.py mode`
- Test the plugin origin/setup policy: `make test-tooling`

Trading's native `./start-demo.sh` defaults to local mode and requires the matched build from `examples/trading/build-local-plugins.sh`: the native query plugin, PostgreSQL/HTTP source and bootstrap libraries, and the existing SSE output adapter. The build generates the canonical native group from actual factory metadata and the app's query definitions; secret settings remain references. Startup checks source/binary fingerprints, starts an empty instance, and lets the app install its complete fixed-member group before live prices begin. It rejects registry fallback and never recreates configured slots. The ownership-checked Learning tutorial launcher runs this same application with isolated loopback ports and disposable data. Older registry-based devcontainer preparation alone is not the native Trading build. `scripts/install_plugins.py` still supports its separately reviewed registry groups; their historical versions do not describe the current local native ABI or factories. Python 3.11 or later is required. See `docs/main-runtime-integration.md` for provenance and upgrade boundaries.

A Continuous Query is a continuous model of kind `drasi.query/indexed`, from
the query plugin (`drasi-continuous-query`). Include it in local plugin
bundles. The RocksDB
index provider (`drasi.rocksdb/indexes`) is linked into the Server and
registered with every plugin registry it loads (`register_core_plugins`).

**Persistent-state upgrade:** all affected numeric groups, including ordinary integer and nested compound keys, need complete authoritative reconstruction of grouping/default state, lazy min/max sets, indexes and output together. The one-time source-rank configuration-hash rebootstrap and named MessagePack writer do not repair malformed old positional records. Strict errors remain visible. Do not delete user state, clear only output rows, or claim an automatic migration.

**Local directory plugin sources:** The `pluginRegistry` config field (and `--registry` CLI flag) accepts local filesystem paths in addition to OCI registry URLs. When a path is detected (e.g., `/path/to/plugins`, `./plugins`, `../drasi-core/target/debug/plugins`, `file:///opt/plugins`), the system scans the directory for plugin binaries instead of contacting an OCI registry. This is useful for development workflows where plugins are built locally. Detection is cross-platform: Unix absolute paths, relative paths (`./`, `../`), home-relative (`~/`), `file://` URIs, Windows drive letters, and UNC paths are all recognized as local directories.

### Testing
- Run all tests: `cargo test`
- Run all tests including plugin-dependent: `make test-all`
- Run unit tests only: `cargo test --lib`
- Run specific test: `cargo test test_name`
- Run integration tests: `cargo test --locked --tests`
- Run plugin smoke tests: `make test-smoke`
- Run with logging: `RUST_LOG=debug cargo test -- --nocapture`
- Run host-sdk integration tests: `cd ../drasi-core && cargo test -p drasi-host-sdk --test integration_test`

### Code Quality
- Format code: `cargo fmt`
- Run linter: `cargo clippy`
- Fix linter warnings: `cargo clippy --fix`

## Architecture

### DrasiServer Components (This Repository)

This repository contains only the server wrapper functionality:

1. **Server** (`src/server.rs`) - Main server implementation that wraps DrasiLib
2. **API** (`src/api/`) - REST API implementation with OpenAPI documentation
   - `v1/` - API version 1 handlers, routes, and OpenAPI spec
   - `v1/plugin_handlers.rs` - Plugin management API endpoints
   - `v1/handlers/definition_handlers.rs` - Export, apply, merge, preview, schema and the change journal
   - `v1/handlers/component_handlers.rs` - Component status, lifecycle, removal, events and logs
   - `shared/` - Error types and response types shared across versions
   - `shared/extractor.rs` - `ConfigBody<T>` request-body extractor (JSON/YAML content negotiation). New handlers that accept a config request body should use `ConfigBody<T>` rather than `axum::Json<T>` so JSON and YAML are accepted interchangeably. A definition body is read as YAML text, which JSON also is.
   - `version.rs` - API version constants and utilities
   - `models/` - Data Transfer Objects (DTOs) and Server-setting values
   - `mappings/` - Resolution of Server settings
3. **Builder** (`src/builder.rs`) - Builder pattern for server construction
   - **Instance host** (`src/instance_host.rs`) - Builds each hosted instance from its definition and the host objects of its run
4. **Main** (`src/main.rs`) - CLI entry point for standalone server
5. **Dynamic Loading** (`src/dynamic_loading.rs`) - Runtime plugin loading from shared libraries
6. **Plugin Operations** (`src/plugin_operations.rs`) - Shared plugin management service used by CLI, init, startup, and API
7. **Plugin Orchestrator** (`src/plugin_orchestrator.rs`) - Server-level plugin lifecycle coordination (load, install, track)
8. **Plugin Registry** (`src/plugin_registry.rs`) - Re-exports from host-sdk: mutable registry with `Arc<RwLock<PluginRegistry>>`

### Core Components (External Dependency)

The actual data processing functionality is provided by drasi-lib:

1. **Sources** - Data ingestion from various systems (PostgreSQL, HTTP, gRPC, etc.)
2. **Continuous models** - Components that keep state up to date from changes on their inputs; Continuous Queries (Cypher or GQL, with joins and bootstrap) are the common kind
3. **Reactions** - Automated responses to changes (webhooks, SSE, logging, etc.)
4. **ComputationGraph** - The only runtime, owning component nodes, pipes, and lifecycle
5. **Plugin adapters** - Bridge existing Source/Reaction implementations into graph nodes

### Data Flow Architecture

```
Source adapters → Graph pipes → Continuous model nodes → Graph pipes → Reaction adapters
        ↓                                ↓
 Bootstrap data                  Continuous model output
```

### Channel Communication

ComputationGraph owns dataflow and readiness. Existing source/reaction plugin
interfaces remain adapters, including their channel and subscription contracts.
The server must use DrasiLib's public graph-backed APIs, not construct a shadow
runtime graph or call removed managers.
Use the instance's `/runtime`, `/definition`, `/changes` and per-component
`/status` APIs for graph observability. A graph does not synthesize a
`__component_graph__` entry in the ordinary source catalog.

## Configuration

### Configuration File Support

Only Server-wide settings belong at the root. Each entry of `instances` is one
hosted DrasiLib instance, described by one graph definition: inline
(`definition`) or in a file (`definitionFile`), with the parameter values of the
run (`parameters`), its `temporaryDirectory`, an optional
`configurationStore` and `predictableComponentIds` (default `false`; passed to
`DrasiLibBuilder::with_predictable_component_ids` and to the `HostFacts` of
`validate`, never stored in the definition). Everything the graph does (components, stores, secret
stores, identity providers, defaults, instance settings) is in the definition;
do not add Server fields that restate it. An absent or empty list starts an
empty Server; do not synthesize a default instance or route component
operations to the first instance. ComputationGraph is unconditional; reject
obsolete fields (`executionMode`, the retired per-instance `id`, `sources`,
`queries`, `reactions`, `persistIndex`, `stateStore`, `computation`, ...) as
unknown fields.

```yaml
apiVersion: drasi.io/v1
host: "0.0.0.0"
port: 8080
logLevel: "info"
persistConfig: true

instances:
  - definition:
      version: 1
      instance: {id: my-server}
      sources:
        sensors:
          kind: drasi.standard/mock
          config: {dataType: {type: sensorReading}, intervalMs: 1000}
      continuousModels:
        high-temp:
          kind: drasi.query/indexed
          inputs: [sensors]
          config:
            query: MATCH (s:SensorReading) WHERE s.temperature > 75 RETURN s.sensor_id AS id
      reactions:
        log-temps:
          kind: drasi.standard/log
          inputs: [high-temp]
  - definitionFile: graphs/monitoring.yaml
    parameters: {THRESHOLD: 30}
```

`src/instance_host.rs` builds each instance: the plugin registry's factories,
its provider registry, the Host SDK's resource resolver, the parameters, the
temporary directory, the configuration store, and the definition, which
DrasiLib compiles and stores. The Server keeps no copy of the configuration and
no graph compiler of its own; a definition's problems are DrasiLib's.

The REST API requires `/api/v1/instances/{instanceId}/...` for every component
operation. No unscoped or first-instance component routes are registered.

### Configuration Persistence

DrasiLib's stored configuration is the only source of truth. With a
configuration store, the definition seeds the instance only once; without one,
it seeds every start. When `persistConfig` is on, `ConfigPersistence::save()`
exports each instance's current definition (`export_definition` with
`ExportOptions::authored_ids()`: normal form, `instance.id`, and only the
component and step IDs the author wrote) and writes it back where the instance's configuration names
it: inline, or to its `definitionFile`. References are written as stored; a
secret is never resolved into the file.

DrasiServer separates two independent concepts:

1. **Persistence** - Whether API changes are saved to the config file
2. **Read-Only Mode** - Whether API changes are allowed at all

**Persistence is enabled when** a config file is provided and writable and
`persistConfig: true` (default). **Read-Only mode is enabled ONLY when** the
config file is not writable: API mutations are then rejected.
`persistConfig: false` allows API mutations but does not save them.

### Builder-Based Configuration

`DrasiServerBuilder` builds instances programmatically. With a plugin registry,
every instance gets its factories, provider registry and the Host SDK's resource
resolver; the primary instance is seeded from a definition, and a program
supplies its application components:

```rust
use drasi_server::{DrasiServerBuilder, PluginRegistry};

let server = DrasiServerBuilder::new()
    .with_host_port("0.0.0.0", 8080)
    .with_plugin_registry(plugins)          // e.g. statically linked plugins
    .with_definition_yaml(definition_text)  // the primary instance's graph
    .with_application_component("input", constructor)
    .build()
    .await?;

server.run().await?;
```

`DrasiServer::prepare_with_plugin_registry` runs a configuration file with a
plugin registry the program populated instead of a plugins directory.

## Testing Approach

### Test Organization
- Unit tests: In module files or `src/*/tests.rs`; `src/test_support.rs` links the
  query, mock source and log reaction plugins statically and seeds instances from
  definitions with application sources the test feeds
- Server tests over definitions: `src/server/definition_tests.rs` (seeding,
  apply, preview and the journal through the REST API)
- Integration tests: `tests/*.rs`; `tests/example_configs_validation_test.rs`
  finds every example configuration and compiles each instance's definition
  against the plugins it names (every drasi-core plugin is linked into it);
  the move-a-wall and GPU cluster lab examples' own tests compile the
  definitions that name their plugins
- End-to-end tests: Files ending with `_e2e_test.rs`

### Running Tests
- Always run `cargo test` before committing
- Use `make test-all` for comprehensive testing; it prepares matching plugins and also runs ignored and E2E tests
- Check specific functionality with targeted tests

## API Endpoints

The server exposes a versioned REST API on port 8080 by default. All API endpoints use URL-based versioning with the `/api/v1/` prefix.

### API Versioning

- `GET /health` - Health check (unversioned operational endpoint): `200` once the instances have started, `503` `starting` while the rest of the API already serves
- `GET /api/versions` - List available API versions
- `GET /api/v1/openapi.json` - OpenAPI specification for v1
- `GET /api/v1/docs/` - Interactive Swagger UI documentation

### Instance Management

- `GET /api/v1/instances` - List the hosted instances
- `POST /api/v1/instances` - Create and start an instance; the body is an `instances` entry
- `GET /api/v1/instances/{instanceId}/runtime` - Whether the instance runs, its revision, convergence and each component's status

### Definitions

- `GET /api/v1/instances/{instanceId}/definition` - Export (`?exact=true`; `Accept: application/yaml` for YAML)
- `PUT /api/v1/instances/{instanceId}/definition` - Apply (`?mode=replace|merge&requestId=&expectedRevision=&retire=&replace=&restart=`; `replace` and `restart` name components and repeat once per name, read by `ApplyQuery::from_pairs`); returns the receipt and the recorded change
- `POST /api/v1/instances/{instanceId}/definition/preview` - The change an apply would make
- `GET /api/v1/instances/{instanceId}/definition/schema` - The definition schema of the registered kinds
- `GET /api/v1/instances/{instanceId}/changes?after=N` - The journal of configuration changes
- `POST /api/v1/instances/{instanceId}/clone` - Merge another instance's definition into this one

### Components (Instance-Specific)

Each component type has a collection: `sources`, `continuous-models` (every
continuous model, Continuous Queries included), `reactions`,
`bootstrap-providers` and `services` (`src/api/v1/handlers/entry_handlers.rs`). Each has list, `POST`
create, get, `PUT` replace, `PATCH` (JSON merge patch), `DELETE` and
`{name}/status`. A component's body is its definition entry with its `name`.
Create, replace and update merge that one entry (`ApplyMode::Merge`); a
removal applies the exported definition without it (`ApplyMode::Replace`) at
the revision it was exported from. Every edit takes `requestId` and
`expectedRevision`, a removal `retire=true`, a create, replace or update
`replace=true` or `restart=true` (the directive names the component), and
returns the revision and the change. A removal deletes the component with everything it holds. Every collection
also has `start`, `stop`, `events`, `events/stream`, `logs`, `logs/stream`
(`src/api/v1/handlers/component_handlers.rs`). DrasiLib starts and stops
sources, continuous models and reactions; a bootstrap provider's or service's
`start` and `stop` answer `OPERATION_NOT_SUPPORTED` (501), and their events and
logs are read by the component's ID. A missing component of any type is a 404
(`SOURCE_NOT_FOUND`, `CONTINUOUS_MODEL_NOT_FOUND`, `REACTION_NOT_FOUND`,
otherwise `COMPONENT_NOT_FOUND`). Sources have `push`, a proxy to a
`drasi.network/http-source` listener (`source_push.rs`). Refused bodies
return `issues`, each at its location in the definition. The Server serves no
continuous model results: a client reads them from a reaction (for a browser or program,
a `drasi.network/sse-reaction` and its `/events` and `/snapshot/{alias}`
routes).

### Live views (Instance-Specific)

- `GET /api/v1/instances/{instanceId}/live/{name}/events` - Opens a view of a component and relays the event stream of the Server's own live-view reaction for it
- `GET /api/v1/instances/{instanceId}/live/{name}/snapshot` - The component's current rows, relayed from the same reaction

`src/live_view.rs` keeps one SSE reaction per instance, `drasi-server.live-view`,
a host-owned component (DrasiLib `apply_host_change`, owner `drasi-server`,
declared with `with_host_owner` in `src/instance_host.rs`): it is never in the
definition or its export, and names beginning with `drasi-server.` are refused
in a definition. Its inputs are the components with an open view; an input goes
a few seconds after its last view closes, and the reaction once no view is
open (an SSE reaction reads at least one input). It listens on loopback only and
requires a token, new at every start (`InstanceHost::live_view_token`), held by
the Server's own `kind: application` secret store `drasi-server.live-view-secrets`
(also host-owned, supplied to every instance's resolver); the relay
(`src/api/v1/handlers/live_view_handlers.rs`) presents it and is the only way a
browser reaches the reaction. Each change of its inputs recreates it (CW-94), which ends every
open stream; clients reconnect and reload the snapshot.

### Plugin Management (Server-Wide)

Plugin endpoints are server-wide (not per-instance) since plugins are shared across all instances:
- `GET /api/v1/plugins` - List all loaded plugins with status
- `GET /api/v1/plugins/{pluginId}` - Get plugin details
- `POST /api/v1/plugins/load` - Load a plugin from disk
- `POST /api/v1/plugins/install` - Install from remote OCI registry
- `GET /api/v1/plugins/kinds` - List every registered kind, grouped by the definition section its entries are written in, with its four capability lists (`provides`, `mayProvide`, `requires`, `mayRequire`)
- `GET /api/v1/plugins/kinds/{kind}/schema` - Get the `config` schema of a component kind

## Important Patterns

### Error Handling

Drasi Server uses a three-layer error pattern aligned with drasi-lib:

**Layer 1 — HTTP handlers → `ErrorResponse`:**
All API error responses use `ErrorResponse` from `src/api/shared/error.rs`, which implements
`IntoResponse` to automatically set the HTTP status code and serialize a structured
`{code, message, details?, issues?}` JSON body; `issues` locates each problem of a refused definition or component, and names the compatibility rule (`rule`) of a problem one refuses. Handlers return `Result<Json<ApiResponse<T>>, ErrorResponse>`.

```rust
// Good: handler returns ErrorResponse on failure
Err(ErrorResponse::new(error_codes::SOURCE_NOT_FOUND, "Source 'x' not found"))

// Good: convert DrasiError to ErrorResponse automatically
Err(ErrorResponse::from(drasi_error))

// Bad: DO NOT return bare StatusCode without body
Err(StatusCode::NOT_FOUND)  // ← No error body!

// Bad: DO NOT return 200 OK with error in body
Ok(Json(ApiResponse::error("something failed")))  // ← Wrong status code!
```

**Layer 2 — Server services → `anyhow::Result`:**
Internal modules (server.rs, persistence.rs, instance_host.rs, plugin_orchestrator.rs, config/)
use `anyhow::Result` with `.context()` for rich error chains. These convert to `ErrorResponse`
at the handler boundary via `From<anyhow::Error>`.

**Layer 3 — drasi-lib → `DrasiError`:**
Calls to `DrasiLib` return `DrasiError` which converts to `ErrorResponse` via `From<DrasiError>`
with proper status code mapping (ComponentNotFound → 404, AlreadyExists → 409, etc.).

**Error codes** are defined in `src/api/shared/error.rs::error_codes` module. Use existing codes
or add new ones — never use ad-hoc string error codes.

**Rules for contributors:**
- Never return bare `Err(StatusCode::...)` from handlers — always use `ErrorResponse`
- Never return `Ok(Json(ApiResponse::error(...)))` — errors must have proper HTTP status codes
- Use `ErrorResponse::from(drasi_error)` to convert DrasiLib errors
- Use `anyhow::Result` with `.context()` in internal/service modules
- Add new error codes to `error_codes` module when needed
- **Never embed raw underlying error strings in `ErrorResponse.message`.** The
  `message` field is a high-level human-readable description of the failure.
  Underlying technical errors (`e.to_string()`, file paths, `DrasiError`
  internals) belong in `ErrorDetail::technical_details`.

**Persistence failures:** After an accepted change, handlers write the Server
configuration back. A failed write does not undo the change: apply and clone
report it in the response's `writeBackError`; removal and instance creation
return `PERSISTENCE_FAILED` (HTTP 500) with the underlying error in
`ErrorDetail::technical_details`.

### Async/Await
- All I/O operations are async using Tokio
- Components run in separate Tokio tasks
- Channel communication is async

### State Management
- Components track their status (Stopped/Starting/Running/Stopping/Failed)
- Plugins track their lifecycle (Loaded/Active/Failed)
- Plugin registry uses `Arc<RwLock<PluginRegistry>>` for concurrent read/write access
- Configuration persisted to YAML files (when persistence enabled)
- In-memory state for active components
- An accepted apply acknowledges the stored configuration, not readiness; the
  running graph then converges on it.

### Logging Conventions

**Use log macros for operational logging:**
- `error!()` - For errors that require attention
- `warn!()` - For warnings and non-fatal issues
- `info!()` - For important operational information
- `debug!()` - For detailed debugging information

**When to use `println!`:**
- CLI help output and usage messages
- Setup scripts (like `basic_setup.rs`)
- Direct user interaction in binaries
- Server startup banners in `main.rs` and `server.rs` (user-facing CLI output)

**Never use `println!` for:**
- Operational logging in library code
- Error messages
- Debugging output
- Progress updates

**Example:**
```rust
// Good: Use log macros for operational logging
info!("Server starting on port {}", port);
warn!("Config file not found, using defaults");
error!("Failed to connect to database: {}", err);
debug!("Processing message: {:?}", msg);

// Good: Use println! for CLI user output
println!("Starting Drasi Server");
println!("  API Port: {}", port);

// Bad: Don't use println! for operational logging
// println!("Error: Connection failed"); // Use error!() instead
// println!("Debug: Processing message"); // Use debug!() instead
```

## Library Usage

See [Builder-Based Configuration](#builder-based-configuration).

## Dependencies

### Core Dependencies
- Rust edition 2021 minimum
- `drasi-lib` - Sibling path dependency at `../drasi-core/lib/`
- Tokio for async runtime
- Axum for HTTP server
- Serde for serialization
- Utoipa for OpenAPI documentation

### Important Notes
- The core functionality is provided by the external `drasi-lib` library
- Plugins use the `cdylib` crate-type and export the plugin ABI (`drasi_plugin_metadata` / `drasi_plugin_entry`)
- Plugins are loaded as cdylib `.so`/`.dylib`/`.dll` files at runtime via `drasi-host-sdk`
- Plugin metadata validation checks the plugin ABI version and the target triple at load time
- All data processing logic resides in drasi-lib
- This repository focuses on API and server lifecycle management
- Plugin signature verification is enabled by default (`verifyPlugins: true` in config). Use `--skip-verification` CLI flag or `verifyPlugins: false` to disable. Uses Sigstore/cosign keyless verification against the Rekor transparency log.
- **Plugin lifecycle management**: Plugins can be loaded and installed at runtime via the `/api/v1/plugins/` API. Dynamic upgrade/replacement of a running plugin is not currently supported — restart the server to replace a plugin.
- **Plugin registry is mutable**: Uses `Arc<RwLock<PluginRegistry>>` — shared types (PluginRegistry, PluginLockfile, PluginLifecycleManager, PluginWatcher) live in `drasi-host-sdk`, re-exported by this repo
- **Shared plugin operations**: `PluginOperations` in `src/plugin_operations.rs` provides the single source of truth for plugin management used by CLI, init, startup, and API
