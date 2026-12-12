# Drasi Server Test Suite

This directory contains the comprehensive test suite for Drasi Server, including unit tests, integration tests, and test utilities.

## Quick Start

The native ABI integration suite requires real, separately built plugin libraries.
Source/reaction/bootstrap fixtures must match SDK ABI 0.19.0; native computation
plugins independently use ABI 0.1.0. Metadata assertions require the selected
SDK version, not a relabeled older binary. Build and stage the matched local
plugins, recovery example and jq-enabled query factory through the supported gate:

```bash
# From drasi-server/
make test-all
```

The local debug preparation also rebuilds the Core snapshot-test reaction fixture;
it must not silently reuse a previously staged binary after Core changes.

Focused destructive-removal qualification uses the same matched preparation:

```bash
make build-local-plugins-debug
cargo build --locked --bin drasi-server
cargo test --locked --test query_creation_path_test --test reaction_removal_operational_test
```

The operational target copies the four workflow libraries from the matched
staging directory into a private bundle and runs the stock binary on private
loopback ports with a fresh redb state store. It checks actual source/query/SSE/log delivery,
never-started and stopped deletion, deletion with an SSE client connected,
checkpoint preservation on restart, owned checkpoint deletion, unrelated state
preservation, and recreation under the same public names. The current target
fails when restarting the query after a process restart: legacy YAML-backed
source reconstruction generates a new component UUID while the saved query
still references the old one. Live delivery, stop, deletion, recreation and
shutdown succeed before that boundary, but complete restart qualification is
not green. Durable `configurationStore` uses a separate revisioned desired-state
API; enabling it is not a substitute for testing legacy CRUD and restart.
Neither the complete Server suite nor cleanup-failure isolation is qualified.
A genuine cleanup failure still retains its owner and may block subsequent
unrelated mutations and inspection. Failed native construction is removable only
when no component object was returned; declared resource cleanup still runs.
An object disposed after failed initialization is not an unconstructed declaration
and does not gain new destructive-cleanup authority.

The canonical staged fixture directory is `target/debug/plugins`; override it with
`DRASI_SERVER_TEST_PLUGINS_DIR`. That directory must contain the four native
component libraries, the native SQLite file-bootstrap library and the legacy
fixtures. Stock-binary and directory-loaded query cases also require the matching
native query library; registering a linked factory inside a test process cannot
supply that factory to the separate Server binary. Each processing library exposes exactly its own factory; the SQLite
library exposes a bootstrap factory without a dummy processing component.

```bash
make build-local-plugins-debug
DRASI_SERVER_TEST_PLUGINS_DIR="$PWD/target/debug/plugins" \
DRASI_NATIVE_RECOVERY_PLUGIN="$PWD/target/debug/plugins/examples/libnative_recovery.dylib" \
  cargo test --locked --test native_computation_test
```

Missing libraries fail with the build prerequisite,
never a successful skip. The wrong-ABI fixture is built by `rustc` during the test.
The full gate sets all native plugin-directory variables consistently. On macOS,
an installed libjq may require `JQ_LIB_DIR` (for example `/opt/homebrew/lib`).
Use `.so` or `.dll` instead of `.dylib` for the recovery fixture on other platforms.
Live MSSQL cases require an explicit `DRASI_MSSQL_TEST_MODE` and that mode's
credentials and isolated-database ownership prerequisites; missing prerequisites
are failures, not successful skips.
Coverage includes mixed ABI discovery, pre-`dlopen` verification, native factory
metadata/events, exact output, resource recipes and transaction providers, privileged
snapshots, persistence/restart/clone, empty native configuration, and read-only/error responses.
The four-factory pipeline checks values `24, 30, 36, 42`, `Projected` labels, and
batch counters. Counter reconstruction deliberately starts a new volatile run;
these roundtrips do not claim durable source recovery or capture-file fsync.
The SQLite file-bootstrap case checks native catalogue discovery, JSON/YAML
resource recipes, actual initial rows using ordinary memory-backed queries,
fresh loading in another instance, and configuration snapshot preservation.
It keeps live input paused during initialization and does not claim a durable
snapshot/live handover or a fully migrated live SQLite source.

