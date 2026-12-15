# PostgreSQL examples

These examples read PostgreSQL through one `drasi.source/postgres-changes` source per
database, which names a `drasi.bootstrap-provider/postgres-snapshot` bootstrap provider for the
queries' initial rows. Their configurations are graph definitions:

| Example | Configuration |
|---|---|
| CDC complete | `../configs/02-sources/postgres-cdc-complete.yaml` |
| Order exceptions | `../configs/06-real-world-scenarios/order-exception-handling.yaml` |
| Getting Started | `../getting-started/server-config.yaml` |
| Getting Started steps 3–6 | `../getting-started/configs/getting-started-step-{3,4,5,6}.yaml` |

Edit them like any other definition.

## Build the matching local runtime

Use the current sibling Core checkout and the same target directory for the
Server and the separately built plugin libraries. From `drasi-server`:

```bash
export CARGO_TARGET_DIR="$PWD/target"
cargo build --locked --bin drasi-server
(
  cd ../drasi-core
  cargo build --locked --lib --features dynamic-plugin \
    -p drasi-source-postgres \
    -p drasi-bootstrap-provider-postgres \
    -p drasi-source-http \
    -p drasi-bootstrap-provider-http \
    -p drasi-continuous-model-query \
    -p drasi-reaction-log -p drasi-reaction-http -p drasi-reaction-sse
)
```

Use `--offline` when dependencies are already available. Follow the repository's
normal platform/toolchain setup, including its jq library settings on macOS.
Build UI assets with `make build-ui` if you also need the embedded Server UI.

## Run a configuration

The connection settings of a source and its bootstrap provider are environment
references, `${env:DRASI_PG_<SOURCE>_<FIELD>}`, where `<SOURCE>` is the
source's name in upper case with underscores and `<FIELD>` is `HOST`, `PORT`,
`DATABASE`, `USER`, `PASSWORD`, `SSL_MODE`, `PUBLICATION` or `SLOT_NAME`.
Tables, table keys and transaction limits are literals in the definition. Keep
the values in the process environment or a suitable secret store, not in
committed YAML. For the numbered steps the source is `my-postgres`, so the
variables start with `DRASI_PG_MY_POSTGRES_`; CDC complete uses `app-database`
and order exceptions `orders-db`.

```bash
export DRASI_PG_POSTGRES_MESSAGES_HOST=localhost DRASI_PG_POSTGRES_MESSAGES_PORT=5432 \
  DRASI_PG_POSTGRES_MESSAGES_DATABASE=getting_started DRASI_PG_POSTGRES_MESSAGES_USER=drasi_user \
  DRASI_PG_POSTGRES_MESSAGES_PASSWORD='your-configured-password' \
  DRASI_PG_POSTGRES_MESSAGES_SSL_MODE=prefer \
  DRASI_PG_POSTGRES_MESSAGES_PUBLICATION=drasi_getting_started_pub \
  DRASI_PG_POSTGRES_MESSAGES_SLOT_NAME=drasi_getting_started_slot
target/debug/drasi-server \
  --config examples/getting-started/server-config.yaml \
  --plugins-dir target/debug --skip-verification
```

`../getting-started/scripts/start-server.sh` sets these for the Getting Started
example. Use `--skip-verification` only for the deliberately matched local build.

The configured publication and logical slot must already exist and cover the
selected tables, and the publication must not publish TRUNCATE (create it
`WITH (publish = 'insert, update, delete')`); the source refuses one that does.
Bootstrap opens a separately owned temporary exported snapshot; it does not
reset, recreate, drop or assume managed ownership of the configured slot.

## Mixed PostgreSQL/HTTP initialization

Trading keeps its queries in `../trading/app/src/services/queries.ts`. The
Server starts the instance from `../trading/server/trading-sources-only.yaml`,
a graph definition with the PostgreSQL and HTTP sources and their bootstrap
providers. At startup the app merges its `drasi.continuous-model/query` queries and its
SSE reaction into that definition with one
`PUT /api/v1/instances/{instanceId}/definition?mode=merge&expectedRevision=N`
request. It does not create one PostgreSQL source per query. Existing entries
with the same names must match the app's; otherwise setup fails and writes
nothing.

Bootstrap providers are named definition entries: one per source
(`drasi.bootstrap-provider/postgres-snapshot` or `drasi.bootstrap-provider/http`, named
`<source>-bootstrap`) that the source names in its `bootstrap.provider`. A query
with both PostgreSQL and HTTP inputs bootstraps from both sources.

Trading's real API exposes the original 50-price JSONL seed at
`/api/initial-prices`. HTTP bootstrap reads it before live prices begin.
The price generator waits for all real queries to be Running. HTTP snapshots
have no atomic replay cursor: this application ordering is not a durable or
gap-free HTTP recovery protocol.

## Isolated end-to-end qualification

These commands require Podman and the built binaries/libraries above. They create
fresh databases, unique configured slots, loopback ports and new instance state,
then stop their processes and remove only their own resources. Evidence
directories must not already exist. No installed demo `.env`, reset script,
database, slot or state directory is used.

```bash
python3 examples/postgres/qualify.py \
  --server target/debug/drasi-server --plugins target/debug \
  --evidence /tmp/postgres-proof

python3 examples/postgres/qualify-trading.py \
  --server target/debug/drasi-server --plugins target/debug \
  --evidence /tmp/trading-proof
```

The first covers all seven PostgreSQL-only configurations, reading the queries'
results through an SSE reaction it adds to each (the Server serves no query
results): snapshots, shared
live CDC, timed inactivity queries and order-exception HTTP output. The second
invokes the actual Trading app setup code, real Trading API, all eleven
queries, live PostgreSQL/price joins, aggregates, rollback exclusion and real SSE.
It also verifies idempotent app setup, stopped readers and surviving configured
slots before deleting its isolated database container. The Trading API's Python
requirements and app dependencies must be installed; `--python` can select a
prepared virtual environment.

Core's focused static/dynamic composition proof is
`drasi-host-sdk --test postgres_http_bootstrap -- --ignored --test-threads=1`.
It runs on both Tokio flavors, including a held HTTP snapshot with concurrent
PostgreSQL writes, feedback fencing, live changes, memory reinitialization and
actual child retirement hold/resume. Build the four PostgreSQL/HTTP libraries first
and set `CARGO_TARGET_DIR` or `DRASI_NATIVE_PLUGIN_DIR`.

The GPU Cluster Lab (in the sibling Drasi Core checkout,
[`examples/lib/gpu-cluster-lab`](../../../drasi-core/examples/lib/gpu-cluster-lab/))
reads whole PostgreSQL transactions through `drasi.source/postgres-transactions` and a
managed replication slot; its launcher's `./demo check --postgres-input` checks
that path. These row examples do not substitute for whole-transaction delivery. Native
schema-discovery integration remains separate work, and cold reconstruction with
undrained persistent input pipes is not qualified by these memory/reconciliation
tests.
