#!/bin/bash
# Copyright 2025 The Drasi Authors.
#
# Licensed under the Apache License, Version 2.0 (the "License");
# you may not use this file except in compliance with the License.
# You may obtain a copy of the License at
#
#     http://www.apache.org/licenses/LICENSE-2.0
#
# Unless required by applicable law or agreed to in writing, software
# distributed under the License is distributed on an "AS IS" BASIS,
# WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
# See the License for the specific language governing permissions and
# limitations under the License.

# Plugin Smoke Test
#
# Builds the Drasi Server and loads separately prepared plugins, starts it,
# creates representative supported source and reaction configurations via
# the REST API, and verifies that none of them causes a process crash.
# This checks construction, not external connectivity, bootstrap or delivery.
#
# Usage:
#   ./tests/plugin_smoke_test.sh              # Test the supported dynamic host
#   ./tests/plugin_smoke_test.sh --dynamic    # Same supported host
#   ./tests/plugin_smoke_test.sh --skip-build # Skip build, use existing binaries

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
PROJECT_DIR="$(cd "$SCRIPT_DIR/.." && pwd)"

# Colors
RED='\033[0;31m'
GREEN='\033[0;32m'
YELLOW='\033[1;33m'
CYAN='\033[0;36m'
NC='\033[0m'

# Counters
TOTAL=0
PASSED=0
FAILED=0
SKIPPED=0

# Options
SKIP_BUILD=false
SERVER_PID=""
TEMP_CONFIG=""
SMOKE_WORK_DIR=""

usage() {
    echo "Usage: $0 [OPTIONS]"
    echo ""
    echo "Options:"
    echo "  --dynamic     Test the supported dynamically loaded plugins"
    echo "  --skip-build  Skip build, use existing binaries"
    echo "  --help        Show this help"
}

# Parse args
while [[ $# -gt 0 ]]; do
    case $1 in
        --static) echo "Static plugins are no longer supported; use --dynamic." >&2; exit 2 ;;
        --dynamic) shift ;;
        --skip-build) SKIP_BUILD=true; shift ;;
        --help) usage; exit 0 ;;
        *) echo "Unknown option: $1"; usage; exit 1 ;;
    esac
done

# Cleanup on exit
cleanup() {
    if [[ -n "$SERVER_PID" ]] && kill -0 "$SERVER_PID" 2>/dev/null; then
        echo -e "\n${YELLOW}Stopping server (PID $SERVER_PID)...${NC}"
        kill "$SERVER_PID" 2>/dev/null || true
        wait "$SERVER_PID" 2>/dev/null || true
    fi
    if [[ -n "$SMOKE_WORK_DIR" ]] && [[ -d "$SMOKE_WORK_DIR" ]]; then
        rm -rf "$SMOKE_WORK_DIR"
    fi
}
trap cleanup EXIT

# Find an available port
find_free_port() {
    python3 -c 'import socket; s=socket.socket(); s.bind(("127.0.0.1",0)); print(s.getsockname()[1]); s.close()'
}

# Wait for server to be ready
wait_for_server() {
    local port=$1
    local max_wait=30
    local waited=0
    while ! curl -sf "http://localhost:${port}/health" >/dev/null 2>&1; do
        if ! kill -0 "$SERVER_PID" 2>/dev/null; then
            echo -e "${RED}Server process died during startup!${NC}"
            return 1
        fi
        sleep 1
        waited=$((waited + 1))
        if [[ $waited -ge $max_wait ]]; then
            echo -e "${RED}Server did not become ready within ${max_wait}s${NC}"
            return 1
        fi
    done
    return 0
}

# Check if server process is still alive
assert_alive() {
    if ! kill -0 "$SERVER_PID" 2>/dev/null; then
        echo -e "${RED}CRASH${NC}"
        return 1
    fi
    return 0
}

# Create a source via API and verify no crash
test_create_source() {
    local port=$1
    local instance_id=$2
    local kind=$3
    local id=$4
    local config=$5

    TOTAL=$((TOTAL + 1))
    local url="http://localhost:${port}/api/v1/instances/${instance_id}/sources"
    local body
    body="{\"kind\":\"drasi.source/${kind}\",\"name\":\"${id}\",\"autoStart\":false,\"config\":{${config}}}"

    printf "  %-45s" "source/${kind} (${id})"
    local http_code
    http_code=$(curl -s -o "$RESPONSE_FILE" -w "%{http_code}" \
        -X POST "$url" \
        -H "Content-Type: application/json" \
        -d "$body" 2>/dev/null) || http_code="000"

    if ! assert_alive; then
        FAILED=$((FAILED + 1))
        return 1
    fi

    if [[ "$http_code" == "200" || "$http_code" == "201" ]]; then
        echo -e "${GREEN}OK${NC} (HTTP ${http_code})"
        PASSED=$((PASSED + 1))
    elif [[ "$http_code" == "000" ]]; then
        echo -e "${RED}FAIL${NC} (connection refused / crash)"
        FAILED=$((FAILED + 1))
    else
        echo -e "${RED}FAIL${NC} (HTTP ${http_code})"
        cat "$RESPONSE_FILE"
        echo ""
        FAILED=$((FAILED + 1))
    fi
}