The `managed` cases in the same binary additionally exercise encrypted desired
configuration through the actual Router: JSON/YAML acceptance, lost responses,
idempotent retries, conflicts, read-only and imperative-mutation rejection,
secret-safe status, provider-only YAML saves and separate instance namespaces.
A reconstructed provider restores the accepted native pipeline instead of a stale
YAML seed. `managed_faults` gates a real redb commit to cancel an HTTP caller and
withhold both commit and read confirmation; receipts and reconciliation recover
the result without a false success or empty-state fallback. This is injected
control-plane interruption evidence, not a Server process-crash claim.

`server::managed_tests` uses actual `DrasiServer::new` preparation and the startup
path to check failed-but-inspectable deployments, obsolete seed suppression,
stable-ID requirements and missing/wrong-key refusal. Core's existing management,
resource-handover and factory-lifecycle crash parents provide separate
process-restart evidence; do not count their ignored child workers as ordinary
passes or infer whole-path processing recovery from these Server checks.

`managed_qos` checks the packaged admission/replay recipe shape, YAML roundtrip,
actual journal/session reconstruction, instance separation and refusal to omit a
previously persisted mode. Core's `computation_qos::configured` cases check actual
data/receipts and byte-for-byte metadata preservation after rejected changes.
`shared_storage` checks packaged shared-group/journal settings, actual group
identity and deferred imperative construction. A managed source/query/reaction path
leaves one output unhandled, shuts down, and reconstructs solely from accepted
configuration. With no new source event it replays the same changes and persistent
query identity, keeps the same journal UUID and advances the reaction's cursor without
appending another output. Five unsafe changes return definite 409 refusals both
while running and after stop, preserving the old configuration, receipts and
pending output. A drained stopped path rebuilds actual owners on the same path,
redirects to fresh storage and restores an accepted removal on reopen.
Six gated acceptance/rejection schedules cover lost caller responses and
unavailable read confirmation, blocking direct graph restart and queued storage
transactions until authoritative resolution, plus shutdown/reopen before
confirmation becomes available. Recipes remain present after retries.
These are in-process control-plane/reconstruction cases, not Server process-crash,
data migration or explicit loss-authorized retirement qualification.

`shared_server_resources_recover_after_process_exit` additionally requires three
abrupt child-process exits: with unhandled output, before configuration replacement
commit, and after commit but before confirmation. A new process's state is reopened
through the Server resource resolver and redb configuration store, with no new
source input. Exact output identity/content, journal UUID/cursors, accepted
definition/revision and receipt presence must match the committed boundary.
The ignored `shared_server_crash_worker` is invoked by this required parent.
This qualifies those Server resource recipes, not a packaged-server network crash
or external-destination exactly-once guarantee.

## Runtime and creation-path coverage

Shared API unit tests check that typed DrasiLib causes preserve existing HTTP
statuses, error codes and messages across every public classification. The creation
health-wait test checks the exact 30-second deadline, retains its typed timeout,
and verifies that timing out does not remove or cancel the accepted node.

All Server suites use ComputationGraph through the current `drasi-lib`; there
is no alternative runtime to select. Existing ordinary API fixtures primarily
use `with_source`, `with_query`, `with_reaction` and the corresponding add
methods. Passing those fixtures does not establish that components added
through native graph APIs work through the same management endpoints.

`query_creation_path_test.rs` runs the same real Router scenario with ordinary
and pipeline-created queries. It checks default/explicit instance addressing,
configuration, diagnostics, results, SSE, start/stop, source and reaction PUT,
dependent-consumer protection and query DELETE after data has been processed.
Source and reaction factories in this fixture produce real application
components, with handles used to verify the resulting dataflow. Core's
`computation_api_mutations` integration suite additionally covers query
replacement, shared-source rebinding, strict recovery, timer delivery and
persistent-state deletion before same-ID recreation.

