# Drasi Server Configuration Examples

This directory contains a progressive learning collection of configuration examples that demonstrate the features and capabilities of Drasi Server.

Every example uses ComputationGraph, the only runtime, including multi-instance
configurations. Do not add `executionMode` fields or `--execution-mode` flags:
obsolete selectors are rejected. Source/reaction plugins still use the supported
adapters; successful creation acknowledges graph nodes, while component status
and explicit start responses report readiness.

## Learning Path

The examples are organized into numbered folders representing a progression from basic to advanced concepts:

### 01-fundamentals/

Start here if you're new to Drasi Server.

| File | Description |
|------|-------------|
| `hello-world.yaml` | Absolute minimum configuration - mock source, simple query, log reaction |
| `mock-with-logging.yaml` | Mock source with custom Handlebars log templates |
| `first-continuous-query.yaml` | Understanding query configuration options |

### 02-sources/

Learn about different data source types.

| File | Description |
|------|-------------|
| `http-webhook-receiver.yaml` | HTTP source for receiving webhook events |
| `grpc-streaming-source.yaml` | gRPC source for high-performance streaming |
| `postgres-cdc-complete.yaml` | PostgreSQL CDC with bootstrap and table configuration |

### 03-reactions/

Learn about different reaction types.

| File | Description |
|------|-------------|
| `log-with-templates.yaml` | Log reaction with advanced Handlebars templating |
| `http-webhook-sender.yaml` | HTTP reaction for outbound webhooks |
| `sse-browser-streaming.yaml` | SSE reaction for real-time browser updates |
| `grpc-streaming-reaction.yaml` | gRPC reaction for microservices integration |
| `profiler-performance.yaml` | Profiler reaction for performance analysis |

### 04-query-patterns/

Learn query patterns for continuous queries. These examples use Cypher; a query's `config.language` selects GQL.

| File | Description |
|------|-------------|
| `filter-and-projection.yaml` | WHERE clauses, RETURN projections, comparison operators |
| `aggregation-queries.yaml` | COUNT, SUM, AVG, MIN, MAX, GROUP BY patterns |
| `multi-source-queries.yaml` | Queries spanning multiple data sources (joins) |
| `time-based-triggers.yaml` | Time-based patterns for absence detection |

### 05-advanced-features/

Advanced configuration options for production use.

| File | Description |
|------|-------------|
| `adaptive-batching.yaml` | HTTP and gRPC adaptive batching for high throughput |
| `multi-instance.yaml` | Running multiple DrasiLib instances |
| `persistent-storage.yaml` | RocksDB indexing and REDB state stores |
| `capacity-tuning.yaml` | Queue and buffer capacity optimization |
| `read-only-deployment.yaml` | Immutable infrastructure patterns |

### 06-real-world-scenarios/

Complete real-world use case examples.

| File | Description |
|------|-------------|
| `iot-sensor-alerts.yaml` | IoT monitoring with threshold alerts |
| `order-exception-handling.yaml` | E-commerce order anomaly detection |
| `absence-of-change.yaml` | Detecting when expected changes don't occur |
| `real-time-dashboard.yaml` | Complete dashboard backend with SSE |

## Running Examples

Build matching local libraries first with `make build-local-plugins-debug`.
These recovery-branch examples disable automatic registry installs: the old
published binaries do not implement the current metadata contract.

Each example can be run with:

```bash
cargo run -- --plugins-dir target/debug/plugins --skip-verification --config examples/configs/<folder>/<filename>.yaml
```

For example:

```bash
cargo run -- --plugins-dir target/debug/plugins --skip-verification --config examples/configs/01-fundamentals/hello-world.yaml
```

The explicit verification override is only for the trusted, unsigned libraries
you just built locally. The configurations keep signature verification enabled;
do not use the override with untrusted plugins or a production deployment.

## Configuration Reference

Server-wide settings are at the root; each entry of `instances` is one hosted
instance, described by its graph definition:

```yaml
apiVersion: drasi.io/v1
host: "0.0.0.0"                    # Server bind address
port: 8080                         # Server port
logLevel: "info"                   # trace, debug, info, warn, error
persistConfig: true                # Write each instance's definition back after API changes

instances:
  - definition:                    # Or definitionFile: path/to/graph.yaml
      version: 1
      instance:
        id: my-instance
      stateStores:                     # Named stores; `memory` always exists
        indexes:
          kind: drasi.state-store/rocksdb
          config: {path: ./data/indexes}
      defaults:
        stateStore: indexes
      sources:
        my-source:
          kind: drasi.source/mock          # The plugin's kind
          config:                            # The plugin's own settings
            dataType: {type: sensorReading}
            intervalMs: 1000
      continuousModels:
        my-query:
          kind: drasi.continuous-model/query
          inputs: [my-source]                # What the component reads, by name
          config:
            query: MATCH (s:SensorReading) RETURN s.sensor_id AS id, s.temperature AS temperature
      reactions:
        my-logger:
          kind: drasi.reaction/log
          inputs: [my-query]
          config:
            defaultTemplate:
              added: {template: "[ADD] {{after.id}}"}
    parameters: {}                 # Values of the definition's parameters for this run
```

Each plugin's settings are named and checked by the schema the plugin
publishes: `GET /api/v1/plugins/kinds/{kind}/schema`, or the whole definition
schema at `GET /api/v1/instances/{instanceId}/definition/schema`.

### Environment Variables

All configuration values support environment variable interpolation:

```yaml
host: "${SERVER_HOST:-0.0.0.0}"    # With default
password: "${DB_PASSWORD}"          # Required (fails if not set)
```

## API Access

Once running, access the server at:

- `GET /health` - Health check
- `GET /api/v1/openapi.json` - OpenAPI specification
- `GET /api/v1/docs/` - Swagger UI
- `GET /api/v1/instances/{instanceId}/sources` - List sources
- `GET /api/v1/instances/{instanceId}/continuous-models` - List the continuous models (Continuous Queries included)
- `GET /api/v1/instances/{instanceId}/reactions` - List reactions

## License

Copyright 2025 The Drasi Authors. Licensed under the Apache License, Version 2.0.
