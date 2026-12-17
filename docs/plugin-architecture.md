# Drasi Plugin Architecture

This document describes the plugin system architecture for Drasi Server, covering both
the static (builtin) and dynamic (cdylib) plugin loading approaches.

## Overview

Drasi Server always registers a small set of core descriptors and loads other
plugins dynamically. It has no `builtin-plugins` / `dynamic-plugins` engine or
server build selector. Two independent dynamic ABI families share one host:

| Family | ABI | Entry points |
|--------|-----|--------------|
| Source / Reaction / Bootstrap (and existing provider descriptors) | `0.19.0`; a plugin must report the host's major.minor | `drasi_plugin_metadata`, `drasi_plugin_init` |
| Native ComputationGraph factories | `0.1.0`; before 1.0 a plugin must report the host's major and minor | `drasi_computation_plugin_metadata`, `drasi_computation_plugin_entry` |

Each producer enables its own `dynamic-plugin` feature. Legacy `export_plugin!`
and native `export_computation_plugin!` are separate contracts; native plugins do
not implement Source/Reaction just to cross the boundary. Both run on the same
ComputationGraph runtime, with no fallback engine or runtime selector.

## Architecture Diagram

```
┌──────────────────────────────────────────────────────────────────┐
│                      drasi-server (host binary)                  │
│                                                                  │
│  API routes, config persistence, OpenAPI spec, server lifecycle  │
│  Uses DrasiLib for query processing                              │
│                                                                  │
│  Plugin families:                                                │
│  • Legacy Source/Reaction/Bootstrap ABI 0.19                     │
│  • Independent native ComputationGraph ABI 0.1                   │
├──────────────────────────────────────────────────────────────────┤
│                      drasi-host-sdk (library crate)              │
│                                                                  │
│  ┌──────────────────┐  ┌──────────────────────────────────────┐  │
│  │  PluginLoader    │  │  Proxy wrappers (impl DrasiLib traits)│  │
│  │                  │  │                                      │  │
│  │  load .so/.dll   │  │  SourceProxy       (wraps vtable)    │  │
│  │  validate meta   │  │  ReactionProxy     (wraps vtable)    │  │
│  │  call init()     │  │  SourcePluginProxy (wraps factory)   │  │
│  └──────────────────┘  └──────────────────────────────────────┘  │
│                                                                  │
│  ┌──────────────────────────────────────────────────────────┐    │
│  │  Callbacks: host_log_callback, host_lifecycle_callback   │    │
│  │  State store vtable construction (host → plugin)         │    │
│  │  Schema merging: plugin JSON → utoipa OpenAPI schemas     │    │
│  └──────────────────────────────────────────────────────────┘    │
└──────────────────────────────────────────────────────────────────┘
                ↕ stable C ABI (#[repr(C)] vtables)
                ↕ opaque pointers for rich Rust types
┌──────────────────┐ ┌──────────────────┐ ┌──────────────────┐
│ libdrasi_source  │ │ libdrasi_react   │ │ libdrasi_boot    │
│ _mock.so (cdylib)│ │ _log.so (cdylib) │ │ _pg.so (cdylib)  │
│                  │ │                  │ │                  │
│ Own tokio runtime│ │ Own tokio runtime│ │ Own tokio runtime│
│ Own deps (serde, │ │ Own deps (serde, │ │ Own deps (serde, │
│  tracing, etc.)  │ │  tracing, etc.)  │ │  tracing, etc.)  │
│                  │ │                  │ │                  │
│ drasi_plugin_    │ │ drasi_plugin_    │ │ drasi_plugin_    │
│ init() → Reg     │ │ init() → Reg     │ │ init() → Reg     │
└──────────────────┘ └──────────────────┘ └──────────────────┘
```

## Crate Responsibilities

