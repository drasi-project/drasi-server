# SQL Server source and stored-procedure reaction

**Implementation available; real SQL Server qualification remains blocked on the
current ARM64 Podman host. Do not treat this example as production-qualified.**

`server.yaml` holds the instance's graph definition: one CDC source (`items`,
`drasi.source/mssql-changes`, with its bootstrap provider `items-bootstrap`,
`drasi.bootstrap-provider/mssql-coordinated`) feeding two independent continuous
queries, and an awaited stored-procedure reaction (`effect`,
`drasi.reaction/mssql-storedproc`) that reads `all`.

Build the SQL Server source, bootstrap and stored-procedure reaction libraries
from the matching `drasi-core` checkout with `dynamic-plugin`
(`drasi-source-mssql`, `drasi-bootstrap-provider-mssql`, `drasi-reaction-storedproc-mssql`,
plus `drasi-continuous-model-query`), then start the Server with that file.

Each deployment setting is a JSON environment reference, not a credential in
the definition: `DRASI_MSSQL_<SETTING>` for the source (`HOST`, `PORT`,
`DATABASE`, `USER`, `PASSWORD`, `ENCRYPTION`, `TRUST_SERVER_CERTIFICATE`,
`TABLES`, `BARRIER_TABLE`) and `DRASI_MSSQL_REACTION_<SETTING>` for the
reaction (the same connection settings and `DEFAULT_TEMPLATE`). For example an
added template is `EXEC dbo.ApplyEffect {{param operation}},{{param after.id}},{{param after.value}}`.

Use a database with CDC enabled and SQL Server Agent running. The example selects
`dbo.Items(id int primary key, value int)` and labels it `Items`. Its administrator
must also provision a separate CDC-enabled `dbo.DrasiBarrier(token uniqueidentifier
primary key)` table and set `DRASI_MSSQL_BARRIER_TABLE` to `"dbo.DrasiBarrier"`.
Application credentials need selected-table and CDC SELECT/catalog visibility,
INSERT/DELETE on the barrier table, and EXECUTE on configured procedures. Normal
operation does **not** require sysadmin or permission to kill sessions.

The bootstrap holds table read locks, inserts a uniquely identified marker through
a separate connection, waits for CDC to capture it, reads the locked tables, then
commits. A sampled CDC maximum alone is not a consistent snapshot boundary. The
barrier blocks table writers for the bounded snapshot duration.

This example deliberately uses memory indexes: restart reconstructs both queries
from SQL Server. Only the reaction's delivery tracking is kept in the
persistent store `main` (under `./data/server-mssql`); because persistent data
is keyed by its owner's ID, the instance keeps its configuration, with the
component IDs, in a persistent configuration store (`configurationStore`),
which the definition seeds on the first start. It does not imply persistent query state, once-only external
effects, automatic expired-CDC recovery, or cancellation of a running procedure.
Timeout/failed stop retains SQL work for cleanup; it is not a successful stop.
An interrupted procedure may already have committed effects and is not retried.

The real Host fixture is
`drasi-core/components/host-sdk/tests/mssql_components`; it fails rather
than skipping when a real SQL Server cannot start. See the
[source](../../../drasi-core/components/sources/mssql/README.md),
[bootstrap](../../../drasi-core/components/bootstrap-providers/mssql/README.md) and
[reaction](../../../drasi-core/components/reactions/storedproc-mssql/README.md)
READMEs for capability and qualification limits.

For an explicitly approved external SQL Server, the
[qualification fixture instructions](../../../drasi-core/components/host-sdk/tests/fixtures/mssql/README.md)
list every required connection/credential reference and DBA permission.
External mode requires an isolated pre-provisioned `drasi_native_...` database,
an ownership marker, and fresh owned schema namespaces. It never creates or drops
an external database. The newly authored extended scenarios are not qualified
until executed against that approved real environment.
