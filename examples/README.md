# Drasi Server Examples

This directory contains practical examples demonstrating different features and use cases of Drasi Server.

## Available Examples

### 🚀 [getting-started/](getting-started/)
**Perfect for beginners** - A complete tutorial demonstrating core Drasi concepts with PostgreSQL CDC.

**Features:**
- PostgreSQL source with Change Data Capture (WAL replication)
- Bootstrap provider for initial data loading
- Multiple Cypher queries (filtering, aggregation, time-based)
- Log reaction for console output
- SSE reaction for real-time browser streaming
- Helper scripts for testing

**Start here if you're new to Drasi Server!**

---

### 🎮 [playground/](playground/)
**Interactive Web UI** - A hands-on environment to explore Drasi's continuous query capabilities.

**Features:**
- Dynamic source management via web UI
- Interactive query builder with Monaco Editor
- Real-time data tables with instant updates
- Live results streaming via SSE
- No external dependencies required

**Use this for:** Experimenting with Drasi without writing configuration files

---

### 📊 [trading/](trading/)
Comprehensive example demonstrating advanced features and production patterns.

**Features:**
- PostgreSQL replication source with bootstrap
- HTTP source for live data feeds
- Multi-source queries
- Production-ready configuration

**Use this for:** Understanding complex real-world scenarios and best practices

---

### [react/](react/)
**Independent React controls** - A small cold-storage workspace using the private,
built `@drasi/react` package, with no Trading frontend dependency.

- Live tables and a separate hooks-only UI connect to explicitly pre-created resources.
- A clearly labelled, server-free showcase demonstrates presentation states,
  controlled sorting, local/portal themes and generic dialogs.
- Declarative example-owned setup and source-free, three-browser checks.

**Use this for:** Integrating the reusable controls without copying Trading.

---

### [observability/](observability/)
**Telemetry configuration** - A local, configuration-first walkthrough of the
OBS-02 policy and init wizard.

- Starts an empty, loopback-only Server with telemetry disabled.
- Exercises environment interpolation, validation and explicit startup errors
  for unavailable exporters and inspection.
- Requires no database, collector, Docker or plugin build.
- Does not yet demonstrate data processing or trace/metric export.

**Use this for:** Trying telemetry configuration before the later runtime and
exporter integrations land.

---

### 🐙 [github-webhooks/](github-webhooks/)
**GitHub Integration** - Receive and process GitHub webhook events in real-time using the HTTP source in webhook mode.

**Features:**
- HTTP source with webhook mode and HMAC-SHA256 signature verification
- Conditional mappings for push, pull request, and issue events
- Continuous queries over GitHub activity
- SSE streaming and console logging
- Simulation scripts for local testing (no GitHub setup required)

**Use this for:** Learning webhook mode, building real-world HTTP integrations

---

### [move-a-wall/](move-a-wall/)
**Geometry over a live scene** - A browser scene whose scene source plugin
feeds footprint queries, Drasi Core's Continuous Geometry and an enriched
impact query; the UI reads them through an SSE reaction on the stock Server.

- `./demo setup` builds the scene plugin and Core's query, geometry and SSE
  plugins; `./demo start`, `./demo check` and `./demo browser` run and check it.
- `./demo test` runs `server.yaml`'s definition with those plugins linked.

---

### [gpu-cluster-lab/](gpu-cluster-lab/server/)
**GPU workload placement** - PostgreSQL CDC, the lab's own plugin, Core's
Continuous Policy and Continuous Optimizer and nine UI queries, in one definition.

- `server/` runs that definition in the stock Server: `./demo up` there builds
  `drasi-server`, Core's plugins and the lab's plugin as dynamic libraries and
  starts the lab's Compose services with the Server as the graph's host;
  `./demo check` runs the lab's checks against it.
- The lab itself is in the sibling Drasi Core checkout, at
  [`drasi-core/examples/lib/gpu-cluster-lab`](../../drasi-core/examples/lib/gpu-cluster-lab/):
  its own host `gpu-runtime` embeds DrasiLib directly, and the definition
  (`shared/gpu-demo.yaml`), plugin and UI are there with it.
- That host builds against this checkout as well: the `drasi-server` crate
  (whose API and UI routes it serves), `ui/`, `dev-tools/react` and
  [native-sse-client/](native-sse-client/).

---

## Configurations

Each configuration lists the instances the Server hosts. Each instance is one
graph definition (`definition`, written inline): its sources, bootstrap
providers, continuous models (Continuous Queries are continuous models of kind
`drasi.continuous-model/query`), reactions and stores, each naming its plugin by `kind`.
The plugins a definition names must be installed in the plugins directory.

- [configs/](configs/) - Small configurations, one feature each.
- [computation/](computation/), [mssql/](mssql/), [mysql/](mysql/),
  [perf/](perf/), [sqlite/](sqlite/) - Definitions of the graphs the former
  `native-*.rs` generators produced.
- [basic_setup.rs](basic_setup.rs) - Writes a configuration with one definition.

`tests/example_configs_validation_test.rs` finds every configuration under
`examples/`, `config/`, `tests/integration/` and `dev-tools/react/examples/` and
compiles each instance's definition against the plugins it names (every Drasi
Core plugin is linked into the test), so an unknown kind or a setting a plugin's
schema refuses fails `cargo test`. It cannot check settings written as
references (`${env:...}`, `${env-json:...}`) or rules a factory applies when it
builds a component, such as which MySQL source kind takes
`startFrom: snapshot`. The move-a-wall and GPU cluster lab configurations name
their examples' own plugins; those examples' tests compile them (the lab's are
in drasi-core).

## Quick Start

Each example includes:
- `server-config.yaml` - Drasi Server configuration
- `scripts/` - Helper scripts for setup and testing
- `README.md` - Detailed documentation and instructions

To run an example:

```bash
# Navigate to the example directory
cd examples/getting-started

# Follow the instructions in the example's README.md
cat README.md
```

## Example Progression

1. **Start with:** `getting-started/` - Learn the basics with PostgreSQL CDC
2. **Experiment:** `playground/` - Interactive exploration via web UI
3. **Master:** `trading/` - Study production patterns

## Plugin Signature Verification

You can enable cosign signature verification for downloaded plugins by adding `--verify-plugins`:

```bash
cargo run -- --verify-plugins --config examples/getting-started/server-config.yaml
```

## Common Patterns

Data-processing examples demonstrate:
- ✅ One graph definition per instance
- ✅ Source → Query → Reaction data flow
- ✅ REST API usage
- ✅ Helper scripts for testing

The observability example intentionally starts without a data pipeline.

## Need Help?

- 📚 See main repository [README.md](../README.md)
- 📖 Read [CLAUDE.md](../CLAUDE.md) for development guidance
- 🐛 Report issues at [GitHub Issues](https://github.com/drasi-project/drasi-server/issues)