| Crate | Location | Role |
|-------|----------|------|
| `drasi-plugin-sdk` | `drasi-core/components/plugin-sdk` | Plugin-side SDK: FFI types, vtables, `export_plugin!` macro, vtable generation, FfiLogger, FfiStateStoreProxy |
| `drasi-computation-plugin-abi` | `drasi-core/components/computation-plugin-abi` | Independent native ABI 0.1.0 C layouts and version headers |
| `drasi-computation-plugin-sdk` | `drasi-core/components/computation-plugin-sdk` | Native factory metadata, wire serialization, producer-owned handles and export macro |
| `drasi-host-sdk` | `drasi-core/components/host-sdk` | Host-side SDK: `PluginLoader`, proxy types (impl Source/Reaction/SourcePlugin), callback wiring, schema merging |
| `drasi-server` | `drasi-server/` | Application: REST API, config persistence, OpenAPI spec, server lifecycle — uses `drasi-host-sdk` for dynamic loading |
| `drasi-lib` | `drasi-core/lib/` | Core processing: query engine, routers, channels — no FFI awareness |
| `drasi-core` | `drasi-core/core/` | Core types: Element, SourceChange, QueryResult — crosses FFI as opaque pointers |

## Plugin Types

Ordinary components retain their existing descriptor contracts:

### Source Plugins
Ingest data from external systems (PostgreSQL, HTTP, gRPC, etc.) and emit `SourceChange` events.

**Trait**: `drasi_lib::sources::Source`
**Descriptor**: `drasi_plugin_sdk::descriptor::SourcePluginDescriptor`

### Reaction Plugins
Consume query results and take actions (webhooks, SSE, logging, etc.).

**Trait**: `drasi_lib::reactions::Reaction`
**Descriptor**: `drasi_plugin_sdk::descriptor::ReactionPluginDescriptor`

### Bootstrap Plugins
Provide initial data snapshots to populate queries when sources are connected.

**Trait**: `drasi_lib::bootstrap::BootstrapProvider`
**Descriptor**: `drasi_plugin_sdk::descriptor::BootstrapPluginDescriptor`

### Plugins and the instances that use them

Every plugin registers factories with the Server's plugin registry: component
factories (sources, bootstrap providers, continuous models, reactions, services) and
provider factories (stores, secret stores, identity providers). Each instance
the Server hosts is described by one graph definition. A definition names each
component's and store's factory by its `kind`; DrasiLib compiles the definition
against the registered factories and provider factories, generates the resource
entries the factories declare, and stores the result. The Host SDK's resolver
(`HostManagementResources`) turns each entry into a live resource. The Server
writes no wiring and keeps no compiler of its own (`src/instance_host.rs`).

The RocksDB state store (`drasi.state-store/rocksdb`) and DrasiLib's built-in
bridge (`drasi.source/bridge` and `drasi.reaction/bridge`, from `drasi-bridge`)
are linked into the Server and registered with the registry before the plugins
directory is loaded. The bridge is internal infrastructure, not a plugin: no
plugin library provides its kinds.

An instance's configuration changes only through DrasiLib: an apply, a merge, a
removal or another edit is diffed, recorded in the instance's journal and then
reconciled (`/api/v1/instances/{instanceId}/definition` and
`/api/v1/instances/{instanceId}/changes`). With a `configurationStore`, the
definition in the Server configuration seeds the instance once; afterwards the
store is authoritative.

## How Dynamic Plugin Loading Works

### Loading Sequence

```
1. Server verifies signatures and local integrity, producing an exact filename allowlist
   ↓
2. PluginLoader scans plugin directory for matching .so/.dylib/.dll files
   ↓
3. For each plugin file:
   a. Only an allowed candidate may reach dlopen()
   b. Explicit family dispatch: native symbols use native ABI 0.1; invalid/partial
      native declarations fail without invoking a legacy initializer
   c. For legacy plugins, use the ordinary ABI 0.19 flow:
      Resolve drasi_plugin_metadata() → PluginMetadata
      Reject missing or null metadata before initialization
      Validate SDK version (major.minor must match host) and target triple
      Resolve drasi_plugin_init() → FfiPluginRegistration
      Call init → plugin initializes its tokio runtime, installs FfiLogger
      Wire log and lifecycle callbacks
      Extract descriptor vtables into proxy types
   ↓
4. Register proxy types into PluginRegistry
   ↓
5. Host uses descriptors to create instances on demand:
   descriptor.create_source(id, config_json, auto_start) → SourceProxy
```

### Plugin Entry Points

Legacy cdylib plugins export these symbols (additional callback symbols may exist):

```rust
// Returns version/compatibility metadata after the binary has been trusted
#[no_mangle]
pub extern "C" fn drasi_plugin_metadata() -> *const PluginMetadata

// Initializes the plugin and returns descriptor factories
#[no_mangle]
pub extern "C" fn drasi_plugin_init() -> *mut FfiPluginRegistration
```

