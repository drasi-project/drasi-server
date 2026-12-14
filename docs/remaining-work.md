# Drasi Server remaining work

This is the list of known, open work for Drasi Server on the current
drasi-core: one plugin ABI (`drasi_plugin_abi::ABI_VERSION`, 0.1.0), and each
hosted instance is one graph definition of sources, bootstrap providers,
continuous models (Continuous Queries included), reactions and services.
Work owned by drasi-core is tracked in the
[DrasiLib remaining work](../../drasi-core/lib/docs/computation-graph-remaining-work.md)
and is linked from here only where it affects the Server. Work in
test-infra and learning-drasi-server that runs against the Server is under
[Cross-repository work](#cross-repository-work).

Checked against drasi-server `8514578` and drasi-core `dac11b50a`
(13 December 2026). There are no users: nothing here keeps compatibility with
earlier configurations, APIs or stored formats, or adds migration help.

**How to read an entry.** Each open entry gives its **kind**, **area**,
**priority** and **effort**, then what is wrong and why it matters, the
evidence, what remains, and **Done when** (a testable end state).

- **Kinds:** **bug** (wrong behaviour), **gap** (behaviour that is missing),
  **cleanup** (code or docs that break the repository's rules without changing
  behaviour), **test** (behaviour that exists but has no trustworthy test
  evidence), **decision** (needs the user's choice before work starts; the
  options and their effect on a user are listed).
- **Priority:** **High** for correctness, data-loss and security bugs, for
  decisions the user has already made, and for work that blocks required
  examples or CI; **Medium** for cleanup, duplication and missing tests;
  **Low** for speed and nice-to-have improvements.
- **Effort:** Small (hours), Medium (a day or two), Large (several days).
- **Closed entries** keep their anchors in the
  [Closed entries](#closed-entries) table at the end.

## Summary: what is open

**High**

- [SW-43](#sw-43) Drop rule IDs from the Server, the Web UI and the VS Code extension (decision D2).
- [SW-44](#sw-44) camelCase values in what the Server publishes (decision D4).
- [SW-05](#sw-05) A replayed request is found by scanning the journal, and its body is never compared.
- [SW-45](#sw-45) The Server accepts a configuration key file that others can read.
- [SW-15](#sw-15) CI, the Docker image and releases cannot build or run this branch.
- [SW-22](#sw-22) Test runners that report success without running anything.
- [SW-26](#sw-26) Server suites that no CI job runs.
- [SW-21](#sw-21) Workflow, failure and restart checks.
- [SW-23](#sw-23) Live example and tutorial acceptance asserts too little.

**Medium**

- API and DrasiLib: [SW-46](#sw-46) `validate`'s own host facts, [SW-47](#sw-47) query-shaped leftovers in the API, [SW-42](#sw-42) removing one durable component, [SW-20](#sw-20) configuration snapshots and permanent values, [SW-16](#sw-16) sources that keep working while paused.
- Persisted instances: [SW-03](#sw-03) write-back error on a status endpoint, [SW-08](#sw-08) untested paths.
- Cleanup: [SW-49](#sw-49) duplication in the Server, [SW-50](#sw-50) three graph-change parsers in the clients, [SW-51](#sw-51) compatibility and migration code, [SW-52](#sw-52) dead code and stale comments, [SW-54](#sw-54) polling live views.
- Docs: [SW-29](#sw-29) plugin documentation, [SW-37](#sw-37) qualification history kept as docs, [SW-53](#sw-53) smaller doc errors.
- Examples: [SW-40](#sw-40) Trading live test, [SW-41](#sw-41) examples and scripts not run since the move, [SW-57](#sw-57) GPU lab UI lockfile.
- Status: [SW-65](#sw-65) a degraded component shown as running.
- Tests: [SW-18](#sw-18) container and application suites, [SW-32](#sw-32) plugin logs at the log API, [SW-36](#sw-36) reaction results metric, [SW-55](#sw-55) flaky tests, [SW-56](#sw-56) VS Code integration tests, [SW-58](#sw-58) observability coverage lost with the removed suites.
- Release and `main`: [SW-64](#sw-64) `main`'s Server and test-infra changes this branch lacks (High before this branch replaces `main`).
- Cross-repository: [SW-60](#sw-60) test-infra baselines, [SW-61](#sw-61) names and compatibility leftovers in test-infra and learning-drasi-server.

**Low**

[SW-04](#sw-04) write-back coalescing, [SW-66](#sw-66) one unexplained stop after ready, [SW-28](#sw-28) Trading dialog test,
[SW-33](#sw-33) custom plugin deployment recipe, [SW-34](#sw-34) OTLP log
export, [SW-48](#sw-48) start and stop of bootstrap providers and services,
[SW-59](#sw-59) live-view port and programs that build their own instances.

**Decisions for the user**

- [SW-62](#sw-62) `role` in `/status` and `/runtime` (on hold with the plugin and component taxonomy).
- [SW-63](#sw-63) One syntax for environment references in Server settings.

Decision D3 (remove `failureScope` and Garnet `durability`) needs no Server
change: `git grep -i "failureScope\|processRestart\|garnet"` finds nothing in
`src/`, `examples/`, `tests/`, `README.md`, `CLAUDE.md` or `docs/` (outside this
file). It is drasi-core work.

| Work area | Entries |
|---|---|
| Decided changes | [SW-43](#sw-43), [SW-44](#sw-44) |
| Correctness and security | [SW-05](#sw-05), [SW-45](#sw-45) |
| Server API and DrasiLib | [SW-46](#sw-46), [SW-47](#sw-47), [SW-48](#sw-48), [SW-42](#sw-42), [SW-20](#sw-20), [SW-16](#sw-16) |
| Persisted instances | [SW-03](#sw-03), [SW-04](#sw-04), [SW-08](#sw-08) |
| Clients and live views | [SW-50](#sw-50), [SW-54](#sw-54), [SW-59](#sw-59) |
| Code cleanup | [SW-49](#sw-49), [SW-51](#sw-51), [SW-52](#sw-52) |
| Documentation | [SW-29](#sw-29), [SW-37](#sw-37), [SW-53](#sw-53) |
| Examples | [SW-40](#sw-40), [SW-41](#sw-41), [SW-57](#sw-57), [SW-33](#sw-33), [SW-28](#sw-28) |
| Observability | [SW-32](#sw-32), [SW-34](#sw-34), [SW-36](#sw-36), [SW-58](#sw-58) |
| Build, CI and qualification | [SW-15](#sw-15), [SW-18](#sw-18), [SW-21](#sw-21), [SW-22](#sw-22), [SW-23](#sw-23), [SW-26](#sw-26), [SW-55](#sw-55), [SW-56](#sw-56), [SW-64](#sw-64) |
| Cross-repository | [SW-60](#sw-60), [SW-61](#sw-61) |
| Decisions | [SW-62](#sw-62), [SW-63](#sw-63) |

## Decided changes

<a id="sw-43"></a>

### Drop rule IDs from the Server, the Web UI and the VS Code extension (SW-43)

**Kind:** gap (user decision D2, 12 December 2026). **Area:** Server API, CLI,
Web UI, VS Code extension. **Priority:** High. **Effort:** Small, after
drasi-core.

**What is wrong.** The user decided to drop compatibility rule IDs (`M1.a`,
`R3` and so on) from everything a user sees. The Server still carries them
and adds them itself:

- `src/config/validation.rs:18-40` (`describe`, `line`) appends `[rule]` to a
  message when DrasiLib's text does not already contain it, found by matching
  the message text. It formats every API and CLI refusal (review 4, DL2).
- `src/api/shared/error.rs:129,138` copies `DefinitionIssue.rule` into each
  `issues[]` entry of an error response.
- The Web UI shows it as the diagnostic code
  (`ui/src/components/definition/DefinitionEditor.tsx:78`,
  `ui/src/api/definition.ts:92-93`), and so does the VS Code extension
  (`dev-tools/vscode/drasi-server/src/codelens-provider.ts:122`,
  `src/models/common.ts:11-12`).
- Tests assert rule IDs: `src/config/validation.rs:226-254`,
  `src/api/shared/error.rs:439-460`, `src/instance_host.rs:203`.

**What remains.** drasi-core removes `DefinitionIssue.rule` and the bracketed
IDs from its messages (tracked in the DrasiLib remaining work). Then: delete
`describe` and `line` and use DrasiLib's `Display`; remove `rule` from
`IssueDetail` and the OpenAPI schema; remove the field and its display from
the Web UI and the extension; change the tests to assert each issue's
location and message.

**Done when:** no API response, CLI message, Web UI or VS Code diagnostic
shows a rule ID; `git grep -n "\.rule\b\|rule?:" src ui/src dev-tools/vscode/drasi-server/src`
finds nothing; `cargo test` and `npm test` in `ui/` and the extension pass.

<a id="sw-44"></a>

### camelCase values in what the Server publishes (SW-44)

**Kind:** gap (user decision D4, 12 December 2026). **Area:** Server API,
settings, clients. **Priority:** High. **Effort:** Small to medium.

**What is wrong.** D4 makes the stored and published configuration record
camelCase throughout. Role and kind strings are done. What remains on the
Server side:

- The Server relays DrasiLib's configuration change record (`GET …/changes`)
  and the definition schema (`GET …/definition/schema`). Their values still
  include PascalCase variants from drasi-contracts, for example `Literal` and
  `Reference` (`drasi-core/components/contracts/schemas/configuration-change.schema.json:926-961`).
  The Server passes them through; when drasi-core changes them, the OpenAPI
  examples and any client that reads these values must follow.
- The Server's own `ConfigValue` serializes an environment reference as
  `{kind: EnvironmentVariable, name, default}`
  (`src/api/models/config_value.rs:19,31,49-51,74`), and the VS Code schema
  repeats it (`dev-tools/vscode/drasi-server/src/drasi-schema.ts:147,160`).
  Whether that object form stays at all is decision [SW-63](#sw-63).

**What remains.** After drasi-core's change, regenerate the OpenAPI document,
update the examples in `src/api/v1/openapi.rs` and any client parser of change
values, and make every enum value the Server itself writes camelCase (or
remove the object form, per SW-63).

**Done when:** a test serializes every response and setting type the Server
publishes and finds no PascalCase enum value; `GET /changes` after an edit
shows only camelCase values.

## Correctness and security

<a id="sw-05"></a>

### A replayed request is found by scanning the journal, and its body is never compared (SW-05)

**Kind:** bug. **Area:** Server API (component edits). **Priority:** High
(raised from Medium). **Effort:** Small. Merges review 4 DL1.

**What is wrong.** Before a create, replace or removal, the Server looks for
an earlier change with the same `requestId` by reading the whole change
journal and searching it (`replayed`,
`src/api/v1/handlers/entry_handlers.rs:291-308`, called at `:421`, `:497`,
`:575`). Two problems follow:

- `.ok()` discards `ManagementError::ChangesNotRetained`. Once the journal
  has been pruned, a retried create returns 409 (the component exists) and a
  retried removal returns 404, instead of the original outcome. A client that
  retries after a lost reply sees a failure for a request that succeeded.
- A request ID reused with a different body, or on another component, returns
  the first request's outcome. DrasiLib's own check, which refuses that
  (`ManagementError::RequestConflict`,
  `drasi-core/lib/src/management/journal.rs:395`), is never reached.

**What remains.** Use `DrasiLib::configuration_receipt(request_id)`
(`drasi-core/lib/src/management.rs:1026`), which keeps receipts independently
of journal retention and carries the change (`AcceptanceReceipt.change`).
Compare the receipt's change with the request (or pass the request to
DrasiLib and let it answer a replay or `RequestConflict`), and map a conflict
to 409 `CONFIGURATION_CONFLICT`.

**Done when:** tests show (1) a retried create, replace and removal return the
original change after the journal no longer holds it; (2) a request ID reused
with another body or another component returns 409; (3) the journal is no
longer read for replays.

<a id="sw-45"></a>

### The Server accepts a configuration key file that others can read (SW-45)

**Kind:** bug (security). **Area:** persisted instances
(`configurationStore`). **Priority:** High. **Effort:** Small to medium.
Review 4 DL5.

**What is wrong.** An instance's encrypted redb configuration store is opened
by the Server's own code (`src/managed_configuration.rs:75-139`). It creates a
new key file with mode `0o600` (`:165`), but it reads an existing key file
without checking its owner or mode. The instance host's copy of the same
logic refuses a key file that is not owner-only
(`drasi-core/components/instance-host/src/state.rs:80,134`, `mode & 0o077 == 0`).
A key file readable by other users therefore protects nothing, and the two
openers have drifted.

**What remains.** One opener with one policy, in drasi-core (for example in
`drasi-config-store-redb`), used by both the Server and the instance host:
create with `0o600`, refuse an existing key file that is not owned by the
process user or is readable by group or others, and keep the Server's
existing rules (refuse a missing key for an existing database, refuse a
second key for an open database). Until drasi-core has it, the Server can add
the same check to `open`.

**Done when:** a test with a key file of mode `0o644` fails to open with an
error naming the file and the required mode; the Server and instance host
call the same function.

## Server API and DrasiLib

<a id="sw-46"></a>

### `validate` works out host facts separately from the builder (SW-46)

**Kind:** gap. **Area:** CLI (`drasi-server validate`), DrasiLib builder.
**Priority:** Medium. **Effort:** Medium (mostly drasi-core). Review 4 DL3.

**What is wrong.** `validate` compiles each definition and runs DrasiLib's
compatibility check with host facts it builds itself
(`src/config/validation.rs:47-56` `host_facts`, `:116-129` `compile` and
`check_configuration`). A real start derives them inside `DrasiLibBuilder`
(configuration store, predictable IDs, application components, stores), and
`src/instance_host.rs:73-112` configures the run a third way. `validate` can
pass a configuration that the start refuses, or the reverse.

**What remains.** drasi-core adds a call that checks a configured
`DrasiLibBuilder` without building it (compile, derive facts, match). The
Server's `validate` then builds each instance's builder through
`InstanceHost::builder` and calls it; `host_facts` is deleted.

**Done when:** `validate` and a start give the same result for every
document in `tests/example_configs_validation_test.rs`, including one that
needs a configuration store or predictable IDs; `host_facts` is gone.

<a id="sw-47"></a>

### Query-shaped leftovers in the API (SW-47)

**Kind:** cleanup. **Area:** Server API. **Priority:** Medium. **Effort:**
Medium. Review 4 Q2, Q3 and DL7 (Q1 is done: every collection has start,
stop, events and logs).

**What is wrong.** User decision D1 (12 December) made every component
collection equal. Some code still treats sources, continuous models and
reactions as the only components:

- `InstanceListItem` counts only those three (`src/api/v1/handlers/mod.rs:203-219`).
- Not-found codes exist only for them
  (`entry_handlers.rs:82-85`; bootstrap providers and services get
  `COMPONENT_NOT_FOUND`).
- A status's `errorMessage` is filled only for them
  (`entry_handlers.rs:661-678`, `get_*_info_by_name`); a failed bootstrap
  provider or service reports no message.
- `src/server.rs:1049` calls `current_config()` only to read the instance ID;
  `src/server.rs:620` already uses `core.config().id`.
- `src/lib.rs:60` re-exports `DrasiLibConfig as ServerConfig`; nothing uses it
  and it is misleading (the Server's configuration is `DrasiServerConfig`).
- The same components are addressed through two enums, `Collection`
  (`entry_handlers.rs:41`) and `Role` (`component_handlers.rs:61`), with
  `section_noun` (`entry_handlers.rs:91`) repeating `Collection::noun`.

**What remains.** Use component-generic DrasiLib calls (status, error
message, listing by section) for every collection; one not-found code per
collection or one generic code for all; counts per section; one enum for the
collections; delete the alias and the `current_config()` call.

**Done when:** `component_api_tests.rs` checks counts, not-found codes and
error messages for all five collections; `git grep -n "ServerConfig\|current_config" src`
finds nothing; one enum remains.

<a id="sw-48"></a>

### Start and stop of bootstrap providers and services answer 501 (SW-48)

**Kind:** gap. **Area:** Server API, DrasiLib. **Priority:** Low. **Effort:**
Small after drasi-core.

**What is wrong.** `POST …/bootstrap-providers/{id}/start|stop` and
`…/services/{id}/start|stop` answer 501 `OPERATION_NOT_SUPPORTED`
(`lifecycle_unsupported`, `src/api/v1/handlers/component_handlers.rs:182-191`),
because DrasiLib starts and stops only sources, continuous models and
reactions ([CW-146](../../drasi-core/lib/docs/computation-graph-remaining-work.md#cw-146)).
The routes exist so every collection has the same shape.

**What remains.** When CW-146 lands, call DrasiLib's generic start and stop
for every collection and remove `lifecycle_unsupported`; update the OpenAPI
description (`src/api/v1/openapi.rs:197`).

**Done when:** `every_collection_has_lifecycle_events_and_logs`
(`src/server/component_api_tests.rs:540`) starts and stops a bootstrap
provider and a service and sees their status change.

<a id="sw-42"></a>

### Removing one durable component from a running instance is refused (SW-42)

**Kind:** gap. **Area:** Server API, DrasiLib. **Priority:** Medium.
**Effort:** Large (drasi-core).

This entry used to collect everything left after the move to definitions.
Those parts are now [SW-50](#sw-50) (clients), [SW-59](#sw-59) (live views),
[SW-41](#sw-41) (unverified runs), [SW-58](#sw-58) (tests not restored) and
[SW-20](#sw-20) (init wizard).

**What is wrong.** Removing a component whose recovery state is in a durable
store is refused while the instance runs, even with `?retire=true`: DrasiLib
retires a recovery domain only as a whole, from a stopped instance with a
durable configuration store, and plans no partial removal. The Server
explains this in its 409 `CONFIGURATION_TRANSITION_REQUIRED` message
(`src/api/v1/handlers/entry_handlers.rs:609-625`), raised from DrasiLib's
`RecoveryTransitionRequired`
(`drasi-core/lib/src/management/transitions.rs:12`). A user cannot remove one
durable query from a running instance. `README.md:735` points here.

**What remains.** DrasiLib support for retiring one component's recovery
state (drasi-core). Then the Server's removal works with `retire=true` and
its special message goes.

**Done when:** a test removes one durable continuous model from a running
instance with `?retire=true`, the rest keep running, and its data is gone
after a restart.

<a id="sw-20"></a>

### The Server API does not expose configuration snapshots or permanent values (SW-20)

**Kind:** gap. **Area:** Server API, Web UI, CLI. **Priority:** Medium
(lowered from High). **Effort:** Medium.

The earlier text (native workflows, solution templates, UUID seeding, UI
lifecycle controls) is done or removed: instances are definitions, edits are
definition changes, and the Web UI has start and stop buttons
(`ui/src/components/canvas/NodeShell.tsx:126-129`).

**What is wrong.** DrasiLib has management operations that no Server route
reaches:

- named configuration snapshots: `list_configuration_snapshots`,
  `snapshot_desired_configuration`, `load_configuration_snapshot`,
  `restore_configuration_snapshot`, `delete_configuration_snapshot`
  (`drasi-core/lib/src/management.rs:1080-1160`);
- `make_values_permanent` (`drasi-core/lib/src/management/apply.rs:1054`).

`git grep -n "configuration_snapshot\|make_values_permanent" src` finds
nothing. Also, `drasi-server init` writes a fixed starter definition
(`src/init/builder.rs:24-92`); a schema-driven wizard could use
`GET …/definition/schema`.

**What remains.** Routes for the snapshot operations with `requestId` and
`expectedRevision`, and for permanent values, with OpenAPI entries and tests;
then Web UI controls. The schema-driven `init` is optional.

**Done when:** a test creates, lists, restores and deletes a snapshot over
HTTP and sees the restored definition; a test makes a value permanent and
reads the changed definition.

<a id="sw-16"></a>

### Some sources keep working while paused (SW-16)

**Kind:** bug (drasi-core plugins). **Area:** plugins. **Priority:**
Medium. **Effort:** owned by drasi-core.

The Server inherits
[CW-96](../../drasi-core/lib/docs/computation-graph-remaining-work.md#cw-96):
some plugins keep their workers running while paused. The Server has no work
of its own.

**Done when:** CW-96 is closed.

## Persisted instances

An instance with a `configurationStore` block is persisted. On first start
DrasiLib seeds the store from the instance's definition; after that the store
is authoritative (a changed YAML is ignored and the seed outcome is logged,
accepted on 10 December 2026). With `persistConfig`, the definition is
written back after each change, keeping only the IDs the author wrote
(`src/persistence.rs:51`, `ExportOptions::authored_ids()`). Tests are in
`src/server/persistence_tests.rs`.

<a id="sw-03"></a>

### Write-back failures are not visible on a status endpoint (SW-03)

**Kind:** gap. **Area:** persisted instances. **Priority:** Medium.
**Effort:** Small.

**What is wrong.** When writing the definition back to YAML fails, the change
stays applied, the error is logged and returned in that response's
`writeBackError` (`src/api/v1/handlers/definition_handlers.rs:249-253,373-377`,
`entry_handlers.rs` `outcome`). The last failure is kept in
`ConfigPersistence::last_write_error` (`src/persistence.rs:42,137-155`), but
nothing reads it, so an operator who missed that response cannot see that the
YAML file is stale.

**What remains.** Show the last write-back error on the instance (for example
in `GET /instances/{id}` or `/health`) and clear it on the next successful
write.

**Done when:** a test makes the YAML path unwritable, edits a component,
sees the error on the status endpoint, restores the path, edits again and
sees it cleared.

<a id="sw-04"></a>

### Write-back is serialized but does not coalesce (SW-04)

**Kind:** gap (speed). **Area:** persisted instances. **Priority:** Low.
**Effort:** Small.

Each change exports the whole definition and writes it under `save_lock`
(`src/persistence.rs:40,109`). Concurrent edits queue one full write each.

**What remains.** Let a queued write export the latest definition once and
skip writes it supersedes.

**Done when:** a test with N concurrent edits sees fewer than N writes and
the file holds the final definition.

<a id="sw-08"></a>

### Untested persisted-instance paths (SW-08)

**Kind:** test. **Area:** persisted instances. **Priority:** Medium.
**Effort:** Medium.

`src/server/persistence_tests.rs` covers seeding once, the store winning on
restart, failing closed without the key, no write-back without
`persistConfig`, references kept in the written file, and authored IDs kept
exactly. Not covered:

| Path | Missing evidence | Blocker |
|---|---|---|
| Unknown commit outcome | 503 `CONFIGURATION_UNCONFIRMED` with the request ID when the store's commit outcome is unknown, and a retry with that ID | A fault-injecting configuration store in Server tests |
| Replay after pruning | The [SW-05](#sw-05) cases | SW-05 |
| Identity provider after restart | The provider is attached to the rebuilt component, not only stored as a reference | None |
| Key file permissions | The [SW-45](#sw-45) case | SW-45 |

**Done when:** each row has a test.

## Clients and live views

<a id="sw-50"></a>

### Three graph-change parsers in the clients, and old names (SW-50)

**Kind:** cleanup. **Area:** Web UI, VS Code extension, React SDK.
**Priority:** Medium. **Effort:** Medium. Review 4 D1 and N2, and the
clients part of the former SW-42.

**What is wrong.**

- Three copies parse the SSE reaction's graph changes:
  `ui/src/api/live-view.ts:26-100`,
  `dev-tools/vscode/drasi-server/src/live-view.ts:21-76` and
  `dev-tools/react/src/client/graph.ts:77-160`. They have drifted: the
  extension does not validate `removedProperties` (`live-view.ts:47`) where
  the others do. Output-alias filtering happens on the Server
  (`src/live_view.rs` `EventFilter`) and again in the clients.
- The React SDK still describes errors with `resourceKind: 'query'`
  (`dev-tools/react/src/client/DrasiClient.ts:146-147`,
  `DrasiSSEClient.ts:278-286`) and says "consumer" where the decided term is
  subscriber (`DrasiSSEClient.ts:422`, `types.ts:129`).
- The served definition schema admits `${...}` references, but the extension
  and the Web UI's YAML editor still relax references locally
  (`dev-tools/vscode/drasi-server/src/drasi-schema.ts:20,171-178`
  `admitConfigReferences`; `ui/src/components/create/YamlConfigEditor.tsx`).

**What remains.** Keep the React SDK's `/client` functions as the one parser
and import them in the Web UI and the extension; filter aliases in one place;
use `continuousModel` and "subscriber"; use the served schema as is.

**Done when:** one implementation of `readGraphChange`/`applyGraphChange`
exists and the three clients' tests pass against it; `git grep -n "'query'\|consumer" dev-tools/react/src`
finds no resource-kind or subscriber use; no local reference relaxation.

<a id="sw-54"></a>

### Live views poll, and a detached task runs from `Drop` (SW-54)

**Kind:** cleanup. **Area:** live views. **Priority:** Medium. **Effort:**
Medium (part drasi-core). Review 4 DL6.

**What is wrong.** Waiting for a revision to apply polls
`management_status` every 50 ms (`src/live_view.rs:290-302`); the relay
retries its upstream every 100 ms
(`src/api/v1/handlers/live_view_handlers.rs:94-115`); and `Drop for LiveView`
(`src/live_view.rs:133-145`) spawns a detached task that sleeps
`RELEASE_AFTER` (5 s, `:83,198`). Review 3 listed sleep-polling waits and
detached `Drop` tasks for removal. The lead also noted that a GPU lab test
harness polls too often; which harness was not recorded (unverified).

**What remains.** An event-driven "revision applied" wait in DrasiLib, a
readiness signal for the relay, and an owned release task that the Server
joins at shutdown.

**Done when:** `git grep -n "sleep" src/live_view.rs src/api/v1/handlers/live_view_handlers.rs`
finds no polling loop, and shutdown waits for (or cancels) the release task.

<a id="sw-59"></a>

### Live views: a taken port, and programs that build their own instances (SW-59)

**Kind:** gap. **Area:** live views. **Priority:** Low. **Effort:** Small to
medium.

**What is wrong.**

- The live-view reaction's port is chosen when an instance's first view
  opens and kept with its configuration (`src/live_view.rs:166-174`). If
  another process has taken that port by the next start, the reaction fails
  and the Server does not choose another.
- Instances a program builds itself and hands to
  `DrasiServer::from_core`/`from_cores` have no live views, because the
  Server did not give them its host or its secret store.

**What remains.** Choose a new port when the stored one is taken; document or
support live views for `from_core` instances.

**Done when:** a test occupies the stored port, restarts the Server and
opens a live view.

## Code cleanup

<a id="sw-49"></a>

### Duplication inside the Server (SW-49)

**Kind:** cleanup. **Area:** Server. **Priority:** Medium. **Effort:**
Medium. Review 4 DL4, D2, D3, D4 and D5.

**What is wrong.**

- The middleware registry is copied:
  `src/instance_host.rs:26` (`middleware_registry`) equals
  `drasi_continuous_query::default_middleware_registry`
  (`drasi-core/components/continuous-models/query/src/lib.rs:75`). Keep one,
  in drasi-core (for example `drasi_middleware::registry()`).
- Two identical `reqwest` clients: `src/api/v1/handlers/source_push.rs:28-46`
  and `live_view_handlers.rs:34-46`.
- Plugin management: the default trusted identity twice
  (`src/server.rs:313-318`, `src/plugin_operations.rs:314-318`;
  `VerificationConfig::effective_identities` exists); the registry-auth
  conversion twice (`server.rs:336-342`, `plugin_orchestrator.rs:364-369`);
  `"ghcr.io/drasi-project"` written in nine places
  (`plugin_operations.rs:60,268,270`, `server.rs:282`, `plugin_install.rs:62`,
  `plugin/install.rs:420,470`, `init/builder.rs:121`, `init/prompts.rs:66`)
  although `config::default_plugin_registry` (`src/config/types.rs:155`)
  exists; two install-from-config paths (`plugin_install.rs:48`
  `auto_install_plugins`, `plugin/install.rs:350` `install_from_config`);
  pass-through shims (`plugin/mod.rs:222-243`).
- Test helpers: plugin-registry builders in `src/test_support.rs`,
  `tests/example_configs_validation_test.rs`,
  `tests/observability_prometheus_test.rs`, `examples/move-a-wall/src/tests.rs`
  and two in the GPU lab; `free_port` in `src/live_view.rs:348`,
  `src/server/definition_tests.rs:179` and
  `tests/observability_prometheus_test.rs:93`.
- `DrasiServerBuilder` repeats `DrasiLibBuilder`'s setters for a hidden
  "primary" instance (`src/builder.rs:66-121`); `add_instance_builder`
  (`:181`) already covers it.

**Done when:** each copy above has one home and the workspace builds and
tests pass.

<a id="sw-51"></a>

### Compatibility and migration code (SW-51)

**Kind:** cleanup. **Area:** settings, CLI, React SDK, docs. **Priority:**
Medium. **Effort:** Medium. Review 4 C1, C2, C3 and C6, and the guidance
review's leftovers. With no users, none of this is wanted (user, 12 December).

**What is wrong.**

- A root `metrics` section, documented as "legacy", sits beside `telemetry`
  (`src/config/types.rs:102,374`; `README.md:448-508`).
- Serde errors for removed fields are rewritten into removal advice by
  matching their text (`src/config/loader.rs:24-41`), and
  `drasi-server --help` says "Remove obsolete --execution-mode flags and
  executionMode configuration fields" (`src/main.rs:54`).
- The React SDK exports legacy SSE result adapters (`sse034ResultAdapter`,
  `createLegacyResultAdapter`, `LegacyResultAdapterOptions`;
  `dev-tools/react/src/client/results.ts:77,161`, `index.ts:31`,
  `types.ts:75`); `DrasiSSEClient` defaults to the legacy format while
  `DrasiClient` does not; `dev-tools/react/docs/migration.md` exists.
- The retired runtime name: `runtime: "computationGraph"`
  (`src/api/v1/handlers/mod.rs:338`, `src/api/shared/responses.rs:52`) and
  "ComputationGraph" in startup output (`src/server.rs:1056,1149`).
- Migration and ABI history in `docs/main-runtime-integration.md`
  ("Persistent-state upgrade" and historical sections),
  `examples/trading/TESTING.md`, `dev-tools/react/docs/testing.md` and
  `dev-tools/react/examples/README.md`.

**What remains.** Remove root `metrics` (or record why it stays), the
error-text rewriting and help text, the legacy adapters and migration doc,
the `runtime` field (or give it a current meaning), and the history text.

**Done when:** `git grep -n -i "legacy\|migrat\|executionMode\|computationGraph" src README.md dev-tools/react/src dev-tools/react/docs docs`
finds no such code or text, and the tests pass.

<a id="sw-52"></a>

### Dead code, unused dependencies and stale comments (SW-52)

**Kind:** cleanup. **Area:** Server. **Priority:** Medium. **Effort:**
Small. Review 4 C5, C7 and N3, and the guidance review.

**What is wrong.**

- Error codes nothing returns (`src/api/shared/error.rs:39-100`): the twelve
  `{SOURCE,CONTINUOUS_MODEL,REACTION}_{CREATE,START,STOP,DELETE}_FAILED`,
  `COMPUTATION_NOT_FOUND`, `COMPUTATION_OPERATION_FAILED`,
  `MANAGED_CONFIGURATION_REQUIRED`, `PLUGIN_INVALID_CATEGORY`;
  `drasi_error_to_status` (`:415`) is used only by tests. (The 500 for an
  unknown not-found type that review 4 found is fixed: `:374-380` maps it to
  `COMPONENT_NOT_FOUND`.)
- Unused dependencies (`git grep` finds no use in `src/` or `tests/`):
  `drasi-instance-host`, `tokio-stream`, `handlebars`, `regex`, `jsonschema`,
  `toml` (`Cargo.toml:66,77,102,104,105,107`).
- `src/api/mappings/mod.rs` documents `sources/` and `reactions/` submodules
  that do not exist (only `core.rs` and `server_settings.rs`).
- `src/api/v1/handlers/entry_handlers.rs:861`: "each reader listed" (the
  term is subscriber).
- `examples/trading/start-demo.sh:170`: "Enable the local [patch.crates-io]
  entries" (the branch uses path dependencies).
- "FFI" names from the removed crate: `scripts/plugin_origin.py:31,100,119`
  (`drasi-ffi-primitives` pin, "SDK/host/FFI" messages) and the `ffi_abi`
  key in `examples/trading/build-local-plugins.sh:256`.
- Plan IDs and task names in code and docs: `src/live_view.rs:19` and
  `CLAUDE.md:303` (CW-94), `README.md:451` (OBS-01), `README.md:735` (SW-42),
  `src/server/lifecycle_tests.rs:232` ("task5").

**Done when:** each item is removed or corrected, `cargo machete` (or
`cargo udeps`) reports no unused dependency, and the build and tests pass.

## Documentation

<a id="sw-29"></a>

### Plugin documentation describes removed ABIs and traits (SW-29)

**Kind:** cleanup. **Area:** docs. **Priority:** Medium. **Effort:** Medium.
Review 4 G2 (this entry used to say these documents were current; they are
not).

**What is wrong.** `docs/plugin-architecture.md` documents what no longer
exists: two ABI families with "0.19.0" (`:14`), `drasi-computation-plugin-abi`
and `-sdk` (`:71-72`), `drasi_lib::sources::Source` and
`SourcePluginDescriptor` (`:85-86`), the `dynamic-plugin` feature (`:17,346`)
and a plugin guide on those traits (`:331-520`, including `todo!()` samples
at `:390-503`). There is one plugin ABI (`drasi_plugin_abi::ABI_VERSION`,
0.1.0; `drasi-core/components/plugin-abi/src/lib.rs:68`), plugins implement
the plugin SDK's factories, and `CLAUDE.md` was corrected on 13 December.
Nothing checks these statements against the code.

**What remains.** Rewrite the document on the plugin SDK (or link to
drasi-core's plugin guide instead of repeating it), and add a test that the
ABI version the docs state equals `drasi_host_sdk::plugins::ABI_VERSION`.

**Done when:** the document names only current crates and traits, and the
version test passes.

<a id="sw-37"></a>

### Qualification history kept as docs (SW-37)

**Kind:** cleanup. **Area:** docs. **Priority:** Medium (raised from Low:
these documents point agents and readers at deleted tests). **Effort:**
Medium. Review 4 G3.

**What is wrong.** Four documents record past qualification work rather than
current behaviour: `docs/observability-baseline.md` (OBS-01 to OBS-06; its
"Remaining completion gates" at `:683-720` list gates that now pass, and
`:310,327,561` discuss drasi-core #1027 as open), `docs/main-runtime-integration.md`,
`docs/engine-prerequisite.md` and `docs/server-security-dependencies.md`. They
link to deleted files such as `tests/observability_compatibility.rs`
(`observability-baseline.md:79,660`) and `tests/single_runtime_test.rs`
(`:699`). Two small behaviours recorded there are still open: two concurrent
first `wait_for_completion` callers can get a spurious "not requested"
error, and shutdown logs "Cannot collect continuous model progress"
(`src/telemetry/progress.rs:19,28`). `docs/superpowers/` holds plans and
specs from an earlier stream (not reviewed).

**What remains.** Keep what describes current behaviour (move it to
`docs/telemetry-configuration.md` or the README), delete the history, and fix
or record the two behaviours as entries here.

**Done when:** no document under `docs/` links to a missing file (a link
check passes) and none describes past qualification runs.

<a id="sw-53"></a>

### Smaller doc errors (SW-53)

**Kind:** cleanup. **Area:** examples, README. **Priority:** Medium.
**Effort:** Small. Review 4 N1 and G4.

**What is wrong.**

- `README.md:379,381` has the heading "Server Settings" twice.
- `examples/configs/05-advanced-features/multi-instance.yaml:51` lists a
  "/api/v1/sources (convenience)" route that does not exist.

The GPU lab's part of this entry is done: the lab (in the sibling Core
checkout, `../drasi-core/examples/lib/gpu-cluster-lab`) says "reaction", and
`grep -rn -i "sink\|/computation"` over it finds nothing outside dependency
lockfiles.

**Done when:** the two README/config errors are fixed.

## Examples

<a id="sw-41"></a>

### Examples and scripts not run since the move to definitions (SW-41)

**Kind:** test. **Area:** examples, integration scripts. **Priority:**
Medium. **Effort:** Medium (needs Podman and network). Merges the
"unverified runs" and React example parts of the former SW-42.

**What is wrong.** These were changed for definitions and for reading
results through SSE reactions but not run since, because they need Podman, a
registry or network packages:

- `examples/postgres/qualify.py`, `examples/mysql/qualify.py`, the Getting
  Started example (`examples/getting-started/scripts/setup-database.sh`,
  `database/init.sql`) and the GitHub webhooks scripts;
- the scripts under `tests/integration`;
- the React examples' browser and live suites;
- `dev-tools/react/examples`, which still targets the published registry
  runtime: its startup scripts and `test/config.test.mjs` expect the former
  configuration template.

The PostgreSQL source refuses a publication that publishes TRUNCATE; the
examples' publications set `publish = 'insert, update, delete'`, also
unverified. The move-a-wall checks (`./demo test`, `check`, `browser`,
`check:about`) passed on 9 December.

**What remains.** Run each with the local build, fix what fails, and bring
the React example onto the current Server and definitions.

**Done when:** each script and suite above passes against the local build,
with the run recorded (date, commits).

<a id="sw-40"></a>

### Trading's live browser test targets the removed API (SW-40)

**Kind:** bug (test). **Area:** examples/trading, CI. **Priority:** Medium.
**Effort:** Medium.

**What is wrong.** `npm run test:live` in `examples/trading/app` runs in
`.github/workflows/react-package.yml:221` on pull requests that touch
`src/**` or `examples/trading/**`, and cannot pass against the current
Server:

- `test/live/run.ts:242-253` configures sources in the removed component
  format (`kind: 'postgres'`, `kind: 'http'` with a `scriptfile` bootstrap)
  and installs pinned registry plugins (`runtime-pins.json`: Server 0.2.1,
  SDK 0.10.0);
- `run.ts:320` waits for components by IDs the Server no longer has;
- `run.ts:58` requires the `docker` CLI, and `run.ts:66` runs
  `test/live/source_provenance.py`, which rejects path dependencies, so a
  checkout using the sibling drasi-core cannot pass;
- `trading.live.spec.ts` posts prices to `/sources/price-feed/events` and
  expects one `POST …/continuous-models` per query; the app now merges its
  continuous models and SSE reaction with one
  `PUT …/definition?mode=merge&expectedRevision=N`
  (`app/src/drasi/ensureTradingResources.ts`).

**What remains.** Rebuild `run.ts` on the path `examples/postgres/qualify-trading.py`
uses (the instance from `server/trading-sources-only.yaml`, local plugins,
the app's setup step); push prices through `POST …/sources/price-feed/push`;
assert the definition merge. Keep the provisioning, CRUD, live and reconnect
coverage that [SW-23](#sw-23) preserves.

**Done when:** `npm run test:live` passes against the local build and in CI.

<a id="sw-57"></a>

### The GPU lab UI lockfile does not match its vendored React SDK (SW-57)

**Kind:** bug. **Area:** the GPU lab (drasi-core `examples/lib/gpu-cluster-lab`). **Priority:** Medium.
**Effort:** Small.

**What is wrong.** `../drasi-core/examples/lib/gpu-cluster-lab/shared/ui/package-lock.json:166-169`
records `sha512-AAzRkf8a…` for `vendor/drasi-react-0.1.0.tgz`, but the file's
SHA-512 is `7E0u+fFe…` (`openssl dgst -sha512 -binary … | base64`). `npm ci`
refuses an integrity mismatch, so a clean install of the lab UI fails.

**What remains.** Rebuild the tarball from the current React SDK and
regenerate the lock entry (or script both together so they cannot drift).

**Done when:** `npm ci && npm test` succeeds in
`../drasi-core/examples/lib/gpu-cluster-lab/shared/ui` from a clean checkout.

<a id="sw-33"></a>

### No deployment recipe for custom plugins (SW-33)

**Kind:** gap (docs). **Area:** deployment. **Priority:** Low (lowered from
Medium: a nice-to-have once [SW-15](#sw-15) gives the image plugins at all).
**Effort:** Small to medium.

A vendor has no documented way to run their own plugin in the Server image:
the image has no plugin directory (`Dockerfile:92-102`), verification admits
nothing without a lockfile, the query plugin must also be present, and the
Compose example mounts only `/app/config` (`docker-compose-server-only.yml`).

**What remains.** A derived-image recipe and a mounted-plugin recipe covering
the plugin directory, the required query plugin, non-root permissions,
configuration and state volumes, lockfile and signing, and upgrade by
restart, matching drasi-core's plugin starter
([DX-1](../../drasi-core/lib/docs/computation-graph-remaining-work.md#dx-1)).

**Done when:** a documented recipe runs a third-party plugin in the image,
checked by a script.

<a id="sw-28"></a>

### Trading dialog accessibility test may fail in parallel (SW-28)

**Kind:** test. **Area:** examples/trading. **Priority:** Low. **Effort:**
Small.

`examples/trading/app/test/integration/dialogAccessibility.test.tsx` was
reported to fail when run in parallel with other tests. **Unverified:** not
reproduced.

**Done when:** it is reproduced and its shared state isolated, or ten
parallel runs pass and this entry is closed.

## Observability

<a id="sw-32"></a>

### Plugin logs at the component log API are untested (SW-32)

**Kind:** test. **Area:** observability, API. **Priority:** Medium.
**Effort:** Small. **Related:** drasi-core
[CW-24](../../drasi-core/lib/docs/computation-graph-remaining-work.md#cw-24).

**What is wrong.** drasi-core forwards plugin logs recorded inside a
component's telemetry scope to that component
(`drasi-core/lib/src/observability/plugin_telemetry.rs`). Every collection
has `…/{id}/logs` and `…/{id}/logs/stream`, but the only test checks that the
response is an array (`src/server/component_api_tests.rs:571,575`). Records a
plugin makes outside a component scope (for example from a task it spawned
without the scope) reach the host logger without a component tag and appear
at no endpoint; whether the shipped plugins keep the scope is unverified.

**What remains.** A test that a plugin source's log line (for example a
refused connection) appears at `GET …/sources/{id}/logs` and its stream; a
troubleshooting sequence in the docs.

**Done when:** that test passes.

<a id="sw-34"></a>

### The Server does not export logs over OTLP (SW-34)

**Kind:** gap. **Area:** observability. **Priority:** Low (lowered from
Medium: a nice-to-have; metrics and traces are exported). **Effort:** Small
to medium.

The `opentelemetry` dependencies enable only `metrics` and `trace`
(`Cargo.toml:111-114`), and `docs/telemetry-configuration.md` says logging is
controlled separately. An operator who sees a failed delivery span must read
stdout for the matching log line.

**Done when:** logs can be exported over OTLP with the same endpoint and
resource attributes as traces and metrics, carrying trace and component
identifiers, documented and tested; or the docs state the exclusion.

<a id="sw-36"></a>

### The reaction results metric stays at zero (SW-36)

**Kind:** bug. **Area:** observability. **Priority:** Medium. **Effort:**
Small.

In the observability walkthrough and learning-drasi-server's OTel tutorial,
reactions process results while `drasi.reaction.results_processed` stays at
0. drasi-core registers it with a `query_id` label
(`drasi-core/lib/src/observability/detail_metrics.rs:180-190`). The cause is
not investigated: a recording gap in the plugin reaction path, or a
dashboard query whose labels do not match.

**Done when:** the metric counts the results each reaction processes and a
Server test checks it.

<a id="sw-58"></a>

### Observability coverage lost with the removed suites (SW-58)

**Kind:** test. **Area:** observability. **Priority:** Medium. **Effort:**
Medium. Replaces closed [SW-35](#sw-35) and the "tests not restored" part of
the former SW-42.

**What is wrong.** The logging-ownership, OTLP export and tracing suites
(`tests/observability_{compatibility,runtime,tracing}.rs`, the OTLP and
build-rollback cases of `observability_metrics.rs`) were deleted with the
component model they built on. In-crate tests remain
(`src/telemetry/metrics_tests.rs`, `runtime_tests.rs`, `traces.rs`) and
`tests/observability_prometheus_test.rs` covers Prometheus serving, but what
the deleted suites covered and the remaining tests do not has not been
mapped.

**What remains.** List the deleted suites' cases (from git history before
`6945a9d`), mark each as covered or not, and rebuild the uncovered ones over
definitions.

**Done when:** that list is recorded in `tests/README.md` with every case
covered or deliberately dropped.

## Build, CI and qualification

<a id="sw-15"></a>

### CI, the Docker image and releases cannot build or run this branch (SW-15)

**Kind:** gap. **Area:** build, CI, release, registry. **Priority:** High.
**Effort:** Large. Merges the registry part of the earlier SW-15 and
test-infra's Server download.

**What is wrong.**

- The Server depends on the sibling checkout by path
  (`drasi-lib = { path = "../drasi-core/lib" }` and the others,
  `Cargo.toml:42-66`). No workflow checks out drasi-core beside it
  (`.github/workflows/test.yml`, `docker-build-check.yml`,
  `integration-test-getting-started.yml`, `react-package.yml`), so CI cannot
  build it. **Unverified:** no CI run was observed; this is from reading the
  workflows.
- The `Dockerfile` copies only this repository (`:58-64`) and builds with
  `cargo build --locked --release` (`:71-72`), so the path dependencies are
  missing; the image also ships no plugins (`:92-102`), so even a built image
  would run without the query plugin.
- `autoInstallPlugins` and `make download-test-plugins` fetch registry
  plugins pinned to a released ABI that differs from this branch's 0.1.0
  (`scripts/plugin_origin.py:24-31`, `tests/plugin-pins`). Registry builds of
  the current ABI have not been published or checked.
- test-infra's workflows take a released Server version
  (`test-infra/.github/workflows/e2e-building-comfort.yml:101,204`,
  `building-comfort-azure.yml:111`) instead of building the Server and
  drasi-core from source with the plugins built beside them.

**What remains.** Decide how a build gets drasi-core (checkout beside it in
CI and Docker, a git dependency on a pinned revision, or published crates);
make the image include the plugins it needs; publish registry plugins for
the current ABI or make registry mode refuse clearly; build the Server in
test-infra CI.

**Done when:** a PR run builds and tests the Server from a clean runner; the
Docker image builds and answers `/health` with the query plugin loaded; a
registry install loads; test-infra CI runs against a Server it built.

<a id="sw-18"></a>

### Container and application suites not run on the current drasi-core (SW-18)

**Kind:** test. **Area:** qualification. **Priority:** Medium. **Effort:**
Medium.

`make test-all` (ignored and end-to-end tests, then the smoke script; needs
Podman), the SQL Server suite (the image is x86_64-only) and the Trading and
Learning applications have not been run against the current drasi-core with
persistence. `tests/README.md:68,126,190` still describes MSSQL and crash
worker tests that no longer exist in `tests/` (see [SW-22](#sw-22)).

**Done when:** each runs green with the local build and the run is recorded,
or is listed in `tests/README.md` as excluded with the reason.

<a id="sw-21"></a>

### Workflow, failure and restart checks (SW-21)

**Kind:** test. **Area:** qualification. **Priority:** High. **Effort:**
Large. **Depends on:** drasi-core
[CW-36](../../drasi-core/lib/docs/computation-graph-remaining-work.md#cw-36)
and [CW-78](../../drasi-core/lib/docs/computation-graph-remaining-work.md#cw-78).

**What is wrong.** The Server's tests cover each operation, but not the
combinations of failure and restart a deployment meets. A client must get an
authoritative snapshot or an explicit failure, never keep stale rows. Not
covered end to end:

- delayed or failed start, a partial start that keeps running, restart from a
  persisted configuration;
- a source outage and recovery without restarting the Server (stop the
  database, restart it, then `POST …/start` or `?restart=true`/`?replace=true`
  on the failed continuous model; observed broken with the earlier PostgreSQL
  source, closed [SW-38](#sw-38));
- a lost reply followed by a retry ([SW-05](#sw-05));
- concurrent definition edits with `expectedRevision`;
- slow live-view clients, a live view reconnecting after a gap, and the
  relay after a reaction restart;
- unavailable secrets, rejected plugin versions, a missing plugin at start.

**What remains.** One test per case above in `src/server/` or `tests/`,
recording the Server and plugin versions used.

**Done when:** each case has a passing test that checks final data, not only
status codes.

<a id="sw-22"></a>

### Test runners that report success without running anything (SW-22)

**Kind:** bug (test tooling). **Area:** build. **Priority:** High.
**Effort:** Small to medium.

| Entrypoint | Problem | Change |
|---|---|---|
| `tests/run_all.sh` | Every script it looks for is absent (`tests/integration/test_pipeline.sh`, `test_internal_sources.sh`, `test_source_change.sh`, `tests/sdk/test_rust_sdk.sh`); with `FAILED=0` it prints success after running nothing. | Delete it, or forward to one documented entrypoint that fails on an empty selection. |
| `tests/run_all_cargo_tests.sh` | Under `set -e`, the first `((PASSED++))` returns a failing status (`:34`); it names test targets that do not exist (`api`, `api_create_query_joins`, `library_integration`, `server_integration_test`, `server_start_stop_test`; `:59-63`). | Delete it. |
| `tests/plugin_smoke_test.sh` | Generates a configuration with the removed per-instance `sources`/`queries`/`reactions` lists (`:329-333`) and posts bodies with `id`, `queries` and `autoStart` (`:130,174`), which the Server refuses. | Rewrite on definitions and component entries, or delete. |
| `Makefile` `test-all` (`:205-224`) | Exports `DRASI_NATIVE_*` variables and skips `native_consumer_server_crash_worker`/`shared_server_crash_worker`, which no test uses or defines, then runs the broken smoke script. `CLAUDE.md` and `tests/README.md` describe the same. | Align the target, `tests/README.md` and `CLAUDE.md` with the suites that exist. |

The earlier stock-binary test (`tests/single_runtime_test.rs`) is deleted;
`tests/hot_reload_server_e2e_test.rs` (ignored, needs
`make build-local-test-plugins`) is the remaining binary-with-plugins case.
Keep at least one such test.

**Done when:** every advertised runner runs its declared tests, fails on an
empty selection or a failure, and reports missing prerequisites separately.

<a id="sw-23"></a>

### Live example and tutorial acceptance asserts too little (SW-23)

**Kind:** test. **Area:** examples, tutorials. **Priority:** High for
required examples. **Effort:** Medium to large.

**What is wrong.** The Getting Started integration test
(`tests/integration/getting-started/run-integration-test.sh`, run by
`.github/workflows/integration-test-getting-started.yml`) checks little:
`test_query_results` (`:156`) sleeps 5 s and reads status;
`test_aggregation_results` (`:183`) checks only success; the data check
inserts Alice, sleeps 5 s and greps for "Alice" (`:207-218`).

**What remains.** Assert the seeded filtered rows and histogram exactly, use a
uniquely identified insert, check update, delete and count transitions, poll
with a bound instead of sleeping, and check HTTP status and parsed JSON. Keep
the tutorials' existing checks (learning-drasi-server: Building Comfort's
independent oracle in `tutorials/building-comfort/scripts/verify_demo.py`,
Trading's real provisioning, CRUD, live and reconnect checks once
[SW-40](#sw-40) is done). The SSE CLI tests skip without `DRASI_SSE_CLI`
(`learning-drasi-server/tutorials/sse-cli/tests/test_cli.py`); CI selection is
drasi-core [CW-85](../../drasi-core/lib/docs/computation-graph-remaining-work.md#cw-85).

**Done when:** the Getting Started test fails when a seeded row, the
histogram, or a change is wrong, and has no unconditional sleep.

<a id="sw-26"></a>

### Server suites that no CI job runs (SW-26)

**Kind:** test (CI). **Area:** CI. **Priority:** High. **Effort:** Medium.
**Depends on:** [SW-15](#sw-15) (CI must build first).

**What is wrong.** `.github/workflows/test.yml` runs `make test-tooling` and
`cargo test --locked` only. Never run by a workflow:

- the 7 `#[ignore]` tests (5 are run by their parents in processes of their
  own; the others need plugins or a database:
  `tests/hot_reload_server_e2e_test.rs:64` and
  `../drasi-core/examples/lib/gpu-cluster-lab/embedded/control/main.rs:1181`);
- `npm --prefix ui test` (`ui/package.json:11`);
- the VS Code extension tests ([SW-56](#sw-56));
- `examples/move-a-wall/ui` and `../drasi-core/examples/lib/gpu-cluster-lab/shared/ui`
  (`vitest run`).

**Done when:** each suite runs in a named PR or scheduled job, or is listed
as excluded with the reason.

<a id="sw-55"></a>

### Flaky Server tests (SW-55)

**Kind:** bug (test). **Area:** tests. **Priority:** Medium. **Effort:**
Small.

- `server_yaml_graph_runs_the_demo_scenarios`
  (`examples/move-a-wall/src/tests.rs:328`) fails intermittently.
  `inactive_and_deleted_entities_retract` waits for `obstacle-footprints`,
  then reads `affected-journeys` at once (`:477`,
  `assert!(demo.rows("affected-journeys")?.is_empty())`) instead of waiting
  for it, so a slower update fails the assertion.
- A persisted-instance test fails intermittently at shutdown. **Unverified:**
  the test name was not recorded; the candidates are in
  `src/server/persistence_tests.rs`.

**What remains.** Replace the immediate read with `demo.wait(…)`; run the
persistence tests 20 times to identify and fix the flaky one.

**Done when:** both pass 20 consecutive runs under load
(`cargo test -- --test-threads=16`).

<a id="sw-56"></a>

### VS Code extension integration tests cannot launch VS Code here (SW-56)

**Kind:** test. **Area:** dev-tools/vscode. **Priority:** Medium. **Effort:**
Small.

`npm test` in `dev-tools/vscode/drasi-server` (`src/test/runTest.ts`) cannot
start VS Code 1.150 on macOS: the executable name changed in that release,
and the IPC socket path derived from `--user-data-dir`
(`.vscode-test/user-data` inside the checkout, `runTest.ts:9`) exceeds the
Unix socket limit. Unit tests pass; the integration suite has not run since
the rename.

**What remains.** Pin or detect the VS Code executable with
`@vscode/test-electron`'s current API, and use a short user-data directory
(for example under the system temporary directory).

**Done when:** `npm test` runs the integration suite on macOS and Linux.

<a id="sw-64"></a>

### `main`'s Server and test-infra changes this branch lacks (SW-64)

**Kind:** gap. **Area:** release, examples/trading, test-infra.
**Priority:** High before this branch replaces `main`; Medium until then.
**Effort:** Medium to large.

On 13 December 2026 `main` had four Server commits since the merge base
`aac4c8d` and four test-infra commits since `81ef285` that this branch lacks;
merging this branch into `main` as it is reverts them. The drasi-core and
learning-drasi-server ones are in
[CW-172](../../drasi-core/lib/docs/computation-graph-remaining-work.md#cw-172).

**Carried across:** Server #225 (`964016d`: version bumps change only
`drasi-server`, then `cargo update --workspace`) in `32b685c`; test-infra #102
(`8e6512c`: the retired `Standard_D4s_v3` size becomes `Standard_D4s_v4`) and
#105 (`fcd23ea`: the Azure cleanup deletes network resources with API version
2024-05-01) in test-infra `c93a0e0` and `7afabbb`.

**Still to bring across:**

- **Nightly release rehearsal and smoke-tested images (#230, `458b5c3`).**
  `main` rehearses the release every night (`.github/workflows/nightly.yml`,
  `scripts/release.py` with `tests/test_release.py`) and publishes images only
  after `scripts/smoke-release-container.sh` passes; the change also touches
  `release.yaml`, `version-bump.yaml`, the `Dockerfile` and the hello-world
  integration test. This branch has none of it, and needs [SW-15](#sw-15)
  first: it cannot build in CI or Docker yet.
- **Trading sets up its resources before connecting (#219, `1fc9e7b`).** Here
  `examples/trading/app/src/drasi/TradingProvider.tsx:54-62` connects first and
  runs `ensureTradingResources` only after a failed connection that
  `canPrepareTrading` (`ensureTradingResources.ts:45`) accepts. `main` checks
  and sets up the Trading resources before every connection and removes
  `canPrepareTrading`. Port it with [SW-40](#sw-40), which rebuilds the
  Trading tests.
- **test-infra nightly E2E against drasi-core `main` (#93, `4d9ea04`).**
  `main` renames `nightly-perf.yml` to `nightly.yml` and runs the E2E tests
  against drasi-core `main`. Here they would run against a Server built from
  source with drasi-core ([SW-15](#sw-15)).
- **test-infra stock-market workflows (#101, `83be90a`):** tuning,
  persistence and correctness checks (`e2e-stock-market-recovery.yml`,
  `stock-market-azure.yml`, `verify_snapshot.py`), and two harness fixes this
  branch lacks. The stock-trades generator reports Finished only after its
  dispatchers drain (here
  `e2e-test-framework/test-run-host/src/sources/model_data_generators/stock_trades/mod.rs:1186`
  sets Finished before closing them), and the performance logger can require
  an exact record count (`measurement_record_count`).

Server #227 (template validation on musl) needs no Server change here: the
Server parses no templates. Core's reactions do, through `template-common`,
and [CW-172](../../drasi-core/lib/docs/computation-graph-remaining-work.md#cw-172)
records it.

**Done when:** each item is on this branch or has a recorded decision to
leave it out.

<a id="sw-65"></a>

### Report a degraded component as degraded (SW-65)

**Kind:** bug. **Area:** API. **Priority:** Medium. **Effort:** Small.

While a reaction keeps retrying a failed delivery, DrasiLib marks it
`Degraded` with the last error, but the Server's `/status` and `/runtime`
report only `Running`: the handler maps the status and drops the degraded
state and its error (`src/api/v1/handlers/entry_handlers.rs:640-684`).
Through the API only the component's `/logs` show the failing delivery.
Found while updating the High-risk Containers tutorial's webhook step.

**What remains:** carry DrasiLib's degraded state and last error into the
status and runtime bodies (and the clients that show status).

**Done when:** a reaction whose deliveries fail and retry shows as degraded,
with its last error, in `/status` and `/runtime`, with a test.

<a id="sw-66"></a>

### Find why the Server stopped once soon after it was ready (SW-66)

**Kind:** test. **Area:** lifecycle. **Priority:** Low. **Effort:** Small.

On one run of the OTel Observability tutorial, the Server shut down cleanly
about 7 seconds after the instance reported ready, as if it had received a
stop signal; three later starts stayed up, and it did not recur. The cause
(a signal from the tutorial's helper, the OTel source, or the Server) is
unknown.

**What remains:** reproduce with the tutorial's start helper under load, and
log the cause of every shutdown (signal, API call or internal stop).

**Done when:** the cause is found and fixed, or the shutdown log names the
cause so a recurrence can be diagnosed.

## Cross-repository work

test-infra and learning-drasi-server run against the Server; their open work
is recorded here.

<a id="sw-60"></a>

### test-infra determinism baselines need recapturing on Linux (SW-60)

**Kind:** test. **Area:** test-infra. **Priority:** Medium. **Effort:**
Medium.

The determinism baselines and the recovery golden
(`test-infra/e2e-test-framework/examples/recovery_comparison/goldens/`) were
captured before the current Server and on macOS; they need recapturing on
Linux, where CI runs. `examples/recovery_comparison/README.md:432` also lists
producer-key uniqueness for real workloads as remaining. Building the Server
in test-infra CI is part of [SW-15](#sw-15).

**Done when:** baselines captured on Linux from the current Server pass in
test-infra CI.

<a id="sw-61"></a>

### Old names and compatibility leftovers in test-infra and learning-drasi-server (SW-61)

**Kind:** cleanup. **Area:** test-infra, learning-drasi-server.
**Priority:** Medium. **Effort:** Small. Review 4 §7.

- test-infra says "sink" for the gRPC reaction
  (`e2e-test-framework/test-run-host/src/grpc_converters.rs:310`,
  `test-run-host/proto/drasi/v1/reaction.proto:26,86`), keeps "Legacy fields
  for backward compatibility" (`test-run-host/src/queries/mod.rs:59`,
  `src/reactions/mod.rs:58`) and legacy variants
  (`src/common/output_handler_message.rs:24-31`).
- learning-drasi-server says "consumer" where the decided term is subscriber
  (`content/tutorials/_index.md:22`,
  `tutorials/building-comfort/README.md:36,515`,
  `tutorials/high-risk-containers/README.md:614` and `_index.md:628`).

**Done when:** those places use current names and carry no
backward-compatibility code; each repository's tests pass.

## Decisions for the user

<a id="sw-62"></a>

### `role` in `/status` and `/runtime` (SW-62)

**Kind:** decision (on hold since 8 December with the plugin and component
taxonomy). **Area:** Server API. **Priority:** Medium. **Effort:** Small
once decided.

The plugin and component taxonomy is on hold: the kind format for several
kinds of one type and for third-party publishers, state store versus index
provider, and whether component status and runtime responses carry a `role`
(or type) field. The Continuous Model rename settled the section names
(`sources`, `continuousModels`, `reactions`, `bootstrapProviders`,
`services`), which the Server's collections and `GET /plugins/kinds` follow.

**Options.**

- **A. Add `role`** (the section, camelCase) to each component in `/status`
  and `/runtime`. Clients can group and route without a second lookup.
- **B. Group by section** in those responses, as `GET /plugins/kinds` does,
  with no per-component field.
- **C. Leave as is.** Clients know the type from the collection they asked.

**Done when:** decided and, for A or B, implemented with tests.

<a id="sw-63"></a>

### One syntax for environment references in Server settings (SW-63)

**Kind:** decision. **Area:** Server settings. **Priority:** Medium.
**Effort:** Small once decided. Review 4 C4.

The Server's own settings (`ConfigValue`, `src/api/models/config_value.rs:66-118`)
accept `"${VAR:-default}"` and an object `{kind: EnvironmentVariable, name,
default}`, and write the object form. Definitions in the same file use
DrasiLib's `${env:VAR}` (`README.md:376-377`). A user writes two syntaxes in
one file.

**Options.**

- **A. DrasiLib's `${env:VAR}`** everywhere. One syntax; the Server resolves
  its settings with DrasiLib's reference parser. Existing `${VAR:-default}`
  in examples change.
- **B. Keep `${VAR:-default}`** for Server settings and drop the object form.
  Two syntaxes remain, one per layer.
- **C. Keep both forms**, made camelCase per D4 ([SW-44](#sw-44)).

**Done when:** decided, implemented, and the README and examples use the
chosen form.

## Closed entries

| Entry | Why it is closed |
|---|---|
| <a id="sw-02"></a>SW-02: the native graph of a persisted instance is not written back | The `computation:` block and native components are gone. The write-back exports the instance's whole definition with its authored IDs and unresolved references (`src/persistence.rs:51`; `a_written_back_definition_keeps_its_configuration_references`). |
| <a id="sw-06"></a>SW-06: REST writes do not validate identity provider names | Every edit is a definition change that DrasiLib compiles; an undeclared identity provider is refused with its location ("declares no identity provider …", `drasi-core/lib/src/definition/compile/tests/refusals.rs:113`). |
| <a id="sw-07"></a>SW-07: deleting an instance leaves its store record | The Server has no instance-deletion route (`src/api/v1/routes.rs:44-51`). An instance exists only while the Server configuration names it; its store file is the operator's to delete. |
| <a id="sw-12"></a>SW-12: a mismatched source stream is accepted silently | `computation.graph` and its `stream` bindings are gone; DrasiLib derives streams from definitions. |
| <a id="sw-13"></a>SW-13: the README graph example does not parse | The README uses definitions, and `tests/readme_examples_validation_test.rs` parses them. |
| <a id="sw-14"></a>SW-14: plugin ABI admission is stricter than the loader | Installation calls the Host SDK's own rule (`drasi_host_sdk::loader::supported_plugin_abi`, `src/plugin_install.rs:212`). |
| <a id="sw-25"></a>SW-25: the GPU Cluster Lab does not run on the stock Server | The lab's graph was rebuilt from stock Drasi components and one plugin of the lab (`gpu.lab/telemetry-simulator`), so it needs no middleware of its own, no host boundary and no host observations: PostgreSQL holds every durable fact and readiness is worked out by the lab's control service. `examples/gpu-cluster-lab/server/demo up` builds the stock Server with Core's plugins and the lab's plugin as dynamic libraries and runs the lab; every check mode of the lab's launcher passed there on 13 December (`./demo check --smoke`, `--admin-ui`, `--errors`, `--concurrency`, `--commands`, `--runbook`, `--postgres-mutations` and `--acceptance`). The ignored projection test went with the crate it was in. |
| <a id="sw-27"></a>SW-27: test helper self-tests run about 95 times | `tests/test_support/` is gone. |
| <a id="sw-30"></a>SW-30: readable configuration cannot express typed secret references | Definitions write `${secret:…}` references; the readable compiler is gone. |
| <a id="sw-35"></a>SW-35: observability tests need hand-built fixtures | The tests that needed them (`observability_tracing`, `observability_metrics`) are deleted; the lost coverage is [SW-58](#sw-58). |
| <a id="sw-38"></a>SW-38: queries cannot recover from a source outage without restarting the Server | Written for the removed PostgreSQL source and query API (`src/api/mappings/queries/mod.rs` no longer exists). The PostgreSQL plugin reconnects with bounded backoff (drasi-core CW-112, closed), and `?restart=true`/`?replace=true` recover a failed component. The end-to-end outage check is in [SW-21](#sw-21). |
| <a id="sw-39"></a>SW-39: building the Trading example rewrites a tracked file | `examples/trading/app/scripts/export-native-recipe.ts` and `public/native-computation.json` are gone. |
