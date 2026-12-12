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

# View Query Results
# Reads each query's current rows from the SSE reaction (its
# /snapshot/{query} route). The Server serves no query results itself.

set -e

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
EXAMPLE_DIR="$SCRIPT_DIR/.."

# Load environment variables
if [ -f "$EXAMPLE_DIR/.env" ]; then
    set -a
    source "$EXAMPLE_DIR/.env"
    set +a
fi

SSE_URL="http://localhost:${SSE_PORT:-8081}"

rows() {
    curl -s "$SSE_URL/snapshot/$1" | python3 -c 'import json, sys; print(json.dumps([change["after"] for change in json.load(sys.stdin)], indent=4))' 2>/dev/null \
        || curl -s "$SSE_URL/snapshot/$1"
}

echo "=== GitHub Webhooks - Query Results ==="
echo

echo "--- Recent Pushes ---"
rows recent-pushes
echo

echo "--- Open Pull Requests ---"
rows open-pull-requests
echo

echo "--- Issues Opened ---"
rows issues-opened
echo