### Version Validation

| Field | Check | Severity | Rationale |
|-------|-------|----------|-----------|
| `sdk_version` | Major.minor match | **REJECT** | `#[repr(C)]` layout changes are breaking |
| `target_triple` | Exact match | **REJECT** | Cannot load x86_64 `.so` on aarch64 |
| `plugin_version` | Log only | **INFO** | Plugin's own version — no compatibility constraint |

The Server API (`GET /api/v1/plugins`) reports three different versions:

| JSON field | Meaning |
|------------|---------|
| `pluginVersion` | The plugin's package version, read from the loaded library's metadata |
| `kinds[].configVersion` | The configuration format for a plugin kind, from `config_version()` |
| `sdkVersion` | The plugin/host interface compatibility version, not the Cargo package version of `drasi-plugin-sdk` |

For native plugins, `sdkVersion` records the independent native ABI (`0.1.0`).
The native manifest also exposes its wire version. Current native plugins use
wire version 1 (binary computation envelopes and bulk MessagePack buffers).
Build native plugins and the host from matching sources; unknown wire versions
are rejected. Legacy plugins must report ordinary ABI 0.19 (any patch); every
other major.minor, unknown future contracts, malformed/missing metadata and wrong
targets are rejected before initialization.
Provider key-list errors remain explicit, and bootstrap subscription settings and
context properties are forwarded.
Loading compatibility and storage durability do not establish end-to-end recovery.
Header/ABI/wire compatibility
is checked independently of the legacy SDK; absent legacy-only version fields
remain empty, never synthesized.
Local auto-install resolutions retain declared `abi_family` and `abi_version`
from embedded metadata, irrespective of the binary's filename. The current
`plugins.lock` format does not carry these declarations, so lockfile-only
resolutions leave them unknown; family validation still occurs when loading.

Runtime load, install, and filesystem watching share verification and family
dispatch. Verification-enabled loading fails closed when a candidate is not
verifiable. Runtime installation refuses to overwrite an existing plugin binary;
replacing loaded code requires a server restart. Both ABI families keep their
libraries pinned; there is no hot unloading.

Startup and runtime loading both retain the package version. Source and reaction
metadata also use it for `pluginVersion`. If the package version is unavailable,
the plugin listing uses an empty string and component metadata omits
`pluginVersion`; neither substitutes the configuration-format version.

