# GPU Cluster Lab: Drasi Server hosting

[server.yaml](server.yaml) hosts the lab's graph, [gpu-demo.yaml](../shared/gpu-demo.yaml),
as the `gpu-demo` instance of the stock `drasi-server`. It is the same
definition the [embedded runtime](../embedded/README.md) runs. It does **not**
run the lab yet: see [What is missing](#what-is-missing).

## Build and validate

From `drasi-server`, with `CARGO_TARGET_DIR` pointing at its `target`:

```sh
cargo build --locked --bin drasi-server
cargo build --locked --manifest-path examples/gpu-cluster-lab/shared/crates/native/Cargo.toml \
  --lib --features dynamic-plugin
cargo build --locked --manifest-path ../drasi-core/Cargo.toml --lib --features dynamic-plugin \
  -p drasi-continuous-query -p drasi-continuous-policy -p drasi-continuous-optimizer \
  -p drasi-source-postgres -p drasi-bootstrap-postgres -p drasi-reaction-sse
```

Copy the seven libraries into `examples/gpu-cluster-lab/server/.build/plugins`,
naming the lab's `libdrasi_gpu_native.dylib` (`.so` on Linux) so that the Server
loads it, then from `examples/gpu-cluster-lab/server`:

```sh
GPU_STATE_DIR=... PGHOST=... REPLICATION_PASSWORD=... PLAN_ENDPOINT=... INTERNAL_TOKEN=... \
  ../../../target/debug/drasi-server validate --config server.yaml --plugins-dir .build/plugins
```

All seven plugins load and every component compiles except
`input-configuration`, whose `gpu-postgres-json` middleware the stock Server
does not register.

## What is missing

- **The middleware.** `input-configuration` decodes the PostgreSQL JSON columns
  and labels each row with its table through `gpu-postgres-json`
  ([postgres.rs](../shared/crates/native/src/postgres.rs)), which the host that
  builds the query plugin registers. The Server registers only Drasi Core's
  middleware.
- **The bootstrap boundary.** The `configuration` continuous model starts from the
  database snapshot the host confirms and sends over `input-configuration`'s
  control channel ([embedded/src/main.rs](../embedded/src/main.rs)). The Server
  sends no such notification, so `configuration` would publish nothing.
- **Runtime observations.** `runtime-status` reports readiness from the
  observations the host sends it (`controlInputs: [input-configuration]`); the
  Server sends none, so the UI would never report the scenario ready.
- **The control service.** Scenario resets stop and rebuild the instance through
  the embedded runtime's `/internal/runtime/{stop,start}` routes.

Each needs either a Server feature or a change to the lab's plugin (for
example, the configuration continuous model taking its input's starting state
instead of a host boundary); neither is decided.