# Create a reaction via API and verify no crash
test_create_reaction() {
    local port=$1
    local instance_id=$2
    local kind=$3
    local id=$4
    local config=$5
    local delivery=${6:-null}

    TOTAL=$((TOTAL + 1))
    local url="http://localhost:${port}/api/v1/instances/${instance_id}/reactions"
    local body
    body="{\"kind\":\"drasi.reaction/${kind}\",\"name\":\"${id}\",\"inputs\":[\"smoke-query\"],\"autoStart\":false,\"delivery\":${delivery},\"config\":{${config}}}"

    printf "  %-45s" "reaction/${kind} (${id})"
    local http_code
    http_code=$(curl -s -o "$RESPONSE_FILE" -w "%{http_code}" \
        -X POST "$url" \
        -H "Content-Type: application/json" \
        -d "$body" 2>/dev/null) || http_code="000"

    if ! assert_alive; then
        FAILED=$((FAILED + 1))
        return 1
    fi

    if [[ "$http_code" == "200" || "$http_code" == "201" ]]; then
        echo -e "${GREEN}OK${NC} (HTTP ${http_code})"
        PASSED=$((PASSED + 1))
    elif [[ "$http_code" == "000" ]]; then
        echo -e "${RED}FAIL${NC} (connection refused / crash)"
        FAILED=$((FAILED + 1))
    else
        echo -e "${RED}FAIL${NC} (HTTP ${http_code})"
        cat "$RESPONSE_FILE"
        echo ""
        FAILED=$((FAILED + 1))
    fi
}

test_create_query() {
    local port=$1
    local instance_id=$2
    TOTAL=$((TOTAL + 1))
    printf "  %-45s" "continuous-model/query (smoke-query)"
    local http_code
    http_code=$(curl -s -o "$RESPONSE_FILE" -w "%{http_code}" \
        -X POST "http://localhost:${port}/api/v1/instances/${instance_id}/continuous-models" \
        -H "Content-Type: application/json" \
        -d '{"kind":"drasi.continuous-model/query","name":"smoke-query","inputs":["smoke-mock"],"bootstrap":"none","stateStore":"memory","autoStart":false,"config":{"query":"MATCH (n) RETURN n"}}' \
        2>/dev/null) || http_code="000"
    if assert_alive && [[ "$http_code" == "201" ]]; then
        echo -e "${GREEN}OK${NC} (HTTP ${http_code})"
        PASSED=$((PASSED + 1))
    else
        echo -e "${RED}FAIL${NC} (HTTP ${http_code})"
        cat "$RESPONSE_FILE"
        echo ""
        FAILED=$((FAILED + 1))
    fi
}