For matching local Server and plugin builds on the ComputationGraph branch, see
[ComputationGraph development](../README.md#computationgraph-development).

## FFI Boundary Design

The opaque Rust object examples below describe the **legacy ABI only**. Native
ComputationGraph ABI 0.1.0 uses serialized wire data and opaque producer-owned
handles. It does not exchange Rust trait objects, futures, allocators, or native
`SourceChange` memory layouts between independently built libraries.

### Opaque Pointer Pattern

Rich Rust types cross the FFI boundary as opaque `*mut c_void` pointers inside
`#[repr(C)]` envelope structs. Both the plugin and host statically link `drasi-core`,
so the memory layout of types like `SourceChange`, `Element`, and `QueryResult` is
identical (validated via version metadata).

```rust
// Plugin creates a SourceChange (rich Rust type)
let change = SourceChange::new(/* ... */);

// SDK wraps it in an FFI envelope
#[repr(C)]
struct FfiSourceEvent {
    opaque: *mut c_void,       // Box<SourceChange>
    source_id: FfiStr,         // borrows from opaque
    op: FfiChangeOp,           // Insert/Update/Delete
    drop_fn: extern "C" fn(*mut c_void),
}

// Host reads the opaque pointer as &SourceChange (zero-copy)
let source_change = unsafe { &*(ffi_event.opaque as *const SourceChange) };
```

### Vtable Pattern

Component interactions use `#[repr(C)]` vtable structs (tables of function pointers):

```rust
#[repr(C)]
pub struct SourceVtable {
    pub state: *mut c_void,           // Plugin's concrete state
    pub id_fn: extern "C" fn(*const c_void) -> FfiStr,
    pub start_fn: extern "C" fn(*mut c_void) -> FfiResult,
    pub stop_fn: extern "C" fn(*mut c_void) -> FfiResult,
    pub status_fn: extern "C" fn(*const c_void) -> FfiComponentStatus,
    pub subscribe_fn: extern "C" fn(...) -> *mut FfiSubscriptionResponse,
    pub drop_fn: extern "C" fn(*mut c_void),
    // ... more methods
}
```

The host wraps each vtable in a proxy type that implements the real DrasiLib trait:

```rust
// Host-side proxy (in drasi-host-sdk)
impl Source for SourceProxy {
    async fn start(&self) -> Result<()> {
        let result = (self.vtable.start_fn)(self.vtable.state);
        result.into_result()
    }
    // ...
}
```

### Reverse Vtables (Host → Plugin)

Some services flow from host to plugin:

- **StateStoreProvider**: Host owns the state store, plugins access it via `StateStoreVtable`
- **BootstrapProvider**: Bootstrap plugin A → host → source plugin B (mediated via `BootstrapProviderVtable`)

The host builds a vtable from its own trait implementation and passes it to the plugin,
which wraps it in a local proxy (`FfiStateStoreProxy`, `FfiBootstrapProviderProxy`).

## Runtime Model

### Multiple Tokio Runtimes

Each cdylib plugin runs its own tokio runtime, initialized during `drasi_plugin_init()`.
The host also has its own runtime. This means:

- No tokio version coupling between host and plugins
- No shared thread pools
- Plugins can use any tokio features independently
- ~20µs FFI overhead per async call (negligible)

### Async → Sync Bridge

DrasiLib traits have async methods, but FFI vtable functions must be `extern "C"` (sync).
The SDK bridges this with `std::thread::spawn` + `block_on`:

```
Host calls vtable.start_fn(state)
  → Plugin spawns OS thread
  → OS thread calls runtime.block_on(source.start())
  → Async work completes on plugin's tokio runtime
  → OS thread returns FfiResult
  → Host receives result
```

This avoids nesting tokio runtimes (which would panic) by running `block_on` on a fresh
OS thread.

## Logging and Tracing

### Plugin → Host Log Bridge

Plugins use standard `log::info!()` / `log::error!()` macros. The `export_plugin!` macro
installs an `FfiLogger` that forwards all log records to the host via a callback:

```
Plugin: log::info!("connected")
  → FfiLogger.log(record)
  → Serialize to FfiLogEntry { level, plugin_id, message }
  → Call host_log_callback(entry_ptr)
  → Host: log::log!(level, "[plugin:{}] {}", id, message)
```

The `tracing` crate's `log` feature causes tracing events to fall back to `log` records
when no tracing subscriber is set in the plugin's cdylib, so both logging frameworks work.

## Plugin Development Guide

### Creating a New Source Plugin

1. **Create crate** with `crate-type = ["lib", "cdylib"]`:

```toml
# Cargo.toml
[package]
name = "drasi-source-mydb"

[lib]
crate-type = ["lib", "cdylib"]

[features]
dynamic-plugin = []

[dependencies]
drasi-lib = { workspace = true }
drasi-plugin-sdk = { workspace = true }
# ... your deps
```

2. **Implement the Source trait** (same code for static and dynamic). The
   trait is `drasi_lib::sources::Source`, defined in
   `drasi-core/lib/src/sources/traits.rs`. This sketch implements every
   required method, delegates shared work to `SourceBase` and overrides some of
   the methods that have defaults:

```rust
use std::collections::HashMap;

use anyhow::Result;
use async_trait::async_trait;
use drasi_lib::bootstrap::BootstrapProvider;
use drasi_lib::channels::{ComponentStatus, SubscriptionResponse};
use drasi_lib::config::SourceSubscriptionSettings;
use drasi_lib::context::SourceRuntimeContext;
use drasi_lib::sources::{Source, SourceBase, SourceBaseParams};
use drasi_lib::ComponentId;

pub struct MyDbSource {
    base: SourceBase,
    config: MyDbConfig,
}

impl MyDbSource {
    pub fn new(id: ComponentId, config: MyDbConfig, auto_start: bool) -> Result<Self> {
        let params = SourceBaseParams::new(id).with_auto_start(auto_start);
        Ok(Self { base: SourceBase::new(params)?, config })
    }
}

#[async_trait]
impl Source for MyDbSource {
    // Required methods
    fn id(&self) -> &ComponentId { &self.base.id }
    fn type_name(&self) -> &str { "mydb" }
    fn properties(&self) -> HashMap<String, serde_json::Value> {
        todo!("Return every configuration property, including secrets")
    }
    async fn status(&self) -> ComponentStatus { self.base.get_status().await }
    async fn subscribe(&self, settings: SourceSubscriptionSettings)
        -> Result<SubscriptionResponse> {
        self.base.subscribe_with_bootstrap(&settings, "mydb").await
    }
    fn as_any(&self) -> &dyn std::any::Any { self }
    async fn bind_runtime_context(&self, context: SourceRuntimeContext) {
        self.base.bind_runtime_context(context).await;
    }

    // Overrides of methods with default implementations
    fn auto_start(&self) -> bool { self.base.get_auto_start() }
    async fn start(&self) -> Result<()> { todo!("Connect and publish changes") }
    async fn stop(&self) -> Result<()> {
        // Signals and joins the worker task, clears dispatchers and sets Stopped
        self.base.stop_common().await
    }
    // Lets the server attach a configured bootstrap provider
    async fn set_bootstrap_provider(&self, provider: Box<dyn BootstrapProvider + 'static>) {
        self.base.set_bootstrap_provider(provider).await;
    }
}
```

3. **Implement the descriptor** (factory + config schema):

```rust
use async_trait::async_trait;
use drasi_lib::sources::Source;
use drasi_lib::ComponentId;
use drasi_plugin_sdk::descriptor::SourcePluginDescriptor;
use serde_json::Value;

pub struct MyDbSourceDescriptor;

#[async_trait]
impl SourcePluginDescriptor for MyDbSourceDescriptor {
    fn kind(&self) -> &str { "mydb" }
    fn config_version(&self) -> &str { "1.0.0" }
    fn config_schema_name(&self) -> &str { "source.mydb.MyDbSourceConfig" }
    fn config_schema_json(&self) -> String {
        todo!("Serialize the DTO's utoipa schemas as a JSON map")
    }
    async fn create_source(&self, id: &ComponentId, config_json: &Value, auto_start: bool)
        -> anyhow::Result<Box<dyn Source>> {
        let config: MyDbConfig = serde_json::from_value(config_json.clone())?;
        Ok(Box::new(MyDbSource::new(id.clone(), config, auto_start)?))
    }
}
```

4. **Register with `export_plugin!`**:

```rust
#[cfg(feature = "dynamic-plugin")]
drasi_plugin_sdk::export_plugin!(
    plugin_id = "mydb-source",
    core_version = env!("CARGO_PKG_VERSION"),
    lib_version = env!("CARGO_PKG_VERSION"),
    plugin_version = env!("CARGO_PKG_VERSION"),
    source_descriptors = [MyDbSourceDescriptor],
    reaction_descriptors = [],
    bootstrap_descriptors = [],
);
```

5. **Build**:

```sh
cargo build --lib -p drasi-source-mydb --features drasi-source-mydb/dynamic-plugin
```

### Creating a Reaction Plugin

Same pattern as source, but implement the `Reaction` trait
(`drasi-core/lib/src/reactions/traits.rs`) and `ReactionPluginDescriptor`. The
host subscribes to the reaction's query inputs and forwards each result to
`enqueue_query_result`, whose default discards it:

```rust
use std::collections::HashMap;

use anyhow::Result;
use async_trait::async_trait;
use drasi_lib::channels::{ComponentStatus, QueryResult};
use drasi_lib::config::ComponentReference;
use drasi_lib::context::ReactionRuntimeContext;
use drasi_lib::reactions::{Reaction, ReactionBase};
use drasi_lib::ComponentId;
use drasi_plugin_sdk::descriptor::ReactionPluginDescriptor;
use serde_json::Value;

pub struct MyReaction {
    base: ReactionBase,
}

#[async_trait]
impl Reaction for MyReaction {
    fn id(&self) -> &ComponentId { &self.base.id }
    fn type_name(&self) -> &str { "myreaction" }
    fn properties(&self) -> HashMap<String, Value> {
        todo!("Return every configuration property, including secrets")
    }
    fn query_inputs(&self) -> Vec<ComponentReference> { self.base.queries.clone() }
    async fn bind_runtime_context(&self, context: ReactionRuntimeContext) {
        self.base.bind_runtime_context(context).await;
    }
    async fn status(&self) -> ComponentStatus { self.base.get_status().await }
    async fn enqueue_query_result(&self, result: QueryResult) -> Result<()> {
        self.base.enqueue_query_result(result).await
    }
    async fn start(&self) -> Result<()> { todo!("Start the processing loop") }
    async fn stop(&self) -> Result<()> { self.base.stop_common().await }
}

pub struct MyReactionDescriptor;

#[async_trait]
impl ReactionPluginDescriptor for MyReactionDescriptor {
    fn kind(&self) -> &str { "myreaction" }
    // config_version, config_schema_name and config_schema_json as for sources
    async fn create_reaction(&self, id: &ComponentId, query_inputs: Vec<ComponentReference>,
        config_json: &Value, auto_start: bool) -> anyhow::Result<Box<dyn Reaction>> {
        // ...
    }
}
```

## OpenAPI Schema Flow

Plugin DTOs serve double duty: serde deserialization AND OpenAPI schema generation.
The schema crosses the FFI boundary as a JSON string.

```
Plugin                              Host
──────                              ────
#[derive(utoipa::ToSchema)]
struct MyConfig { ... }
        ↓
config_schema_json() → JSON string  →  Parse JSON
                                        ↓
                                    Merge into global OpenAPI spec
                                        ↓
                                    Build OneOf union of all plugin configs
                                        ↓
                                    /api/v1/openapi.json
```

## Build System

<a id="static-build-default"></a>

### Server build

```sh
cargo build --locked              # debug
cargo build --locked --release    # release
```

The server binary links its core descriptors, its index, state-store and WAL
backends, and DrasiLib's built-in bridge source and reaction; it loads
every other plugin as a shared library at runtime. It has no `builtin-plugins`
or `dynamic-plugins` Cargo feature.

<a id="dynamic-build"></a>

### Plugin build

Build plugins from the sibling drasi-core checkout that supplies the server's
SDKs, so that plugin and host ABIs match:

```sh
make build-local-plugins          # all plugins (release) into target/release/plugins/
make build-local-plugins-debug    # all plugins (debug) into target/debug/plugins/
make build-local-test-plugins     # test bundle, including the native query plugin
```

drasi-core's `xtask build-plugins` groups plugins into dependency-safe Cargo
batches: plugins connected by a dependency build in separate invocations, so
feature unification cannot make one plugin export another's FFI entry points.

### Testing

```sh
cargo test --locked                               # non-ignored tests (make test)
cargo test --locked --test error_resilience_test

# Prepare matching plugins, then run every test, including ignored/E2E tests
make test-all

# Host-SDK integration tests (requires pre-built cdylib plugins)
cd ../drasi-core && cargo test -p drasi-host-sdk --test integration_test

# Smoke tests (builds and runs server with all plugins)
make test-smoke
```

## FAQ

### Why cdylib instead of dylib?

The original `dylib` approach required:
- Identical Rust compiler version (symbol hashes must match)
- Shared runtime loaded with `RTLD_GLOBAL`
- Single-invocation build (to prevent symbol hash mismatches)
- `libstd-*.so` copying alongside plugins

The `cdylib` approach eliminates all of these constraints. Each plugin is fully
self-contained with a stable C ABI boundary.

### Can plugins use different tokio versions?

Yes. Each cdylib plugin statically links its own tokio. The host and plugins can
use different tokio versions as long as the DrasiLib trait types (which cross as
opaque pointers) remain layout-compatible (validated via version metadata).

### What happens if a plugin panics?

All FFI entry points are wrapped in `std::panic::catch_unwind` by the `export_plugin!`
macro. A panic in a plugin is caught and converted to an `FfiResult::Err` — the host
receives an error message instead of undefined behavior.

### Can I debug plugins?

Yes. Since cdylib plugins are standard shared libraries, you can:
- Use `RUST_LOG=debug` for log output
- Attach gdb/lldb to the host process (plugin code is in the .so)
- Use `nm -D plugin.so` to verify exported symbols
- Use `ldd plugin.so` to check dependencies

### How do I test a plugin in isolation?

Plugins implement the same DrasiLib traits for both static and dynamic builds.
Write unit tests against the trait implementation directly (no FFI needed):

```rust
#[tokio::test]
async fn test_my_source() {
    let source = MyDbSource::new(ComponentId::generate(), config, true).unwrap();
    source.start().await.unwrap();
    assert_eq!(source.status().await, ComponentStatus::Running);
}
```

For integration testing of the FFI layer, see the host-sdk integration tests at
`drasi-core/components/host-sdk/tests/integration_test.rs`.