`native_query_catalog_test.rs` covers the Server's declarative `queryCatalog`
recipe without using the pipeline builder to supply its resources. It validates
missing, duplicate, wrong-role and mismatched query/outlet catalog bindings,
roundtrips the resource recipe, and feeds two raw native queries through one
shared result outlet into the existing reaction interface. ADD/UPDATE/DELETE
images and query snapshots must agree, and a second instance with identical
query/resource IDs must remain isolated. Native-only query dataflow without an
ordinary subscription outlet remains permitted.
The same queries now use declarative `sourceProgress` resources. Their recipes
survive configuration snapshots and YAML roundtrips, cannot supply live
checkpoints/readiness/durability, must name their actual consumer and take
their durability from the query index resource they depend on. A
lookalike progress owner is rejected during construction. These checks do not
claim durable source replay for the fixture's volatile application input.

```bash
cargo test --locked --test native_query_catalog_test --test query_creation_path_test
```

These focused construction/contract regressions supplement, rather than replace,
a stock-binary integration run with real native and SSE plugins. For that run,
verify the running query snapshots and actual SSE ADD/UPDATE/DELETE frames;
successful `validate` output alone is not data-delivery evidence.

The same suite also checks declared native Source/Reaction roles, failed
construction, opaque configuration, diagnostics, lifecycle and removal.
Component lookups are exercised through the mounted router. Component IDs are
UUIDs; friendly query names
belong in `name`, and query result envelopes retain the UUID identity.
A graph role does not imply support for the
legacy plugin interface; unsupported plugin operations must be explicit errors,
not false resource-not-found responses or fabricated component instances.

The complete functional gate includes existing ignored/E2E tests:

```bash
cargo test --locked --tests --no-fail-fast -- --include-ignored \
  --skip native_consumer_server_crash_worker --skip shared_server_crash_worker
cargo test --locked --doc
```

Run it with the required local plugin fixtures available. Plain `cargo test`
does not include ignored cases. A smoke script reporting skipped cases is not
evidence that those plugin scenarios executed.
The two excluded entries are subprocess workers, not independent tests. Their
required parent tests launch them with the crash-phase environment and verify
the resulting recovery; running either worker directly is an invocation error.

The live-generator HTTP data-flow fixture accepts a valid ADD or UPDATE as its
first received event because the source starts before the reaction subscribes.
It validates both envelope shapes, including the UPDATE before image; fixed
bootstrap fixtures still require ADD. Source timing is not changed to force a
particular first notification.

```bash
# Run all automated tests (recommended)
cargo test

# Run with verbose output
cargo test -- --nocapture

# Run with debug logging
RUST_LOG=debug cargo test -- --nocapture

# Run a specific test file
cargo test --test api_integration_test
```

## Test Summary

| Category | Count | Command |
|----------|------:|---------|
| Unit tests (in `src/`) | 206 | `cargo test --lib` |
| Integration tests (in `tests/`) | 218 | `cargo test --test '*'` |
| Doc tests | 3 | `cargo test --doc` |
| Binary tests (`main.rs`) | 59 | (included in `cargo test`) |
| **Total Automated** | **486** | `cargo test` |

---

## Integration Test Files

All `.rs` files in this directory are integration tests that run automatically with `cargo test`.

### API Tests (41 tests)

| File | Tests | Description |
|------|------:|-------------|
| `api_contract_test.rs` | 17 | REST API contract validation - request/response formats, status codes, JSON schemas |
| `api_integration_test.rs` | 9 | Full API integration with DrasiLib core - dynamic source/reaction creation |
| `api_persistence_test.rs` | 7 | Configuration persistence - atomic file writes, YAML format validation |
| `api_query_joins_test.rs` | 1 | Query creation with synthetic joins via API handlers |
| `api_state_consistency_test.rs` | 7 | Component state management and lifecycle consistency |

### Server Tests (13 tests)

| File | Tests | Description |
|------|------:|-------------|
| `server_integration_test.rs` | 4 | Server data flow, restart handling, error recovery |
| `server_start_stop_test.rs` | 2 | Basic server lifecycle (start/stop cycles) |
| `library_integration_test.rs` | 7 | DrasiServerBuilder as embedded library, graceful shutdown |

### Observability Tests (2 tests)

| File | Tests | Description |
|------|------:|-------------|
| `observability_prometheus_test.rs` | 2 | A Prometheus-configured Server serves a definition-hosted instance's metrics on a shared custom path or a scrape-only listener (each case in its own process) |

### Configuration Tests (83 tests)

