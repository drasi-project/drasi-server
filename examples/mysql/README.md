# MySQL source and stored-procedure reaction

This example runs one MySQL source, two continuous queries and a
stored-procedure reaction inside one Server instance. The queries have
different filters and both read the one source.

`server.yaml` holds the instance's graph definition; edit it like any other
definition. The source (`drasi.source/mysql-transactions`) names its bootstrap provider
(`mysql-source-bootstrap`, `drasi.bootstrap-provider/mysql-coordinated`), and the
reaction (`mysql-procedures`, `drasi.reaction/mysql-storedproc`) reads both queries.

The source's progress and the reaction's delivery tracking are kept in the
persistent store `main` (`drasi.state-store/rocksdb`, under `./data/mysql`).
Persistent data is keyed by its owner's ID, so the instance also has a
persistent configuration store (`configurationStore`), which keeps the
component IDs across restarts: the definition seeds it on the first start,
and the stored configuration is used after that. The queries keep their state
in memory, so the reaction reads them with `deliveryGuarantee: atLeastOnce`.

## Build

Use the sibling Core checkout matching this Server. Independently built
libraries are required; rebuilding Server alone does not update them. From
`drasi-server`, with the shared `CARGO_TARGET_DIR` pointing at its `target`:

```sh
cargo build --offline --locked --manifest-path ../drasi-core/Cargo.toml \
  -p drasi-source-mysql \
  -p drasi-bootstrap-provider-mysql \
  -p drasi-continuous-model-query \
  -p drasi-reaction-storedproc-mysql \
  -p drasi-reaction-sse --features dynamic-plugin
cargo build --offline --locked --bin drasi-server
```

Each deployment field is a JSON environment reference, resolved when the
component is built and never written into the definition:
`DRASI_MYSQL_<FIELD>` for the source (`host`, `port`, `database`, `user`,
`password`, `sslMode`, `serverId`, `tables`, `startFrom`) and
`DRASI_MYSQL_REACTION_<FIELD>` for the reaction (`host`, `port`, `database`,
`user`, `password`, `sslMode`, `defaultTemplate`). A camelCase field becomes
upper snake case, for example `DRASI_MYSQL_SSL_MODE`.

The source selects `items` and starts from a coordinated snapshot
(`startFrom: snapshot`); the bootstrap provider gives each query its initial
rows. Only `drasi.source/mysql-transactions` pairs with a coordinated bootstrap
provider: `drasi.source/mysql-changes` refuses `startFrom: snapshot`. The reaction's
templates are parameter-only, for example:

```text
CALL effect({{param output.alias}},{{param operation}},{{param after.id}},{{param after.value}})
```

See the [source](../../../drasi-core/components/sources/mysql/README.md),
[bootstrap](../../../drasi-core/components/bootstrap-providers/mysql/README.md)
and [reaction](../../../drasi-core/components/reactions/storedproc-mysql/README.md)
guides for full connection, retention, locking and delivery contracts.

## Isolated end-to-end qualification

The wrapper provisions only a new, uniquely named Podman `mysql:8.4` container.
It creates its own database, tables and procedure; uses loopback-only ephemeral
ports, a random test password, a new working directory and copied matching
libraries; and removes only its recorded container ID and owned anonymous
database volumes. It records exact mount/volume ownership in
`resource-ownership.json` before removal and verifies that those volumes are gone.
It does not read demo
environment files, reuse installed databases, reset binlogs, or alter retention.
An existing evidence directory is rejected.

```sh
python3 examples/mysql/qualify.py \
  --server target/debug/drasi-server \
  --plugins target/debug \
  --evidence /tmp/drasi-mysql-qualification-unique
```

The wrapper runs the checked-in definition with an SSE reaction of its own
added (`qualification-results`), through which it reads the queries' results:
the Server serves no query results itself. It checks
both initial query results, multi-statement update/insert/delete fan-out,
parameterized procedure effects, rollback exclusion with a committed barrier,
offline writes and fresh memory initialization after a Server restart, resumed
delivery, and server-observed connection cleanup. Evidence includes library
hashes, the non-secret configuration it ran, Server logs and observations.
Core's Host SDK test `mysql_components` separately exercises the libraries on
current-thread and multithreaded Tokio runtimes.

The Host matrix also checks repeated fixture runs and failed database startup
without leaking owned volume count or data. The CLI failure-path regression is:

```sh
python3 -B -m unittest discover -s examples/mysql -p test_qualify.py -v
```

Set `DRASI_MYSQL_FIXTURE_RECORDS` to retain fixture ownership records in a chosen
evidence directory. These checks never prune unrelated volumes or images.

## Boundaries

These are ordinary in-memory queries, not whole-transaction or durable input-pipe
qualification. Each row may be observed separately. Source-specific row positions
support safe partial replay while required binlog history remains; no retention
setting is changed. Coordinated initialization requires InnoDB and explicit
permission for the brief server-wide read lock.

Initial snapshots populate the real query results, not a replay of historical
procedure calls. The reaction reports `Handled` only after its submitted
commands finish, but has no atomic destination cursor or exactly-once promise.
A failed procedure may already have effects; a submitted call is not blindly
retried. Memory restart reconstructs query state, not external destination state.

The source exposes its actual captured catalog through DrasiLib's shared
source-schema reader, independently of pending replication reads. Factory
configuration schema endpoints are not database schema discovery. Native cursor
formats and the older legacy row tokens are intentionally distinct. This example
does not claim GTID failover, MariaDB support, or cold persistent-input-pipe restart.
The checked-in definition uses username/password settings resolved when the
components are built.