# Run all plugin creation tests against a running server
run_plugin_tests() {
    local port=$1
    local instance_id=$2

    echo ""
    echo "--- Sources ---"

    test_create_source "$port" "$instance_id" "mock" "smoke-mock" \
        "\"dataType\":{\"type\":\"generic\"},\"intervalMs\":60000"

    test_create_source "$port" "$instance_id" "http" "smoke-http" \
        "\"host\":\"127.0.0.1\",\"port\":19999"

    test_create_source "$port" "$instance_id" "grpc" "smoke-grpc" \
        "\"host\":\"127.0.0.1\",\"port\":19998"

    test_create_source "$port" "$instance_id" "postgres-changes" "smoke-pg-src" \
        "\"database\":\"testdb\",\"user\":\"testuser\",\"publication\":\"smoke_publication\""

    test_create_source "$port" "$instance_id" "mssql-changes" "smoke-mssql-src" \
        "\"host\":\"127.0.0.1\",\"database\":\"testdb\",\"user\":\"testuser\",\"password\":\"\${env:DRASI_PLUGIN_SMOKE_PASSWORD}\""

    echo ""
    echo "--- Continuous Models ---"
    test_create_query "$port" "$instance_id"

    echo ""
    echo "--- Reactions ---"

    test_create_reaction "$port" "$instance_id" "log" "smoke-log" \
        ""

    test_create_reaction "$port" "$instance_id" "http" "smoke-http-react" \
        "\"baseUrl\":\"http://localhost:19999\""

    test_create_reaction "$port" "$instance_id" "http" "smoke-http-adaptive" \
        "\"baseUrl\":\"http://localhost:19999\",\"adaptive\":{},\"batchEndpoint\":\"/batch\""

    test_create_reaction "$port" "$instance_id" "grpc" "smoke-grpc-react" \
        "\"endpoint\":\"http://localhost:19999\""

    test_create_reaction "$port" "$instance_id" "grpc" "smoke-grpc-adaptive" \
        "\"endpoint\":\"http://localhost:19999\",\"adaptive\":{}"

    test_create_reaction "$port" "$instance_id" "sse" "smoke-sse" \
        ""

    test_create_reaction "$port" "$instance_id" "profiler" "smoke-profiler" \
        "\"windowSize\":100,\"reportIntervalMs\":10000"

    test_create_reaction "$port" "$instance_id" "postgres-storedproc" "smoke-sp-pg" \
        "\"host\":\"127.0.0.1\",\"user\":\"testuser\",\"password\":\"\${env:DRASI_PLUGIN_SMOKE_PASSWORD}\",\"database\":\"testdb\",\"deliveryGuarantee\":\"atLeastOnce\",\"defaultTemplate\":{\"added\":{\"template\":\"SELECT 1\"}}" \
        '{"maxStreams":2,"receiptsPerStream":64}'

    test_create_reaction "$port" "$instance_id" "mysql-storedproc" "smoke-sp-mysql" \
        "\"host\":\"127.0.0.1\",\"user\":\"testuser\",\"password\":\"\${env:DRASI_PLUGIN_SMOKE_PASSWORD}\",\"database\":\"testdb\",\"deliveryGuarantee\":\"atLeastOnce\",\"defaultTemplate\":{\"added\":{\"template\":\"SELECT 1\"}}" \
        '{"maxStreams":2,"receiptsPerStream":64}'

    test_create_reaction "$port" "$instance_id" "mssql-storedproc" "smoke-sp-mssql" \
        "\"host\":\"127.0.0.1\",\"user\":\"testuser\",\"password\":\"\${env:DRASI_PLUGIN_SMOKE_PASSWORD}\",\"database\":\"testdb\",\"deliveryGuarantee\":\"atLeastOnce\",\"defaultTemplate\":{\"added\":{\"template\":\"SELECT 1\"}}" \
        '{"maxStreams":2,"receiptsPerStream":64}'

    echo ""
    echo "--- Final Health Check ---"
    TOTAL=$((TOTAL + 1))
    printf "  %-45s" "server still responsive"
    if curl -sf "http://localhost:${port}/health" >/dev/null 2>&1 && assert_alive; then
        echo -e "${GREEN}OK${NC}"
        PASSED=$((PASSED + 1))
    else
        echo -e "${RED}FAIL${NC}"
        FAILED=$((FAILED + 1))
    fi
}

# Start server and run tests for a given build mode
test_build_mode() {
    local mode=$1
    local binary=$2      # path to the binary

    echo -e "\n${CYAN}============================================${NC}"
    echo -e "${CYAN}  Testing ${mode} build${NC}"
    echo -e "${CYAN}============================================${NC}"

    if [[ ! -x "$binary" ]]; then
        echo -e "${RED}Binary not found or not executable: ${binary}${NC}"
        echo -e "${RED}Run the build first or use --skip-build=false${NC}"
        TOTAL=$((TOTAL + 1))
        FAILED=$((FAILED + 1))
        return 1
    fi

    local port
    port=$(find_free_port)
    local instance_id="smoke-test"

    # Create a minimal config
    local temporary
    temporary=$(python3 -c 'from pathlib import Path; import uuid; p = Path("target") / ("plugin-smoke-" + uuid.uuid4().hex); p.mkdir(parents=True); print(p.resolve())')
    SMOKE_WORK_DIR="$temporary"
    TEMP_CONFIG="$temporary/server.yaml"
    RESPONSE_FILE="$temporary/response.json"
    local staged_plugins="${DRASI_SERVER_TEST_PLUGINS_DIR:-$PROJECT_DIR/target/debug/plugins}"
    local library_prefix="lib"
    local library_extension="so"
    case "$(uname -s)" in
        Darwin*) library_extension="dylib" ;;
        MINGW*|MSYS*|CYGWIN*) library_prefix=""; library_extension="dll" ;;
    esac
    mkdir "$temporary/plugins"
    # The smoke cases need this bundle, not every unrelated library in staging.
    for package in mock source_http source_grpc source_postgres source_mssql \
        reaction_log reaction_http reaction_grpc reaction_sse reaction_profiler \
        reaction_storedproc_postgres reaction_storedproc_mysql reaction_storedproc_mssql \
        continuous_model_query; do
        local library="${library_prefix}drasi_${package}.${library_extension}"
        if [[ ! -f "$staged_plugins/$library" ]]; then
            echo "Missing required matching smoke plugin: $staged_plugins/$library" >&2
            TOTAL=$((TOTAL + 1))
            FAILED=$((FAILED + 1))
            return 1
        fi
        cp "$staged_plugins/$library" "$temporary/plugins/"
    done
    cat > "$TEMP_CONFIG" <<EOF