| File | Tests | Description |
|------|------:|-------------|
| `config_parsing_failure_test.rs` | 45 | Config validation - rejects snake_case fields, unknown fields, invalid values |
| `config_value_integration_test.rs` | 5 | ConfigValue with static values and environment variable resolution |
| `example_configs_validation_test.rs` | 1 | Compiles every example configuration's definitions against the plugins they name |
| `readme_examples_validation_test.rs` | 4 | Validates YAML code blocks extracted from README.md |

### CLI Command Tests (37 tests)

| File | Tests | Description |
|------|------:|-------------|
| `init_output_test.rs` | 18 | Validates `drasi-server init` generates valid configs with camelCase fields |
| `validate_command_test.rs` | 19 | Tests `drasi-server validate` CLI command - valid/invalid configs, error messages |

### Storage Tests (35 tests)

| File | Tests | Description |
|------|------:|-------------|
| `persist_index_test.rs` | 13 | RocksDB persistent index provider creation and integration |
| `state_store_test.rs` | 14 | REDB state store provider - serialization, multi-instance configs |
| `redis_helpers_test.rs` | 8 | Redis helper utilities - CloudEvent building, platform integration |

### Serialization Tests (9 tests)

| File | Tests | Description |
|------|------:|-------------|
| `dto_camelcase_test.rs` | 3 | Verifies DTO fields serialize to camelCase (Postgres, Mock, HTTP) |
| `enum_serialization_test.rs` | 6 | Enum serialization for SourceConfig/ReactionConfig with flattened DTOs |

---

## Running Tests

### Run All Tests

```bash
cargo test
```

### Run by Category

```bash
# Unit tests only (tests inside src/)
cargo test --lib

# Integration tests only (tests in tests/)
cargo test --test '*'

# Doc tests only
cargo test --doc
```

### Run Specific Test Files

```bash
# Single test file
cargo test --test api_integration_test

# Multiple related test files
cargo test --test 'api_*'
cargo test --test 'server_*'
cargo test --test '*_validation_test'
```

### Run Specific Test Functions

```bash
# By exact name
cargo test test_create_and_delete_query

# By pattern
cargo test query
cargo test config
```

### Run with Options

```bash
# Show all output (including println!)
cargo test -- --nocapture

# Run tests sequentially (useful for debugging)
cargo test -- --test-threads=1

# Show which tests are running
cargo test -- --show-output
```

### Run with Logging

```bash
# Debug logging
RUST_LOG=debug cargo test -- --nocapture

# Trace logging for specific module
RUST_LOG=drasi_server::api=trace cargo test --test api_integration_test -- --nocapture
```

---

## Test Support Module

The `test_support/` directory provides shared utilities for integration tests:

```
test_support/
├── mod.rs              # Module exports
├── mock_components.rs  # MockSource and MockReaction implementations
├── config_helpers.rs   # Configuration test utilities
└── redis_helpers.rs    # Redis testcontainer setup
```

### Using Test Support in Your Tests

```rust
mod test_support;

use test_support::mock_components::{create_mock_source, create_mock_reaction};
use test_support::config_helpers::create_temp_config_file;
```

---

## Manual Tests

### PostgreSQL Integration Test

The `integration/getting-started/` directory contains an end-to-end test with a real PostgreSQL database.

**Location:** `tests/integration/getting-started/`

**Prerequisites:**
- PostgreSQL installed and running
- Database configured with the setup script

**How to Run:**

```bash
cd tests/integration/getting-started

# Set up the PostgreSQL database
./setup-postgres.sh

# Run the integration test
./run-integration-test.sh
```

**Configuration:** The test uses `config.yaml` which follows the current schema format.

---

## Helper Scripts

### `run_all_cargo_tests.sh`

Runs all Cargo tests with formatted output and summary.

```bash
./tests/run_all_cargo_tests.sh
```

**Features:**
- Builds the server first
- Runs tests in categories
- Provides pass/fail summary
- Color-coded output

### `run_all.sh`

Legacy test runner script. Note: Some referenced tests may not exist.

```bash
./tests/run_all.sh
```

---

## Directory Structure

