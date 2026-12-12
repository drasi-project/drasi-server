# GPU Cluster Lab: shared application

Reusable application assets for the [embedded demo](../embedded/README.md) and
the future [Drasi Server-hosted demo](../server/README.md).

| Path | Contents |
|---|---|
| `crates/contracts/` | Domain types, validation, profiles, fingerprints and starting fixtures. |
| `gpu-demo.yaml` | The lab's graph definition: every component, its settings and inputs. The embedded runtime and the Server configuration both run it. |
| `policies/` | Rego bundle evaluated by Core's `drasi.standard/policy` plugin, written into `gpu-demo.yaml`. Placement and resilience use Core's `drasi.standard/optimization` plugin, configured there too. |
| `crates/simulator/` | Simulated execution and telemetry. |
| `crates/native/` | The lab's plugin (plugin SDK), its tests over the definition, and the `inspect-trace` tool. |
| `crates/control/` | Shared database operations and plan-writing client library. |
| `migrations/` | Database schema, roles, publication and reset-state migrations. |
| `queries/` | The texts of the definition's queries (a test keeps them equal) and reference queries. |
| `ui/` | React dashboard, row contracts and UI tests. |
| `docs/` | Common design and scenario runbook, with current implementation status linked to the embedded guide. |

`Cargo.toml` and `Cargo.lock` define the domain/control workspace.
`crates/native/` keeps its separate workspace and lockfile because it depends on
the sibling Core checkout and parent Server. No dependencies or package versions
were changed for this layout.

The existing binary names are retained without duplicating library packages:
`crates/control/Cargo.toml` points its `gpu-control` binary at
`../embedded/control/main.rs` (relative to this directory), and
`crates/native/Cargo.toml` points its optional `gpu-runtime` binary at
`../embedded/src/main.rs`, which links every plugin the definition names. Their
source code and deployment scripts belong to the embedded version; the plugin
remains independently buildable with `--features dynamic-plugin --lib`, for
Drasi Server.

Native processors and runtime-status output each own a volatile producer identity
for their constructed lifetime, using the actual component ID and native
instance/graph scope when supplied. Derived graph changes retain query
producer-sequence ordering, business timestamps and lineage, but carry the
immediate emitter's increasing logical progress. Wakeup emissions share that
same identity and sequence. Reconstruction creates a new volatile epoch; these
in-memory sample producers do not claim durable recovery ownership.

The embedded runtime links Core's `drasi-source-postgres` and
`drasi-bootstrap-postgres` plugins (`drasi.postgres/transactions` with its
coordinated bootstrap), inside the instance's single graph. The source and the
database query keep their state in the definition's RocksDB store; the
source's committed position carries the dedicated slot identity,
database/schema binding and LSN. There is no separate PostgreSQL service, graph
or private checkpoint store.

This is not a state-transparent rollout onto a pre-migration installation.
Completed PostgreSQL positions without the managed-slot ownership field fail
explicitly rather than guessing a slot or resnapshotting. Preserve the existing
slot, query state and receipts until an explicit transition is selected. Do not
reset/reseed the demo or delete retained state to bypass this failure.

The [embedded development guide](../embedded/README.md#operations-diagnostics-and-development)
documents commands for building and exercising these assets.

The [fresh native PostgreSQL qualification](../embedded/README.md#fresh-native-postgresql-qualification)
runs the actual runtime, control service and matching native libraries against a
new database, slot and state directory. It verifies atomic multi-table CDC and
same-slot recovery across graceful and abrupt runtime restarts without touching
an installed demo. Cold reconstruction with undrained persistent input pipes
remains outside that qualification.