apiVersion: drasi.io/v1
host: "127.0.0.1"
port: ${port}
logLevel: "info"
persistConfig: false
autoInstallPlugins: false
enableUi: false
instances:
  - configurationStore:
      kind: redb
      path: "$temporary/configuration.redb"
      keyFile: "$temporary/configuration.key"
    definition:
      version: 1
      instance:
        id: "${instance_id}"
      stateStores:
        main:
          kind: drasi.state-store/rocksdb
          config:
            path: "$temporary/state"
      defaults:
        stateStore: main
        autoStart: false
EOF

    echo "Starting server on port ${port}..."

    # Start the server in the background, redirect output to log file
    local server_log
    server_log="$temporary/server.log"
    echo "Smoke evidence: $temporary"
    DRASI_PLUGIN_SMOKE_PASSWORD="smoke-test-only" "$binary" --config "$TEMP_CONFIG" --port "$port" \
        --plugins-dir "$temporary/plugins" \
        --skip-verification >"$server_log" 2>&1 &
    SERVER_PID=$!

    # Wait for it to be ready
    if ! wait_for_server "$port"; then
        echo -e "${RED}Server failed to start in ${mode} mode${NC}"
        echo "Server log (last 30 lines):"
        tail -30 "$server_log" 2>/dev/null | sed 's/^/    /'
        if [[ -n "$SERVER_PID" ]]; then
            kill "$SERVER_PID" 2>/dev/null || true
            wait "$SERVER_PID" 2>/dev/null || true
        fi
        SERVER_PID=""
        TOTAL=$((TOTAL + 1))
        FAILED=$((FAILED + 1))
        return 1
    fi

    echo -e "${GREEN}Server ready (PID ${SERVER_PID})${NC}"

    # Run plugin creation tests
    run_plugin_tests "$port" "$instance_id"

    # Stop the server gracefully
    echo ""
    echo "Stopping server..."
    TOTAL=$((TOTAL + 1))
    local shutdown_status=0
    kill -INT "$SERVER_PID" || shutdown_status=$?
    local waited=0
    while kill -0 "$SERVER_PID" 2>/dev/null && [[ $waited -lt 30 ]]; do
        sleep 1
        waited=$((waited + 1))
    done
    if kill -0 "$SERVER_PID" 2>/dev/null; then
        echo -e "${RED}Server did not stop within 30s${NC}"
        kill "$SERVER_PID"
        shutdown_status=1
    fi
    wait "$SERVER_PID" || shutdown_status=$?
    SERVER_PID=""
    rm -f "$TEMP_CONFIG"
    TEMP_CONFIG=""

    if [[ $shutdown_status -eq 0 ]]; then
        PASSED=$((PASSED + 1))
        echo -e "${GREEN}Server stopped cleanly${NC}"
    else
        FAILED=$((FAILED + 1))
        echo -e "${RED}Server shutdown failed (status $shutdown_status)${NC}"
    fi
}

# ============================================================
# Main
# ============================================================

cd "$PROJECT_DIR"

if ! $SKIP_BUILD; then
    bash scripts/prepare-build.sh
fi

echo -e "${CYAN}╔══════════════════════════════════════════╗${NC}"
echo -e "${CYAN}║     Drasi Plugin Smoke Test Suite        ║${NC}"
echo -e "${CYAN}╚══════════════════════════════════════════╝${NC}"

DYNAMIC_BINARY="${DRASI_SERVER_BIN:-${CARGO_TARGET_DIR:-target}/debug/drasi-server}"
if ! $SKIP_BUILD; then
    echo -e "\n${CYAN}Building dynamic binary + plugins...${NC}"
    make build-local-plugins-debug && cargo build --locked
    echo -e "${GREEN}Dynamic build complete${NC}"
fi
test_build_mode "dynamic" "$DYNAMIC_BINARY"

# ============================================================
# Summary
# ============================================================

echo ""
echo -e "${CYAN}╔══════════════════════════════════════════╗${NC}"
echo -e "${CYAN}║              Test Summary                ║${NC}"
echo -e "${CYAN}╚══════════════════════════════════════════╝${NC}"
echo ""
echo -e "  Total:   ${TOTAL}"
echo -e "  Passed:  ${GREEN}${PASSED}${NC}"
echo -e "  Skipped: ${YELLOW}${SKIPPED}${NC}"
echo -e "  Failed:  ${RED}${FAILED}${NC}"
echo ""

if [[ $FAILED -eq 0 ]]; then
    echo -e "${GREEN}All plugin smoke tests passed!${NC}"
    exit 0
else
    echo -e "${RED}Some tests failed — see output above${NC}"
    exit 1
fi