```
tests/
├── api_contract_test.rs           # API contract validation
├── api_integration_test.rs        # API integration tests
├── api_persistence_test.rs        # Config persistence tests
├── api_query_joins_test.rs        # Query joins tests
├── api_state_consistency_test.rs  # State consistency tests
├── config_parsing_failure_test.rs # Config validation (snake_case rejection)
├── config_value_integration_test.rs # ConfigValue tests
├── dto_camelcase_test.rs          # DTO camelCase serialization
├── enum_serialization_test.rs     # Enum serialization tests
├── example_configs_validation_test.rs # Example config validation
├── init_output_test.rs            # Init command output tests
├── library_integration_test.rs    # Library mode tests
├── persist_index_test.rs          # RocksDB index tests
├── readme_examples_validation_test.rs # README YAML validation
├── redis_helpers_test.rs          # Redis utilities tests
├── server_integration_test.rs     # Server integration tests
├── server_start_stop_test.rs      # Server lifecycle tests
├── state_store_test.rs            # State store tests
├── validate_command_test.rs       # Validate CLI command tests
├── test_support/                  # Shared test utilities
│   ├── mod.rs
│   ├── mock_components.rs
│   ├── config_helpers.rs
│   └── redis_helpers.rs
├── integration/                   # Manual integration tests
│   └── getting-started/
│       ├── config.yaml
│       ├── run-integration-test.sh
│       ├── setup-postgres.sh
│       └── README.md
├── run_all.sh                     # Test runner script
├── run_all_cargo_tests.sh         # Cargo test wrapper
└── README.md                      # This file
```

---

## Writing New Tests

### Adding an Integration Test

1. Create a new file in `tests/` with the `_test.rs` suffix:

```rust
// tests/my_feature_test.rs

mod test_support;

use test_support::mock_components::create_mock_source;

#[tokio::test]
async fn test_my_feature() {
    let source = create_mock_source("test-source");
    // Test implementation
}
```

2. Run your test:

```bash
cargo test --test my_feature_test
```

### Adding a Unit Test

Add tests in the source file using a `tests` module:

```rust
// src/my_module.rs

pub fn my_function() -> bool {
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_my_function() {
        assert!(my_function());
    }
}
```

### Test Naming Conventions

- **Files:** Use `_test.rs` suffix (e.g., `my_feature_test.rs`)
- **Functions:** Use `test_` prefix with descriptive names
- **Example:** `test_create_query_returns_error_for_invalid_config`

### Best Practices

1. **Use test_support:** Import shared mocks from `test_support/`
2. **Async tests:** Use `#[tokio::test]` for async functions
3. **Isolation:** Each test should be independent and not rely on other tests
4. **Cleanup:** Use `tempfile` crate for temporary files that auto-cleanup
5. **Timeouts:** Add timeouts for operations that could hang
6. **Assertions:** Use descriptive assertion messages

---

## Troubleshooting

### Port Conflicts

Tests may use ports 8080, 9000, 50051, 50052. If you see "address in use" errors:

```bash
# Find process using a port
lsof -i :8080

# Kill a specific process
kill <PID>
```

### Test Isolation Failures

If tests interfere with each other, run them sequentially:

```bash
cargo test -- --test-threads=1
```

### Redis Tests Failing

Some tests require Redis. Skip them if Redis is not available:

```bash
cargo test -- --skip redis
```

### RocksDB Lock Errors

Clean up stale lock files:

```bash
rm -rf /tmp/drasi_test_*
```

### Seeing Test Output

By default, Rust captures test output. To see it:

```bash
cargo test -- --nocapture
```

---

## CI/CD Integration

Example GitHub Actions workflow:

```yaml
name: Tests

on: [push, pull_request]

jobs:
  test:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v4
      
      - name: Install Rust
        uses: actions-rs/toolchain@v1
        with:
          toolchain: stable
          
      - name: Run Tests
        run: cargo test
        
      - name: Run Clippy
        run: cargo clippy --all-targets --all-features
```

---

## Additional Resources

- [Main README](../README.md) - Repository overview and usage
- [CLAUDE.md](../CLAUDE.md) - Development context and conventions
- [PostgreSQL Integration Test](integration/getting-started/README.md) - E2E test documentation
