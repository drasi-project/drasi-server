# Drasi Server

Drasi Server is a standalone server for real-time data change processing. It
hosts one or more DrasiLib instances. Each instance is described by one
**graph definition**: a YAML document that names its sources, bootstrap
providers, continuous models (Continuous Queries included), reactions, stores
and settings. The server loads plugins, seeds each instance from its definition,
and exposes a REST API to export, apply, merge and preview definitions and to
observe and operate the running components.

**Key Features:**
- **One definition per instance**, the same format DrasiLib uses everywhere
- **REST API** for applying definitions and reading the journal of configuration changes
- **Plugins** loaded at runtime from a plugins directory or an OCI registry
- **Continuous Queries** using Cypher or GQL, through the query plugin
- **Telemetry**: Prometheus or OTLP metrics, OTLP traces and component logs

## Table of Contents

- [Quick Start](#quick-start)
- [Installation](#installation)
- [Running Drasi Server](#running-drasi-server)
- [Instances](#instances)
- [Configuration Reference](#configuration-reference)
- [REST API](#rest-api)
- [Web UI](#web-ui)
- [Docker Deployment](#docker-deployment)
- [Troubleshooting](#troubleshooting)
- [Building from Source](#building-from-source)

---

## Quick Start

### Step 1: Install the plugins

A definition names each component's plugin by its kind. This quick start uses
the mock source (`drasi.source/mock`), the query plugin
(`drasi.continuous-model/query`) and the log reaction (`drasi.reaction/log`). Build them
from the sibling `drasi-core` checkout:

```bash
make build-local-plugins
```

### Step 2: Write the configuration

Create `config/server.yaml`:

```yaml
apiVersion: drasi.io/v1
host: 0.0.0.0
port: 8080
logLevel: info

instances:
  - definition:
      version: 1
      instance:
        id: main
      sources:
        sensor-feed:
          kind: drasi.source/mock
          config:
            dataType:
              type: sensorReading
              sensorCount: 5
            intervalMs: 3000
      continuousModels:
        high-temp:
          kind: drasi.continuous-model/query
          inputs: [sensor-feed]
          config:
            query: MATCH (s:SensorReading) WHERE s.temperature > 25 RETURN s.sensor_id AS id, s.temperature AS temperature
      reactions:
        temp-logger:
          kind: drasi.reaction/log
          inputs: [high-temp]
```

### Step 3: Start the server

```bash
cargo run -- --config config/server.yaml --skip-verification
```

`--skip-verification` loads locally built, unsigned plugins; use it only for
trusted local builds.

### Step 4: Verify it is working

```bash
# The instance's components
curl http://localhost:8080/api/v1/instances/main/sources
curl http://localhost:8080/api/v1/instances/main/continuous-models

# The instance's running state
curl http://localhost:8080/api/v1/instances/main/runtime

# The instance's definition, as DrasiLib exports it
curl -H 'Accept: application/yaml' http://localhost:8080/api/v1/instances/main/definition

# Stream all component events (SSE)
curl -N http://localhost:8080/api/v1/instances/main/events
```

Query results reach you only through reactions: `temp-logger` writes each
change of `high-temp` to the Server's log. To read them in a browser or a
program, add a `drasi.reaction/sse` with `high-temp` in its `inputs`
and connect to its event stream (`/events`) and snapshot (`/snapshot/high-temp`)
routes; see
[examples/configs/03-reactions/sse-browser-streaming.yaml](examples/configs/03-reactions/sse-browser-streaming.yaml).
To look at a query's rows without changing the definition, open a live view
through the Server (`/api/v1/instances/main/live/high-temp/events` and
`.../snapshot`), as the Web UI does.

More examples are under [examples/configs](examples/configs/).

---

## Installation

### Build from Source

> **Prerequisites:** The Rust toolchain in `rust-toolchain.toml`, and the
> existing `drasi-core` checkout beside `drasi-server` (all Drasi crates are
> path dependencies into it).

```bash
# From the parent directory containing both existing checkouts
cd drasi-server
make build-release   # builds the Rust binary and the Web UI (ui/dist)
```

The binary is at `target/release/drasi-server`.

### Interactive Setup

```bash
drasi-server init --output config/server.yaml
```

`init` asks for the Server settings and writes one instance with a starter
definition (a mock source, a query and a log reaction) to edit.

### Verify Installation

```bash
curl http://localhost:8080/health
```

---

## Running Drasi Server

```bash
# Run with default config (config/server.yaml)
drasi-server

# Run with a specific config and port
drasi-server --config my-config.yaml --port 9090
```

### Shutdown

On Unix, SIGINT (Ctrl+C) and SIGTERM run the same shutdown sequence. Other
platforms retain Ctrl+C shutdown. Signal handlers are installed before instances
start on Unix; subsequent signals do not start cleanup again.

Shutdown closes admission and HTTP ingress, joins accepted management/startup
work (including unpublished instances), stops the owned polling watcher and
actual Core producers, then drains owned collection and closes owned logging
last. Graceful HTTP Serve owns its connections; its 5-second drain cap never
aborts/drops Serve and calls its children joined. This Server's normal log SSE
subscriptions end when admission closes; shared logging and other Servers'
subscriptions remain open. One absolute 30-second overall wait caps the shared
telemetry allowance (default 5 seconds, configurable
1..300), not physical cleanup. The CLI reports incomplete cleanup, retains Tokio
and its cleanup handle while accepted joins finish, and exits nonzero for missed
deadlines or failures. Failed unfinished phases require explicit retry, not an
automatic retry loop.

Embedding callers can keep `server.cleanup_handle()` before consuming
`server.run()`, or call `server.shutdown().await` before serving. Preparation APIs
expose that same address before construction. Cancelled waits retain actual
workers. Completed but unconsumed preparations do not block cleanup, and late
`finish` rejects publication after shutdown. Check `status()` for Complete versus
pending/retry-required work;
historical errors do not mean completed cleanup must be waited forever.
`wait_for_completion()` joins accepted work without new phase budgets.
Caller-supplied `TelemetryBindings` never transfer provider/collector/logging
shutdown responsibility. See [runtime ownership](docs/telemetry-configuration.md#obs-03-ownership-apis).
Long-lived HTTP streams can exhaust the drain deadline and remain owned past
the overall wait; there is no hard exit guarantee. Configure container or
service-manager termination grace periods above 30 seconds to allow cleanup to
finish. SIGKILL cannot run cleanup and still requires durable crash recovery.


### Command Line Reference

```
drasi-server [OPTIONS] [COMMAND]
```

**Global Options:**

| Option | Short | Default | Description |
|--------|-------|---------|-------------|
| `--config <PATH>` | `-c` | `config/server.yaml` | Path to the configuration file |
| `--port <PORT>` | `-p` | (from config) | Override the server port |
| `--plugins-dir <PATH>` | | `plugins/` beside the binary | Directory containing plugin shared libraries |
| `--skip-verification` | | `false` | Disable plugin signature verification; use only for trusted local development builds |
| `--enable-ui` | | | Enable Web UI (overrides config) |
| `--disable-ui` | | | Disable Web UI (overrides config) |
| `--help` | `-h` | | Print help information |
| `--version` | `-V` | | Print version information |

**Commands:**

| Command | Description |
|---------|-------------|
| `run` | Run the server (default if no command specified) |
| `init` | Create a new configuration file with a starter definition |
| `validate` | Validate a configuration file without starting |
| `doctor` | Check system dependencies |

**Examples:**

```bash
# Run with Web UI enabled
drasi-server --enable-ui

# Run with Web UI disabled
drasi-server --disable-ui

# Create new config interactively
drasi-server init --output config/my-config.yaml

# Validate config file: each instance's definition is checked as a start
# would check it, with that instance's configurationStore,
# temporaryDirectory and predictableComponentIds (with --plugins-dir,
# against the plugins' kinds); each refusal names its rule, such as [M1.i]
drasi-server validate --config config/server.yaml
drasi-server validate --config config/server.yaml --show-resolved

# Check dependencies
drasi-server doctor
drasi-server doctor --all  # Include optional deps
```


### Environment Variables

| Variable | Description |
|----------|-------------|
| `RUST_LOG` | Override log level (e.g., `debug`, `trace`, `drasi_server=debug`) |

Drasi Server automatically loads `.env` files from the same directory as your config file.

### Configuration File Auto-Creation

If no config file exists at the specified path, Drasi Server creates a default one automatically:

```bash
# Creates config/server.yaml if it doesn't exist
drasi-server --config config/server.yaml
```

---

## Instances

The Server hosts the instances its configuration lists, and those created
through `POST /api/v1/instances`. An absent or empty `instances` list starts an
empty Server; the Server never creates an instance by itself.

Each instance is one **graph definition**. The definition is the whole graph:
components, their plugins and settings, what each reads, stores, secret stores,
identity providers, parameters, defaults and instance settings (`instance.id`,
timeouts, telemetry). The format is DrasiLib's; see the drasi-core graph
definition documentation and the examples in [examples/configs](examples/configs/).

### Instance settings

| Field | Type | Description |
|-------|------|-------------|
| `definition` | object | The instance's graph definition, written inline. |
| `definitionFile` | string | A file holding the instance's graph definition. `${definition:dir}` in it is the file's directory. Exclusive with `definition`. |
| `parameters` | map | The values of the definition's `parameters` for this run. They are not stored. |
| `temporaryDirectory` | string | Where the instance creates its `temporary: true` stores. Required only when the definition has one. |
| `configurationStore` | object | `{kind: redb, path, keyFile}`: a durable store of the instance's configuration. |
| `predictableComponentIds` | boolean | Default `false`. When `true`, DrasiLib gives each new component without an `id` a predictable ID, derived from its state fingerprint (the settings that decide its stored state), its name, kind, the components it reads and the store it is bound to, so that it gets the same ID at every start. A setting of the run: it is not part of the definition and is not stored. |

The instance's ID is the definition's `instance.id`; without one, the ID of the
only instance the configuration store holds, else DrasiLib's default
(`drasi-lib`). Two instances cannot have the same ID.

Relative paths (`definitionFile`, `temporaryDirectory`, the configuration
store's files and paths inside definitions) are relative to the Server's
working directory.

### Seeding, restarts and persistence

- **Without a configuration store**, the definition seeds the instance at every
  start. A component without an `id` then gets a new random ID at every
  start, so it would not find what a persistent store kept for it (a query's
  indexes, a reaction's progress, its position in a source's admission
  journal); such a component is refused (rule `M1.i`). It is accepted when it
  has an `id` of its own, when the instance has a configuration store, or
  with `predictableComponentIds: true`: the component then gets the same ID
  at every start for as long as its state fingerprint is unchanged, and a
  change of the settings that decide its state gives it a new ID and
  starts its state afresh.
- **With a configuration store**, the definition seeds the instance only when
  the store holds no configuration for it. Afterwards the stored configuration
  is used and the definition in the Server configuration is ignored; change the
  instance through the API.
- **`persistConfig: true`** (the default) writes each instance's current
  definition back after every accepted change through the API: inline into the
  Server configuration, or to the instance's `definitionFile`. The definition is
  the one DrasiLib exports, in normal form: comments and formatting are not
  kept. It keeps the component and step `id`s the author wrote, and writes no
  ID DrasiLib allocated.
- Environment, secret and parameter references (`${env:NAME}`,
  `${secret:NAME}`, `${param:NAME}`) are stored as written and resolved again
  at each start.
- **Startup.** The API serves as soon as every instance is built, while the
  instances start; `GET /health` answers `503` (`starting`) until they have. A component that fails to build or to start does not stop
  the Server: its instance keeps running, the component stays in its
  configuration, and its status (for example
  `GET /api/v1/instances/{instanceId}/sources/{name}/status`) gives the
  failure.

### Plugins the Server links

The RocksDB state store (`drasi.state-store/rocksdb`) is linked into the Server,
so a definition's `stateStores` can name it without a plugin library. So is
DrasiLib's built-in bridge (`drasi.source/bridge` and `drasi.reaction/bridge`),
which links an instance to a separately hosted one; it is internal
infrastructure, not a plugin. Every other kind comes from a loaded plugin. Application components and stores
(`kind: drasi.<role>/application`) need a program that supplies them; the Server supplies
none, so a definition that declares one is refused.

### Multiple instances

```yaml
instances:
  - definition:
      version: 1
      instance: {id: orders}
      parameters:
        THRESHOLD: {default: 1000}
      sources:
        orders:
          kind: drasi.source/mock
          config: {dataType: {type: generic}, intervalMs: 1000}
      continuousModels:
        large-orders:
          kind: drasi.continuous-model/query
          inputs: [orders]
          config:
            query: MATCH (g:Generic) WHERE g.value > ${param:THRESHOLD} RETURN g.value AS value
    parameters:
      THRESHOLD: 500
  - definition:
      version: 1
      instance: {id: monitoring}
      sources:
        heartbeat:
          kind: drasi.source/mock
          config: {dataType: {type: counter}, intervalMs: 5000}
```

---

## Configuration Reference

Server-wide settings support environment variables as `${VAR}` or
`${VAR:-default}`. Definitions use DrasiLib's reference forms.

### Server Settings

| Field | Type | Default | Description |
|-------|------|---------|-------------|
| `host` | string | `127.0.0.1` | Server bind address. The default serves this machine only; remote access (for example from outside a container) needs `host` written, such as `0.0.0.0`. The API has no authentication. |
| `port` | integer | `8080` | Server port |
| `corsAllowedOrigins` | array | `[]` | Browser origins allowed to call the API cross-origin. Empty allows none; a page served from another origin (such as a Vite dev server) must be listed, for example `["http://localhost:5173"]`. The Server's own UI is same-origin. |
| `logLevel` | string | `info` | Log level: `trace`, `debug`, `info`, `warn`, `error` |
| `persistConfig` | boolean | `true` | Enable saving API changes to config file |
| `pluginRegistry` | string | `ghcr.io/drasi-project` | Default OCI registry for plugin resolution |
| `verifyPlugins` | boolean | `true` | Enable cosign signature verification for downloaded plugins (Sigstore keyless: Fulcio + Rekor) |
| `trustedIdentities` | array | `[]` | Custom trusted signer identities for plugin verification (e.g., email, URI) |
| `plugins` | array | `[]` | Plugin references to install on startup (see [Plugins](#plugins-configuration)) |
| `instances` | array | `[]` | The DrasiLib instances the Server hosts, each described by a graph definition (see [Instances](#instances)) |
| `metrics` | object | none | Optional OpenTelemetry continuous-model progress export; see below. |
| `telemetry` | object | none | Startup-only telemetry policy and init support; every configured capability is available, and an invalid policy fails validation and startup. See [telemetry configuration](docs/telemetry-configuration.md). |


### Operational metrics (Prometheus or OTLP)

The startup-only `telemetry` policy selects one metrics backend for all actual
instances, including native queries. No global recorder/provider, tracing
export, process collector or inspection service is installed implicitly:

```yaml
telemetry:
  profile: persistence
  metrics:
    backend: prometheus
    processMetrics: false
    prometheus:
      path: /metrics
```

This serves metrics on the management listener; protect it with a restricted
network or trusted proxy (there is no new authentication system). Select
`backend: otlp` with `metrics.otlp.endpoint`, explicit `protocol: http/protobuf`,
`exportInterval: 30` and `exportTimeout: 5` for push export instead. New values
are **seconds**. Use full signal URLs; environment-backed authentication headers
require normally verified HTTPS. New policy does not inherit `OTEL_*` overrides.
Off/None creates no new backend, scrape route/listener or upkeep worker.

Opt-in [process metrics](docs/telemetry-configuration.md#process-metrics)
(`metrics.processMetrics: true`) add unlabelled `process_*` CPU, memory,
file-descriptor and thread measurements to either backend, and
[read-only inspection](docs/telemetry-configuration.md#read-only-inspection)
(`inspection.enabled: true`) serves the effective settings and local metrics on
the management listener.

Counters, physical-queue gauges and actual evaluator/commit duration histograms
preserve Core identities and native seconds/count units. Persistence includes
supported commit/storage details; Debug is not a synonym for Persistence.
New OTLP includes the existing `drasi.continuous_model.progress.sequence` gauge once on
the **same provider**, not via an additional root `metrics` exporter. Prometheus
does not export that progress instrument.

See [telemetry configuration](docs/telemetry-configuration.md) for histogram
bounds, limits, exclusions, overload, resource identity and retained ownership.
The [existing observability example](examples/observability/README.md) keeps
its Off/empty default and adds an explicit `live prometheus` / `live otlp`
mock → native query → log reaction walkthrough using locally rebuilt,
source/binary-fingerprinted plugins. Its one-command `showcase` runs the HTTP
pipeline with pinned Jaeger, Prometheus and Grafana containers in podman and a
steady input trickle. Live/export/native qualification is
separately recorded in the [baseline](docs/observability-baseline.md);
instructions are not a full-suite or release claim.

### Legacy OpenTelemetry progress metrics

For the local Core/Server adapter versions, migration decisions and compatibility
checks, see the [OBS-01 baseline](docs/observability-baseline.md). This baseline
does not enable new exporters or replace the progress-export contract below.
Do not combine root `metrics` with any `telemetry` section, including Off or
inspection-only settings. New telemetry uses explicit HTTP/protobuf signal URLs
and second-valued intervals, not the legacy settings below.

Configure `metrics` at Server level to export OTLP/HTTP JSON to an existing
collector. Omitting it creates no metrics exporter or metrics worker.

```yaml
metrics:
  endpoint: "${OTEL_METRICS_ENDPOINT:-http://127.0.0.1:4318/v1/metrics}"
  exportIntervalMs: 1000
  exportTimeoutMs: 1000
```

`endpoint` is the full metrics URL. It must use HTTP or HTTPS, without embedded
credentials, a query string, or a fragment. HTTPS verifies the server certificate;
redirects are not followed. Standard OTLP exporter header environment variables
can supply collector authentication. The default interval is 10,000 ms
(allowed: 100 to 3,600,000); the default timeout is 5,000 ms (100 to 30,000).
Programmatic callers can use `DrasiServer::with_metrics`.

The `drasi.progress` instrumentation scope exports the observable gauge
`drasi.continuous_model.progress.sequence`. Its `drasi.progress.stage` attribute distinguishes
`input.committed` from `output.produced`. Input points also identify
`drasi.input.kind` (`source` or `stream`) and `drasi.input.id`. An input that
produces no changed result still advances committed input, not output.

Every point identifies the Drasi instance, the continuous model
(`drasi.component.id`), its component generation and operation, its output
generation (`drasi.output.generation`), its configuration hash
(`drasi.component.config_hash`), and whether both input and output progress
use persistent storage. Resource attributes identify the
Server version, PID, and a new `service.instance.id` for each metrics runtime.
No query text, result rows, credentials, or opaque source-position bytes are
exported. Stopped, failed, unready, or unsupported continuous models are
omitted, not reported as zero. Sequences above OTLP's signed 64-bit range are rejected with
an error rather than wrapped.

These are processing observations, **not a completion or exactly-once guarantee**.
Proving a finite run finished also requires its actual final input boundary,
all required destination records, and snapshots from that completed state.
Do not reuse samples from another restart or treat a collector's retained old
value as fresh evidence. Scheduled future work requires separate accounting.

The Server owns its meter provider; it does not replace the application's global
provider. Collection reads existing graph-owned state without storage/network
I/O. Network export and SDK shutdown run away from the Tokio executor, including
on a current-thread runtime. Export errors are logged; shutdown errors are
returned. Cancelled cleanup retains the worker for a later join. This legacy progress-only contract does not export the operational catalogue;
use the new policy above for supported throughput, duration and queue metrics.
The legacy provider uses the existing SDK custom/ManualReader feature and an
application-owned serial collection/export loop, not an unjoinable SDK
PeriodicReader thread. The HTTP/JSON exporter, rustls, resource, callback and
millisecond interval/timeout contract are unchanged. One SDK/exporter close and
all transport/Drop work run on the retained blocking worker. Phase expiry skips
fresh final collection/flush, reports failure and retains accepted work for its
actual join; it never grants another provider a fresh flush budget.


### Plugins Configuration

On this recovery branch, build native libraries from the sibling Core checkout
with `make build-local-plugins-debug` and start with
`--plugins-dir target/debug/plugins --skip-verification` for those trusted local
builds only. Path dependencies do not rebuild plugins.
The historical registry pin files predate the current `package`/`name` metadata
contract; their installer refuses them instead of fetching incompatible binaries.
Registry use requires republished plugins and newly verified pins.

The `plugins` section declares plugin dependencies that can be installed with `drasi-server plugin install --from-config`. Each entry specifies a plugin reference that supports three URI formats:

| Format | Example | Description |
|--------|---------|-------------|
| OCI reference | `plugin/source-postgres:VERSION` | Pull a current, republished plugin from OCI |
| File URI | `file:///opt/drasi/libdrasi_source_custom.so` | Copy from local filesystem |
| HTTP URL | `https://releases.example.com/plugin.so` | Download via HTTP |

**Example:**

```yaml
apiVersion: drasi.io/v1
pluginRegistry: ghcr.io/drasi-project

plugins:
  # OCI registry plugins (resolved from pluginRegistry)
  - ref: plugin/source-postgres:VERSION
  - ref: plugin/reaction-sse

  # Local file
  - ref: file:///opt/drasi/libdrasi_source_custom.so

  # HTTP download
  - ref: https://releases.example.com/libdrasi_reaction_custom.so

instances: []
```

Install all declared plugins:

```bash
drasi-server plugin install --from-config
```

A `plugins.lock` file is created in the plugins directory after installation, pinning exact versions and digests for reproducible builds. Use `--locked` to enforce lockfile versions:

```bash
drasi-server plugin install --from-config --locked
```


### Plugin Commands

#### `plugin`

Manage dynamic plugins — install, upgrade, list, search, and remove plugin shared libraries.

##### `plugin install`

Install a plugin from an OCI registry, local file, or HTTP URL.

```bash
# From OCI registry (default)
drasi-server plugin install plugin/source-postgres:VERSION
drasi-server plugin install plugin/source-postgres              # latest compatible version
drasi-server plugin install ghcr.io/acme/custom-source:1.0.0

# From OCI registry using wildcard patterns (quote to prevent shell expansion)
drasi-server plugin install "plugin/source-*"
drasi-server plugin install "plugin/*-postgres"

# From local file
drasi-server plugin install file:///opt/drasi/libdrasi_source_custom.so

# From HTTP URL
drasi-server plugin install https://releases.example.com/libdrasi_source_custom.so

# Install all plugins declared in the config file
drasi-server plugin install --from-config

# Install using exact versions from lockfile
drasi-server plugin install --from-config --locked
```

**Options:**
- `--from-config`: Install all plugins declared in the config file's `plugins` section
- `--registry <URL>`: Override OCI registry (default: from config or `ghcr.io/drasi-project`)
- `--platform <PLATFORM>`: Override target platform (e.g., `linux/amd64`)
- `--locked`: Use exact versions from `plugins.lock` (fails if lockfile is missing or outdated)

> **Tip:** Wildcard patterns apply to OCI references only. File/HTTP installs must use exact URIs.

##### `plugin upgrade`

Upgrade installed plugins to newer compatible versions from the OCI registry.

> **Note:** This is an offline, package-manager-style command. It only
> updates plugin binaries on disk and the `plugins.lock` file — it does
> **not** reload or replace plugins in a running server. Restart the server
> for upgraded plugins to take effect.

```bash
# Upgrade a specific plugin
drasi-server plugin upgrade plugin/source-postgres

# Upgrade to a specific version
drasi-server plugin upgrade plugin/source-postgres:0.2.0

# Upgrade all installed plugins
drasi-server plugin upgrade --all

# Preview what would change without downloading
drasi-server plugin upgrade --all --dry-run
```

**Options:**
- `--all`: Upgrade all installed plugins
- `--registry <URL>`: Override OCI registry
- `--dry-run`: Show what would change without actually upgrading

**Output:**
```
Checking for upgrades...
  plugin/source-postgres — upgrading 0.1.8 → 0.2.0
  reaction/log — up to date (0.1.7)
  file:///opt/custom.so — skipped (non-OCI source)

Upgrade complete: 1 upgraded, 1 up to date, 0 failed
```

##### `plugin list`

List installed plugins in the plugins directory.

```bash
drasi-server plugin list
```

##### `plugin search`

Search for available versions of a plugin in the registry.

```bash
drasi-server plugin search plugin/source-postgres
drasi-server plugin search plugin/reaction-sse --registry ghcr.io/my-org
```

##### `plugin remove`

Remove one or more installed plugins.

```bash
drasi-server plugin remove plugin/source-postgres
drasi-server plugin remove libdrasi_source_postgres.so

# Remove with wildcard patterns (quote to prevent shell expansion)
drasi-server plugin remove "plugin/source-*"
drasi-server plugin remove "plugin/*-postgres"
```

##### `plugin install-all`

Install all available plugins from the registry's plugin directory.

```bash
drasi-server plugin install-all
drasi-server plugin install-all --registry ghcr.io/my-org
```


---

## REST API

The server exposes a REST API at `http://localhost:8080` (default). See the
Swagger UI at `/api/v1/docs/` for every request and response schema.

Endpoints that take a configuration body accept JSON or YAML: send
`Content-Type: application/yaml` for YAML. A definition body is read as YAML,
which JSON also is.

### General

| Endpoint | Description |
|----------|-------------|
| `GET /health` | Health check: `200` `ok` once the instances have started, `503` `starting` until then |
| `GET /api/versions` | API versions |
| `GET /api/v1/docs/` | Swagger UI |
| `GET /api/v1/openapi.json` | OpenAPI specification |
| `GET /api/v1/instances` | The hosted instances |
| `POST /api/v1/instances` | Create and start an instance; the body is an `instances` entry |

### Components

Each component type of a definition has a collection, and a component is
created, read, changed and removed on its own:

| Collection | Definition section |
|---|---|
| `sources` | `sources` |
| `continuous-models` | `continuousModels`, Continuous Queries (`drasi.continuous-model/query`) included |
| `reactions` | `reactions` |
| `bootstrap-providers` | `bootstrapProviders` |
| `services` | `services` |

A component's body is its definition entry with its `name`: the same keys
(`kind`, `version`, `description`, `config`, `inputs`, `bootstrap`,
`stateStore`, ...) as under its section of a definition, so a component written
in a definition file is also the body you send, and a `GET` returns what you
can `PUT` back. Names are unique across all component types; a path selects a
component by name or UUID.

| Endpoint | Body | Result |
|----------|------|--------|
| `GET /api/v1/instances/{id}/{collection}` | | The components, each `{name, ...entry}`. `?exact=true` adds each `id`. |
| `POST /api/v1/instances/{id}/{collection}` | `{name, ...entry}` | `201` with the new revision, the change and the component as stored |
| `GET /api/v1/instances/{id}/{collection}/{name}` | | `{name, ...entry}` |
| `PUT /api/v1/instances/{id}/{collection}/{name}` | the whole entry (`name` optional) | Replaces the entry; a field it omits takes its default. Creates it (`201`) when absent. |
| `PATCH /api/v1/instances/{id}/{collection}/{name}` | a JSON merge patch of the entry | Updates only the keys given; `null` removes one |
| `DELETE /api/v1/instances/{id}/{collection}/{name}` | | Removes the component; returns the revision and the change |
| `GET /api/v1/instances/{id}/{collection}/{name}/status` | | `{name, id, role, kind, continuousQuery?, status, errorMessage}` |

Every create, replace, update and removal is a configuration change: DrasiLib
merges the one entry into the instance's definition (a removal applies the
definition without it), records the change in the instance's journal, and
the Server writes the configuration back when `persistConfig` is on. Each
takes:

- `?requestId=`: makes the request idempotent; a replay returns the original change.
- `?expectedRevision=`: refuses the request (`409`) unless the configuration is at that revision.
- A component the request removes (or replaces by changing its `kind`) is deleted with everything it holds: its state, positions and stored data are erased.
- `?retire=true`: authorises retiring recovery state kept in a durable store. DrasiLib retires a store's recovery state only as a whole (see `docs/remaining-work.md`, SW-42).
- `?replace=true` (create, replace, update): recreates the component even if the request leaves it unchanged. This is how the inputs of a component whose factory binds its own inputs change: `PATCH …/reactions/alerts?replace=true` with `{"inputs": [...]}`.
- `?restart=true` (create, replace, update): restarts the component without reconstructing it; one that is not running is left as it is.

A directive runs once and is recorded in the change by component ID; a
request with a directive and no other difference is still a change. A
removal takes neither `replace` nor `restart`.

A refused body returns `400` with `issues`, each problem at its place in the
definition (for example `sources.orders.config.port`). A combination that
could not work, such as a persistent query reading a source that cannot
resume, is refused the same way before anything is stored; such a problem also
names the compatibility rule that refuses it (`rule`, for example `M1.a`).

```bash
# Add a Continuous Query to the instance `main`
curl -X POST http://localhost:8080/api/v1/instances/main/continuous-models \
  -H 'Content-Type: application/yaml' \
  --data-binary @- <<'YAML'
name: all-sensors
kind: drasi.continuous-model/query
inputs: [sensor-feed]
config:
  query: MATCH (s:SensorReading) RETURN s.sensor_id AS id
YAML

# Change one setting
curl -X PATCH http://localhost:8080/api/v1/instances/main/continuous-models/all-sensors \
  -H 'Content-Type: application/json' \
  -d '{"description": "every sensor"}'

# Remove it
curl -X DELETE http://localhost:8080/api/v1/instances/main/continuous-models/all-sensors
```

Every collection also has its running routes. DrasiLib starts and stops
sources, continuous models and reactions; a bootstrap provider or a service
runs while its instance runs, and its `start` and `stop` answer `501`
(`OPERATION_NOT_SUPPORTED`). A missing component of any type is a `404`
(`SOURCE_NOT_FOUND`, `CONTINUOUS_MODEL_NOT_FOUND`, `REACTION_NOT_FOUND`, or
`COMPONENT_NOT_FOUND` for the other types).

| Endpoint | Description |
|----------|-------------|
| `POST /api/v1/instances/{id}/{collection}/{name}/start` | Start (`sources`, `continuous-models`, `reactions`) |
| `POST /api/v1/instances/{id}/{collection}/{name}/stop` | Stop |
| `GET /api/v1/instances/{id}/{collection}/{name}/events` | Lifecycle events (`?limit=`) |
| `GET /api/v1/instances/{id}/{collection}/{name}/events/stream` | Lifecycle events (SSE) |
| `GET /api/v1/instances/{id}/{collection}/{name}/logs` | Logs (`?limit=`) |
| `GET /api/v1/instances/{id}/{collection}/{name}/logs/stream` | Logs (SSE) |
| `POST /api/v1/instances/{id}/sources/{name}/push` | Forward one event, or a JSON array of events, to a `drasi.source/http` listener. The source needs a fixed `port` and no TLS; only W3C trace headers are forwarded, so a source that requires a bearer token is pushed to directly. |
| `GET /api/v1/instances/{id}/events` | Every component's lifecycle events (SSE) |
| `GET /api/v1/instances/{id}/runtime` | Whether the instance runs, its revision, whether it converged, each component's status with `role` and `kind`, and declared `resources` with `name`, `role` and `kind` |

A Continuous Query has `role: "continuousModel"` and
`kind: "drasi.continuous-model/query"`; `continuousQuery: true` appears only
when its runtime descriptor declares query behavior. Non-query continuous models
never acquire that flag just because they share the role. Component events and
logs likewise carry `role` and `kind`, not `componentType`.

### The whole definition

| Endpoint | Description |
|----------|-------------|
| `GET /api/v1/instances/{id}/definition` | Export the instance's definition. `?exact=true` also writes IDs. `Accept: application/yaml` returns YAML text. |
| `PUT /api/v1/instances/{id}/definition` | Apply a definition. `?mode=replace` (default): the definition is the whole desired state, and what it omits is removed. `?mode=merge`: it adds and updates, and removes nothing. Takes `?requestId=` and `?expectedRevision=` as above, and the one-time directives `?retire=true`, `?replace=<name>` (recreate even if unchanged) and `?restart=<name>` (restart without reconstruction); repeat `replace` or `restart` once per component, for example `?restart=orders&restart=alerts`. A component the definition omits is deleted with everything it holds. Returns the receipt and the recorded change. |
| `POST /api/v1/instances/{id}/definition/preview` | The change an apply with the same options (directives included) would make; nothing is committed. |
| `GET /api/v1/instances/{id}/definition/schema` | The JSON Schema of definitions, with each registered kind's `config`. |
| `GET /api/v1/instances/{id}/changes?after=N` | The recorded configuration changes after revision `N`, oldest first. |
| `POST /api/v1/instances/{id}/clone` | Merge another instance's definition (`{"sourceInstanceId": "..."}`) into this one. |

### Plugins

| Endpoint | Description |
|----------|-------------|
| `GET /api/v1/plugins` | Loaded plugins |
| `GET /api/v1/plugins/{pluginId}` | One plugin |
| `GET /api/v1/plugins/kinds` | Every registered kind, grouped by the eight role sections (`sources`, `continuousModels`, `reactions`, `bootstrapProviders`, `services`, `stateStores`, `secretStores`, `identityProviders`), each with its four `capabilities` lists, including state stores' `indexedState` and `keyValueState` services |
| `GET /api/v1/plugins/kinds/{kind}/schema` | The `config` schema of a component kind, per version |
| `POST /api/v1/plugins/load` | Load a library from the plugins directory |
| `POST /api/v1/plugins/install` | Install a plugin from a registry and load it |
| `GET /api/v1/plugins/registry/search` | Search a registry |

### Response Format

Successful responses:
```json
{
  "success": true,
  "data": { ... }
}
```

Error responses carry a code, a message and, for a refused definition or
component, each problem at its location:
```json
{
  "code": "INVALID_REQUEST",
  "message": "invalid graph definition (2 problems): ...",
  "issues": [
    { "location": "sources.orders.confg", "message": "unknown field `confg` ..." },
    {
      "location": "continuousModels.totals.stateStore",
      "message": "`totals` keeps data in `main`, which provides `persistence`, and requires `stableComponentIds` [M1.i]; ...",
      "rule": "M1.i"
    }
  ]
}
```

### Common HTTP Status Codes

| Code | Meaning |
|------|---------|
| 200 | Success |
| 201 | Created |
| 400 | Invalid body or refused change; `issues` locates each problem |
| 404 | Instance or component not found |
| 409 | The name is taken, the revision is not the expected one, or the change needs `retire` |
| 502 | A pushed source refused the data or is unreachable |
| 500 | Internal server error |

---

## Web UI

The Web UI (`/ui`) shows each instance's graph and works on its definition:

- **Canvas and components**: every source, Continuous Query, other
  continuous model, reaction, bootstrap provider and service entry with its status (from `/runtime` and
  the component event stream), and the inputs between them.
- **Add and edit**: forms built from each kind's settings in
  `GET /api/v1/instances/{instanceId}/definition/schema`, or the entry as
  YAML. A refused change shows the Server's issues on the field they name.
- **Definition**: export the instance's definition, edit or import one,
  preview the change (`POST .../definition/preview`) and apply it, merged or
  replacing the definition, guarded by the revision it was read at.
- **History**: the definition's changes (`GET .../changes`).
- **Push**: push data to an HTTP source through Server.
- **Live views**: a Continuous Query's node shows its rows while it is expanded. The
  Server serves results only through reactions: each instance has one SSE
  reaction of the Server's own, `drasi-server.live-view`, which reads the
  components that have an open view. It listens on the loopback address and
  requires a token, new at every start, that it reads from the Server's own
  secret store (`drasi-server.live-view-secrets`, also outside the
  definition); the Server relays its event stream and snapshots on its own
  API port (`GET /api/v1/instances/{id}/live/{name}/events` and
  `.../snapshot`), presenting the token, so the Server's access control and
  TLS apply. The reaction is not part of the
  definition: it is never exported, a definition cannot name it (names
  beginning with `drasi-server.` are reserved), and `/runtime` lists it with
  its `owner`, `drasi-server`. A view opening or closing changes its inputs,
  which recreates it: every open view reconnects and reads the current rows
  again. It needs the SSE reaction plugin.

The [VS Code extension](dev-tools/vscode/drasi-server) validates definition
files against the same schema and previews and applies them to a running
instance.

---

## Docker Deployment

For detailed Docker instructions, see [DOCKER.md](DOCKER.md).

### Quick Start

```bash
# Start full stack (Drasi Server + PostgreSQL)
docker compose up -d

# Start server only
docker compose -f docker-compose-server-only.yml up -d

# Use specific image version
DRASI_SERVER_IMAGE=ghcr.io/drasi-project/drasi-server:latest docker compose up -d
```

### Building Images

```bash
# Build with Make
make docker-build DOCKER_TAG_VERSION=local

# Build directly
docker build -t drasi-server:local .
```

### Configuration

Mount your config directory:
```bash
docker run -p 8080:8080 -v ./config:/app/config drasi-server
```

Environment variables can be set in `.env` or passed directly:
```bash
docker run -p 8080:8080 \
  -e SERVER_PORT=9090 \
  -e LOG_LEVEL=debug \
  drasi-server
```

### Common Operations

```bash
# View logs
docker compose logs -f drasi-server

# Check health
curl http://localhost:8080/health

# Restart (apply config changes)
docker compose restart drasi-server

# Stop and clean up
docker compose down
docker compose down -v  # Also remove volumes
```

---

## Troubleshooting

### Web UI Not Appearing

**Symptom:** Navigating to `/ui` returns 404 or blank page.

**Solutions:**
1. Check if UI is enabled in config:
   ```yaml
   enableUi: true
   ```
2. Use command line flag: `drasi-server --enable-ui`
3. Verify the server logs show "Web UI: enabled" on startup


### Port Already in Use

```bash
# Use a different port
cargo run -- --port 9090

# Or in config
port: 9090

# Find what's using the port
lsof -i :8080
```

### Docker Container Won't Start

```bash
# Check logs
docker compose logs drasi-server

# Common fixes:
# - Config file syntax error: validate with `drasi-server validate`
# - Permission issues: `chmod -R 755 config/`
# - Database not ready: wait for postgres health check
```

### Debug Logging

```bash
# Basic debug logging
RUST_LOG=debug cargo run

# Detailed Drasi logging
RUST_LOG=drasi_server=trace cargo run

# Specific component logging
RUST_LOG=drasi_server::api=debug cargo run

# Multiple log levels
RUST_LOG=info,drasi_server=debug,drasi_lib=trace cargo run
```


## Building from Source

Dependency security note: the lockfile uses patched Rustls/WebPKI, Tokio and
OCI signature-verification cryptography. The remaining `zip` 0.6 audit entries
come from `utoipa-swagger-ui`'s build script, not a runtime archive-upload API.
That script reads the checksum-verified crate's bundled
`swagger-ui-5.3.1.zip`; it contains no privileged permission bits or symlinks.
Do not change this build path to extract user-supplied archives or treat this
scope assessment as a general exemption for `zip`.

See [Build from Source](#build-from-source) for the prerequisites and checkout
layout, then [Step 1: Install the plugins](#step-1-install-the-plugins) for
the matching local plugins. This checkout loads plugin
shared libraries at runtime; it has no `builtin-plugins` or `dynamic-plugins`
Cargo feature flags.

```bash
# Run tests
cargo test --locked

# Format and lint
cargo fmt
cargo clippy --locked
```

### Cross-Compilation

Server cross-compilation uses [`cross`](https://github.com/cross-rs/cross)
with Docker containers defined in [`Cross.toml`](Cross.toml):

```bash
make build-cross TARGET=x86_64-unknown-linux-gnu
make build-cross-release TARGET=x86_64-unknown-linux-gnu
```

Build plugins separately in Core for the same target as Server.

Configured targets:
- `x86_64-unknown-linux-musl`
- `aarch64-unknown-linux-musl`
- `x86_64-unknown-linux-gnu`
- `aarch64-unknown-linux-gnu`

## License

Apache License 2.0. See [LICENSE](LICENSE) for details.

## Related Projects

- [DrasiLib](https://github.com/drasi-project/drasi-core/tree/main/lib) - Core event processing engine
- [Drasi](https://github.com/drasi-project) - Main Drasi project
- [Drasi Documentation](https://drasi.io/) - Complete documentation

## Support

- **Issues**: [GitHub Issues](https://github.com/drasi-project/drasi-server/issues)

