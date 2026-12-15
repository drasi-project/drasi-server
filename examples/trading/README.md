# Drasi Trading Demo

A real-time stock trading dashboard that demonstrates **change-driven web application development** using Drasi Server. This example teaches you how to build applications that react instantly to data changes from multiple sources, without polling or complex event processing.

## What You'll Learn

By exploring this example, you'll understand:

1. **What Drasi Is** - A data change processing platform that detects meaningful changes through continuous queries
2. **Continuous Queries** - Queries that maintain live result sets and notify you when results change
3. **Multi-Source Integration** - Combining data from PostgreSQL (CDC) and HTTP sources in a single query
4. **Synthetic Joins** - Creating relationships between data from different sources without database foreign keys
5. **Change-Driven Architecture** - Building UIs that update only when data actually changes (no polling)
6. **Server-Sent Events (SSE)** - Using Drasi's reaction system to push changes to connected clients

## Understanding Drasi

### The Problem Drasi Solves

Traditional approaches to building reactive applications require:
- **Polling**: Repeatedly querying databases for changes (wasteful, laggy)
- **Event Parsing**: Writing complex code to interpret generic database events
- **State Management**: Manually tracking what data you've seen before
- **Multi-Source Coordination**: Building custom pipelines to join data from different systems

### Drasi's Approach

Drasi inverts this model. Instead of reacting to low-level database events, you write **continuous queries** that define exactly what changes matter to you:

```cypher
-- "Notify me when any stock in my watchlist has a price change"
MATCH (s:stocks)-[:HAS_PRICE]->(sp:stock_prices)
WHERE s.symbol IN ['AAPL', 'MSFT', 'GOOGL']
RETURN s.symbol, sp.price, sp.previous_close
```

Drasi continuously evaluates this query against your data sources and notifies you **only when the result set changes**—not on every database change.

### Core Concepts

| Concept | Description | In This Example |
|---------|-------------|-----------------|
| **Source** | A data repository that Drasi monitors for changes | PostgreSQL (stocks, portfolio tables) + HTTP (real-time prices) |
| **Continuous Query** | A graph query that maintains a live result set | 11 queries: watchlist, portfolio, summary, sectors, gainers, losers, volume, ticker, orders, stale orders, expiring orders |
| **Reaction** | An action triggered when query results change | SSE reaction pushes changes to the React app |
| **Synthetic Join** | A relationship defined in queries, not in the database | `HAS_PRICE` links stocks to prices across sources |

## Architecture

```mermaid
flowchart TB
    subgraph Sources["Data Sources"]
        PG[(PostgreSQL DB<br/>Port 5632<br/>stocks & portfolio)]
        GEN[Python Price<br/>Generator]
    end

    subgraph Drasi["Drasi Server · Port 8280"]
        SRC1[postgres-stocks<br/>CDC Source]
        SRC2[price-feed<br/>HTTP Source<br/>Port 9100]

        subgraph QE["Continuous Query Engine"]
            Q1[watchlist-query]
            Q2[portfolio-query]
            Q3[top-gainers-query]
            Q4[top-losers-query]
            Q5[high-volume-query]
            Q6[price-ticker-query]
        end

        SSE[SSE Reaction<br/>Port 8281]
    end

    subgraph App["React App · Port 5273"]
        UI[Trading Dashboard]
        W[Watchlist]
        P[Portfolio]
        G[Top Gainers]
        L[Top Losers]
        V[High Volume]
        T[Stock Ticker]
    end

    PG -->|WAL/CDC| SRC1
    GEN -->|HTTP POST| SRC2
    SRC1 --> QE
    SRC2 --> QE
    QE --> SSE
    SSE -->|Server-Sent Events| UI
    UI --- W & P & G & L & V & T
```

**Key Data Flows:**

1. **PostgreSQL → PostgreSQL Source**: Logical replication streams changes from `stocks` and `portfolio` tables
2. **Price Generator → HTTP Source**: Python script POSTs price updates to the HTTP source endpoint
3. **Sources → Query Engine**: Both sources feed data into the continuous query engine
4. **Query Engine → SSE Reaction**: Query result changes trigger the SSE reaction
5. **SSE → React App**: Server-Sent Events push updates to the browser in real-time

## Quick Start

This configuration requires a matching local Server/Core/plugin build.
Registry fallback is deliberately disabled until the matching plugin libraries
are published. It preserves the usual demo ports and existing database data.

### Option 1: Dev Container

Open this repository in VS Code and select **"Reopen in Container"**, then
**"Drasi Server - Trading Demo"**. The container still needs the matching local
build below; the older registry-based post-create recipe does not qualify the
Trading definition. Do not mix its installed legacy PostgreSQL libraries
with this configuration.

### Option 2: GitHub Codespaces

Select the Trading dev container in Codespaces, prepare the matching local
build below, then run `start-demo.sh --plugin-source local`. Open forwarded port
**5273**. An old registry-only preparation is not a substitute for that build.

Both routes must use the same Cargo-selected local Core checkout and the six
matching libraries listed below. Existing mismatched checkouts or stale binaries fail rather
than being overwritten or silently replaced by registry artifacts.

### Option 3: Run Locally

#### Prerequisites

- **Docker** and Docker Compose (for PostgreSQL)
- **Node.js 22** and npm (the existing CI baseline)
- **Python 3.11+** (plugin preparation and the price generator)
- **Rust toolchain** from the repository's `rust-toolchain.toml`

#### One-Command Start

```bash
# From the Server root, after preparing the existing Node/Python dependencies:
./examples/trading/build-local-plugins.sh
./examples/trading/start-demo.sh --plugin-source local
```

This script:
1. Starts PostgreSQL with sample data (50 stocks, 8 portfolio positions)
2. Checks the matched local build and starts the Trading API, including initial prices
3. Starts the Drasi instance with its sources; the app merges its queries and SSE reaction
4. Starts the React app and gated Python price generator

**Open http://localhost:5273** to see the live trading dashboard.

The current workspace already selects the sibling Core through path dependencies.
The build script uses Cargo's actual dependency origins, not the mere presence of
a directory. It builds the Server, the PostgreSQL/HTTP source and bootstrap
libraries, the query plugin (Continuous Queries) and the SSE reaction.

```bash
./examples/trading/build-local-plugins.sh
./examples/trading/start-demo.sh --plugin-source local
```

The build script uses `cargo metadata` to discover the selected checkout. It
validates the Trading configuration and plugin ABI/target and installs into an isolated
`examples/trading/plugins/local` directory. Local mode never falls back to
GHCR. If the server, either checkout, or any plugin changes afterward, rerun the
build script.

`--plugin-source local` is the startup default. `--plugin-source registry` fails
explicitly for this unpublished plugin set; it does not install old
PostgreSQL/scriptfile plugins as a fallback.

To stop everything:
```bash
./stop-demo.sh
```

### Manual Setup (For Learning)

For a deeper understanding, start each component individually:

#### Step 1: Start the Database

```bash
cd database
docker-compose up -d
```

This starts PostgreSQL with:
- `stocks` table: 50 stocks with symbol, name, sector, market cap
- `portfolio` table: 8 demo positions
- Logical replication configured for CDC

#### Step 2: Build and Start Drasi Server

```bash
# From the Server root; build matching libraries first.
export DRASI_HTTP_PRICE_FEED_HOST=127.0.0.1 DRASI_HTTP_PRICE_FEED_PORT=9100
export POSTGRES_PASSWORD=drasi_password
./target/release/drasi-server \
    --config examples/trading/server/trading-sources-only.yaml \
    --plugins-dir examples/trading/plugins/local --skip-verification
```

Start `python3 mock-generator/trading_api.py` before opening the React app.
Its `/api/initial-prices` endpoint serves the existing bounded 50-price JSONL
seed to HTTP bootstrap. `TRADING_SNAPSHOT_URL` overrides that endpoint.
PostgreSQL connection overrides are the existing `POSTGRES_HOST`, `POSTGRES_PORT`,
`POSTGRES_DB`, `POSTGRES_USER` and `POSTGRES_PASSWORD`; `TRADING_STOCKS_SLOT`,
`TRADING_STOCKS_PUBLICATION`, `TRADING_BROKER_SLOT` and `TRADING_BROKER_PUBLICATION`
name the replication slots and publications. They must already exist; startup
checks them without resetting anything.

The local directory contains `drasi-source-postgres`, `drasi-bootstrap-provider-postgres`,
`drasi-source-http`, `drasi-bootstrap-provider-http`, `drasi-continuous-model-query` and
`drasi-reaction-sse`. `trading-sources-only.yaml` is the instance's graph
definition with its sources and their bootstrap providers:

- `postgres-stocks`: one shared source for the stock/portfolio/watchlist queries
- `postgres-broker`: one shared source for the order queries
- `price-feed`: one HTTP source for live prices

Each source has a bootstrap provider (`drasi.bootstrap-provider/postgres-snapshot` or
`drasi.bootstrap-provider/http`); queries that read both a PostgreSQL source and
`price-feed` initialize from both. The definition is the sources part of the
definition corpus seed `examples/trading/trading.yaml` in drasi-core
(`components/host-sdk/tests/definition_corpus/documents/drasi-server/`).

#### Step 3: Start the React Application

```bash
cd app
npm install
npm run dev
```

At startup the app automatically:
1. Resolves the demo's single instance and attempts a read-only connection
2. On a typed eligible error, reads every Trading entry (each query and the
   `sse-stream` reaction) and, if any is missing, merges the Trading entries into
   the instance's definition with one `PUT /definition?mode=merge` guarded by the
   current revision (`expectedRevision`, read from `GET /runtime`)
3. Starts any stopped entry and waits until every one is Running
4. Reuses existing running resources without redundant writes

No manual query/reaction setup is needed. `TradingProvider` owns this behavior;
the reusable package is connect-only. On a multi-instance server configure
`<TradingProvider instanceId="your-instance">` explicitly instead of guessing
the first instance. The normal REST/SSE URLs remain 8280/8281.
An existing entry with the same name must have the same kind, inputs and every
setting the app writes (settings the app does not write are the operator's);
otherwise setup fails with `INCOMPATIBLE_RESOURCE` and writes nothing. A merge
only adds the missing entries. If another tab or client changes the definition
first, the revision conflict makes setup re-read and re-check before trying
again (at most three merges).

The queries are Continuous Queries (`drasi.continuous-model/query`) and the reaction is a
`drasi.reaction/sse` that reads all of them. The reaction listens on
`127.0.0.1` (the SSE plugin refuses an unauthenticated listener on any other
address) and allows the page's origin (`corsAllowedOrigins`). It sends each
change as a standard graph change naming its query
(`{output: {alias, component, port}, sequence, publishedAt, changes}`) and
serves each query's current rows at `/snapshot/{query}` beside `/events`; the
app reads both with `nativeGraphResultAdapter` and `graphSnapshots`.

#### Step 4: Start the Price Generator

```bash
cd mock-generator
pip install -r requirements.txt
python3 simple_price_generator.py
```

The generator reads `GET /runtime` and waits until the app's `sse-stream`
reaction exists and every query is Running before sending prices; it takes the
`price-feed` source's component UUID from the same response. HTTP initialization has no atomic replay boundary: this ordering is not
a durable HTTP recovery protocol. `DRASI_SERVER_URL`, `DRASI_INSTANCE_ID` and
`TRADING_PRICE_SOURCE_URL` override its endpoints.

The app preserves its normal ports; isolated runs can set `VITE_DRASI_SERVER_URL`,
`VITE_TRADING_SSE_HOST`, `VITE_TRADING_SSE_PORT` and `VITE_TRADING_SSE_URL`.
`TRADING_API_HOST`/`TRADING_API_PORT` configure the Python API.

### Regression checks

See [Testing and behavior baseline](TESTING.md) for executable app integration
tests, deterministic browser/visual fixtures, clean tarball consumption and
real-server smoke prerequisites. These test-only ports and fixtures do not
change the startup commands or URLs above.

For a real-server run, use the fresh, loopback-only proof in
[`../postgres/README.md`](../postgres/README.md). It invokes the actual app setup,
real Trading API and plugins, verifies joined snapshots, live price/PG
changes, aggregation and rollback behavior, observes real SSE, and removes only
its own container/processes/state. The host-side mixed bootstrap proof additionally
checks concurrent PG writes during held HTTP initialization, feedback fencing,
memory restart and actual child retirement on both Tokio runtimes.

## How It Works

### Data Flow

1. **PostgreSQL Source** (`postgres-stocks`) streams changes from PostgreSQL
2. **Price Generator** sends HTTP POST requests with price updates
3. **HTTP Source** (`price-feed`) ingests prices as `stock_prices` nodes
4. **Continuous Queries** join data from both sources using synthetic relationships
5. **Query Engine** detects when result sets change
6. **SSE Reaction** pushes changes to connected clients
7. **React App** updates only the affected UI components

### Synthetic Joins Explained

The magic of this demo is **synthetic joins**—relationships that exist in queries, not in the database.

Consider the portfolio query:
```cypher
MATCH (p:portfolio)-[:OWNS_STOCK]->(s:stocks)-[:HAS_PRICE]->(sp:stock_prices)
RETURN p.symbol, s.name, sp.price, ...
```

There's no `OWNS_STOCK` or `HAS_PRICE` relationship in PostgreSQL. Instead, the query defines these relationships:

```typescript
// In services/queries.ts
const hasPrice: QueryJoin = {
  id: 'HAS_PRICE',
  keys: [
    { label: 'stocks', property: 'symbol' },      // stocks.symbol
    { label: 'stock_prices', property: 'symbol' } // stock_prices.symbol (from HTTP)
  ]
};
```

Drasi automatically creates and maintains these relationships when:
- `stocks.symbol === stock_prices.symbol`

This lets you:
- **Join data across different sources** (PostgreSQL + HTTP)
- **Avoid schema changes** in your existing databases
- **Define relationships semantically** based on your query needs

### The React Integration

The UI is built on a **standalone, reusable component package**,
[`@drasi/react`](../../dev-tools/react), which lives in the repo's
`dev-tools/react` directory but is completely independent of this example. The app
consumes it exactly like an external dependency (`@drasi/react`). The package
provides a single multiplexed SSE connection, React hooks for live query results,
provider-free `DataTable` presentation and `Modal`, headless sort/motion hooks
and a small live `QueryTable` composition. Trading's local `TradingQueryTable` adds the
demo's tutorial and fullscreen UI; those features are not package behavior.

A component subscribes to a continuous query with the `useDrasiQuery` hook (or by
using Trading's `TradingQueryTable` wrapper):

```typescript
import { useDrasiQuery } from '@drasi/react/react';
import { tradingQueryOptions } from './drasi/queryOptions';

// Subscribe to a continuous query over the shared connection
const { data, loading, lastUpdate } = useDrasiQuery(
  'watchlist-query', tradingQueryOptions('watchlist-query'),
);

// data updates automatically when query results change
// No polling. No manual refetching. No WebSocket plumbing.
```

The shared connection is established once near the root of the app by wrapping it
in the app-owned `<TradingProvider>` (see `app/src/main.tsx`):

```tsx
import { TradingProvider } from '@/drasi/TradingProvider';

<TradingProvider>
  <App />
</TradingProvider>
```

Under the hood:
1. `TradingProvider` attempts `DrasiClient.initialize({ maxInitialReconnectAttempts: 1 })` with explicit instance,
   query IDs and `{ id, endpoint }` reaction references. The package only reads.
   `ensureTradingResources.ts` catches eligible typed failures and owns setup.
2. The package's `DrasiSSEClient` maintains a **single** EventSource connection
   and multiplexes every query over it
3. Query results flow as Server-Sent Events and are fanned out to subscribers by
   query id
4. `useDrasiQuery` updates component state when the relevant query changes

All the trading‑specific knowledge — the list of queries, the SSE reaction
settings, how to route aggregation result changes, and per‑query
key/transform/sort rules — lives in the app under `app/src/drasi/`, so the package
itself stays generic and reusable. See [Reusable React components](#reusable-react-components)
for details.

Setup is shared across concurrent consumers, with Web Locks for tabs where
available and 409/read validation otherwise. It has a 60-second deadline,
10-second request timeouts, readiness polling and cancellation when the last
consumer unmounts. Starting/bootstrapping resources are waited on, never started
again. Partial success is retained and reused on a later explicit retry.
The first connection and the one post-setup connection each allow only one
initial retry; a persistent Starting result reaches the provisioner after one
default 1-second backoff, not ten. Its setup deadline then remains 60 seconds.
Once ready, all configured reconnect attempts remain available. Exhausted
pre-ready network failures surface Retry rather than provisioning.
Create/start and setup-deadline failures retain the active instance/resource
identity and any received HTTP status. Caller cancellation keeps its abort
identity and stops work without displaying an unmount error.

Before writing, Trading checks every existing Trading entry: its kind, its
ordered inputs and each setting the app writes — query text (ignoring outer
whitespace), joins and `outboxCapacity`; the reaction's host, port, path,
heartbeat and allowed origins. Conflict, malformed data, auth, unknown instance
and network failures stop setup; it never overwrites entries or installs plugins.
All writes use the resolved instance. Successful initial read-only connections
do not run this desired-definition preflight or reconcile deployment settings.

The app uses the package's controlled `DrasiClientProvider` to bind hooks to the
same single client during resolution/setup and streaming. Terminal errors keep
their `DrasiError` identity and show a **Retry connection** control; stream/network
errors alone never authorize creation. Package reconnect/snapshot attempts are
bounded as described in its [error/retry contract](../../dev-tools/react/README.md#errors-and-recovery).
Business actions, financial transforms, query/source/join ordering, routing,
sorting defaults and successful dashboard appearance are unchanged.

For non-local hosting, use TLS and configure the reverse proxy's
`Content-Security-Policy`, `Strict-Transport-Security`,
`X-Content-Type-Options: nosniff` and `X-Frame-Options: DENY` headers, together
with explicit allowed origins and appropriate authentication.

### Reusable React components

The [`@drasi/react`](../../dev-tools/react) package (in the repo's
`dev-tools/react` directory) is an independent, documented React package extracted
from this example so it can be reused in any Drasi application:

| Export | Purpose |
|--------|---------|
| `DrasiProvider` | Connects to existing running resources using explicit references |
| `DrasiClientProvider` | Binds hooks to an app-owned lifecycle without another connection |
| `DrasiError` | Stable typed error codes, resource/instance identity and retryability |
| `useDrasiQuery` | Subscribe to a query; returns its accumulated, live result set |
| `useDrasiConnectionStatus` | Track connection/reconnection state |
| `useTableSort` / `useRowAnimation` | Headless sort and animation state shared by multiple presentations |
| `useReducedMotion` | Live reduced-motion preference, with a false server-rendering snapshot |
| `DataTable` | Provider-free presentation of readonly rows and app-owned state |
| `Modal` / `ModalProps` | Controlled, provider-free dialog behavior; Trading supplies visible cards, forms and close controls |
| `TableHeight` | Validated numeric/explicit-unit/token table sizes, not utility class names |
| `QueryTable` / `queryTableState` | Small live table composition / pure query-to-presentation state adapter |
| `DrasiClient` / `DrasiSSEClient` | Low-level orchestrator and SSE multiplexer |

The app declares `@drasi/react` as
`file:../../../dev-tools/react`. Its `predev` and `prebuild` scripts build the
package before Vite runs, and `app/src/main.tsx` imports
`@drasi/react/styles.css`. There are no package source aliases or consumer
Tailwind content scans: the app consumes the package's built JavaScript,
declarations, and self-contained stylesheet.

The app imports transport/types from `@drasi/react/client`, bindings from
`@drasi/react/react`, and presentation from `@drasi/react/components`.
The root remains a convenience export. Client-only consumers need no React
runtime or React types; hooks do not load components, Radix, React DOM or CSS.
The components/root entrypoints include Modal's pinned Radix Dialog dependency.
Neither table imports CSS implicitly or contains tutorial/fullscreen behavior.
All entrypoints ship real ESM/CommonJS and declaration artifacts. Trading
retains React 18.3.1; React 19 is not claimed.

The app's `TradingQueryDefinition` remains a creation-only shape with explicit
Cypher and ordered sources/joins; it is not the package's complete read-only
`QueryConfig` DTO. Incoming object fields are `unknown`, and app-owned guards
validate the actual per-query projection. High-volume rows, for example, have
`volume` but no `previousClose`; the app does not invent a value for it.
Portfolio numeric conversion retains the existing `parseFloat`, missing/null,
empty-string and invalid-number behavior. Query text, financial calculations
and the known market-mover default sorting remain unchanged.

The package provider compares plain reference/configuration values rather than
object identities, while callable fetch/auth/stream/adapter identities are
material. Trading keeps app-owned lifecycle/provisioning and the controlled
binding; it does not switch back to a package provisioner. See the package's
[auth](../../dev-tools/react/README.md#authentication-and-injected-transports),
[ownership](../../dev-tools/react/README.md#ownership-and-reconfiguration),
[SSR](../../dev-tools/react/README.md#ssr-and-import-safety) and
[P4 migration](../../dev-tools/react/README.md#p4--163-part-b-migration) contracts.

#### App-owned tables and inspection (P5 / #164 Part A)

`app/src/components/TradingQueryTable.tsx` owns one `useDrasiQuery`
subscription, one shared `useTableSort` controller and one `useRowAnimation`
tracker. It passes `queryTableState(query, retryConnection)` and the shared
sort/animation state to normal and fullscreen `DataTable` cards. The existing
FLIP transition, card markup and appearance stay app-owned; opening a second
presentation does not create another subscription or socket. Tutorial snippets
now correctly show `<TradingQueryTable ...>` rather than implying these
demo-specific features belong to the package's QueryTable.

The local wrapper's `codeSnippet` enables its code button. Only clicking that
button with a snippet mounts `QueryInspector`, whose `useDrasiQueryDefinition`
hook performs the optional GET. Closing unmounts the inspector and aborts the
read. For its own read failure, **Retry query definition** rekeys only that read,
never the query subscription or shared connection. If the inspector's non-null
error is the **same object** as `useDrasiClient().error`, it instead offers
**Retry connection** and calls the provider's retry callback. Identical error
codes/messages alone do not select shared recovery; no new package API is
needed. Async results update the already-open code view and copy content
instead of leaving a frozen loading message. Query formatting, tutorial
snippets, Drasi UI links and `CodeViewerDialog` are all app-owned;
`CodeViewerDialog` is no longer a package export.

Plain package tables and closed inspectors do not request tutorial definitions.
This does **not** remove the required initial resource-validation GETs or the
query-resource check performed by every subscription's `getQueryResults` before
its snapshot. Those are connect-only correctness checks, not tutorial traffic.

`useTableSort` supports controlled `sort` (including explicit null) and a
one-time uncontrolled `defaultSort`; null restores input order. Both card
presentations use the same state, not synchronized copies of a second sorting
implementation. All 11 queries, numeric conversions, business filters and
existing default sorts remain unchanged. App actions and provisioning remain
outside the reusable package.

See the package's [P5 migration](../../dev-tools/react/README.md#p5--164-part-a-migration)
and [composition recipes](../../dev-tools/react/README.md#app-owned-composition).
This follows #207 at `20561c13dd74929855dfbe605bb1fac23e5a49f4` under tracker
#161. At P5, package CSS remained byte-for-byte unchanged, including the
legacy dialog/fullscreen rules used here. The P6 contract below supersedes
that historical presentation boundary; no new example app/Storybook (#165)
or backend/protocol change is included.

#### Dialog, theme, sizing and motion contracts (P6 / #164 Part B)

Fullscreen, the lazy CodeViewer and the narrow shared `BaseDialog` adapter use
the same package `Modal`. Trading still owns the visible titles, cards, forms,
actions and close/cancel controls; field labels are associated with inputs.
Modal's required title supplies its accessible name, and its body portal
provides focus containment, topmost Escape/outside dismissal, background
pointer shielding and shared scroll ownership through pinned Radix Dialog
**1.1.15**. Closing restores focus to an eligible return/opening/fallback
target without escaping a surviving modal. Do not add competing document-level
Escape listeners or body-overflow toggles to individual Trading dialogs.

The shared adapter keeps `trading-dialog` cards at natural height with visible
overflow, while the scrollable `trading-dialog-overlay` uses safe centering.
This preserves the app-owned card rendering rather than adding a second card
scrollbar. Small-height checks must still verify scrolling and visibility of
keyboard-focused controls, including first/last-control wrapping. Modal's
maintained geometry helper reveals an in-content focused control instantly
only when needed, bounded to that dialog's overlay; default decorative motion
does not make focus revelation animate or permit background-page scrolling.

CodeViewer remains app-owned and mounts only while inspection is open.
Definition reads, asynchronous display/copy updates, retry scopes and close
cancellation are unchanged. App-only Radix Tabs **1.1.13** supplies a named
tablist and linked tabs/panels, ArrowLeft/ArrowRight/Home/End automatic
selection and Enter/Space activation. Copy is outside the tablist; tutorial
snippets, formatting and server-UI links have not moved back into the package.

Package components now default to light colors, with scoped `var()` fallbacks.
Trading explicitly retains its exact dark values on `body` in
`app/src/index.css`; `CodeViewerDialog.css` owns code-viewer presentation.
Modal copies resolved local `--drasi-*` tokens and typography from its inline
theme source into the body portal. Trading also sets
`--drasi-line-height: 1.5` on `body`, preserving unitless proportions for
differently sized titles, tabs and content. A copied computed pixel line
height alone cannot preserve those proportions. See the package's
[theme contract and refresh limits](../../dev-tools/react/README.md#scoped-themes-and-portals)
before adding a custom wrapper. The generic package needs neither Tailwind
nor source scanning; Trading's own utility classes remain app-specific.

Tables and tutorial snippets use `height={400}`, not the old `h-[400px]`
height class. The normal **400px** card, fullscreen **32px** inset and
`calc(100vw - 64px)` / `calc(100vh - 64px)` bounds are retained. A length or
custom-property reference is also valid; invalid runtime sizes throw instead
of silently becoming classes. `height` overrides `style.height`; omitting it
preserves inline height or the inherited token's 400px fallback.

Sort buttons are native controls inside column headers, with `aria-sort` on
the header and a table name from `ariaLabel` or `title`. Row actions retain
names, disabled behavior and loading/busy state. Each table viewport is also a
named, native focus stop for Arrow/PageUp/PageDown scrolling when content
overflows; non-sortable tables without actions do not depend on interactive
cells for keyboard access. Default **350ms** fullscreen
motion is unchanged. Reduced motion suppresses automatic/controlled row
animation and completes expansion/collapse immediately; changing preference
mid-transition cancels/completes pending motion without delaying data updates.

StockTicker's waiting and populated views both expose the named region
**Live stock ticker**. This semantic region does not add `aria-live`
announcements or change its existing animation, data handling or pixels.

All eleven queries, raw keys, financial transforms, provisioning, sorting
defaults and the documented market-mover discrepancy remain frozen. The five
original visual PNG images remain the unchanged compatibility expectations,
not replacements for accessibility evidence. The package remains private.
The original P6 feature kept its predecessor's runtime pins; the approved
normal parent integration now inherits server 0.2.3, registry library 0.9.1,
host SDK 0.11.0 and the signed SSE 0.3.6 / native ABI 0.13 plugin set.
This does not change the presentation, query, result or no-cursor guarantees.

See the [P6 migration and executable recipes](../../dev-tools/react/README.md#p6--164-part-b-migration)
and [P6 evidence/checklist](TESTING.md#p6-presentation-contracts-and-evidence).
The linked evidence records measured gates; the owning draft PR records
exact-head CI. Full-rule Trading axe checks reject new/worsened findings
against exact predecessor fingerprints without changing original colors or
hiding retained violations/incomplete checks. Generic controls still require
zero violations. This is non-regression, not contrast-clean status. Automated
axe, DOM/ARIA, accessibility-tree and keyboard checks do **not** establish a
human screen-reader pass. Actual human AT acceptance remains pending;
development readiness is not merge/release permission.

#### Result identity and recovery (#163 Part B)

Every Trading hook and table supplies `tradingQueryOptions(queryId)`: required
raw `getKey`, a validating `transform`, and pure derived sorting/filtering.
Keys are nonempty business identities, never serialized whole rows. Portfolio
uses position ID with the existing symbol fallback, summary uses its singleton
key, and the remaining queries retain their existing symbol/sector/ID choices.
Sparse deletes are keyed **before** projection; a portfolio `{ id }` delete
does not need prices or a symbol. `TradingQueryTable.rowKey`, forwarded to
DataTable, is a separate transformed render/animation key. Portfolio uses the
same position identity there;
the existing symbol-based edit/delete lookup and order identity limitations
remain documented in [TESTING.md](TESTING.md#known-baseline-limitations-not-refactor-regressions).

`config.ts` selects `tradingResultAdapter` (`nativeGraphResultAdapter`) and the
reaction's `/snapshot/{query}` route once at module scope. Every SSE frame names
the query it belongs to (its output `alias`), so the app needs no content-based
routing. Rows are kept by each change's canonical element identity; a delete
needs no projection fields. A frame without an output fails safely with
`INVALID_PAYLOAD` and is not printed to the console.

Hooks expose `status`, `stale`, `errorScope` and query-local `retry()` alongside
data/loading/error/lastUpdate. Query retry refreshes only that subscription's
REST read; shared connection retry remains `useDrasiClient().retry`. The app's
controlled provider owns setup/connection lifecycle, not a second package owner.

REST snapshots and SSE have no shared cursor. Any nonempty delta overlapping a
snapshot produces visible `SNAPSHOT_OVERLAP` and bounded read reconciliation,
not replay of ambiguously ordered changes. Pending changes are counted without
retaining their row bodies (default limit 10,000); overflow aborts the read and
surfaces `RESULT_BUFFER_OVERFLOW`. Recovery uses a finite retry budget and
retains last-good rows as stale where available. Query protocol errors do not
close the shared stream. A successful read with no known overlap is still
best effort, **not** an atomic, gap-free or exactly-once consistency guarantee.

Validate the package independently before consuming it:

```bash
cd ../../dev-tools/react
npm ci
npm run typecheck
npm test
npm run build
npm pack --dry-run
```

Full API documentation, usage, styling, and build instructions are in
[`dev-tools/react/README.md`](../../dev-tools/react/README.md).

## Code Examples

### Adding the queries

Edit the real declarations in `app/src/services/queries.ts`. `config.ts` turns
each into a Continuous Query (`drasi.continuous-model/query`) entry (`TRADING_DEFINITION`), and
the app merges them, with the reaction, into the instance's definition:

```typescript
const runtime = await (await fetch(`${server}/api/v1/instances/trading-server/runtime`)).json();
await fetch(
  `${server}/api/v1/instances/trading-server/definition?mode=merge&expectedRevision=${runtime.data.revision}`,
  {
    method: 'PUT',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({
      version: 1,
      continuousModels: {
        'portfolio-query': {
          kind: 'drasi.continuous-model/query',
          inputs: ['postgres-stocks', 'price-feed'],
          config: { query: '...', joins: [/* ... */], outboxCapacity: 1000 },
        },
      },
    }),
  },
);
```

A merge adds and updates only the entries it names. Changing an existing query
updates it in place; renaming one is a removal plus an addition. Use
`POST /definition/preview` first to see the plan.

### Adding an SSE reaction

```typescript
await fetch(`${server}/api/v1/instances/trading-server/definition?mode=merge&expectedRevision=${revision}`, {
  method: 'PUT',
  headers: { 'Content-Type': 'application/json' },
  body: JSON.stringify({
    version: 1,
    reactions: {
      'my-stream': {
        kind: 'drasi.reaction/sse',
        inputs: ['portfolio-query'],
        config: { host: '127.0.0.1', port: 8282, ssePath: '/events', heartbeatIntervalMs: 15000 },
      },
    },
  }),
});
```

A reaction's inputs cannot change while it is built: to stream other queries,
remove it and add it again under the new inputs.

### Listening to SSE Events

```typescript
const eventSource = new EventSource('http://localhost:8281/events');

eventSource.onmessage = (event) => {
  const frame = JSON.parse(event.data);
  if (frame.type === 'heartbeat') return;
  // frame.output.alias - the query's name
  // frame.sequence     - the reaction's frame number
  // frame.changes      - [{operation: 'ADD'|'REPLACE'|'PATCH'|'DELETE',
  //                        identity: {namespace, id}, before?, after?, removedProperties?}]
  for (const change of frame.changes) {
    // ADD/REPLACE carry the row's complete `after`; DELETE removes `identity`.
  }
};

// Current rows of one query, as ADD changes:
const rows = await (await fetch('http://localhost:8281/snapshot/portfolio-query')).json();
```

### Sending Data to HTTP Source

The HTTP source's `/sources/{id}/events` route takes the source's component
UUID, not its name. Look the UUID up by name from the source's status:

```python
import requests

price_feed = requests.get(
    'http://localhost:8280/api/v1/instances/trading-server/sources/price-feed/status', timeout=10,
).json()['data']['id']

# The price generator sends events like this:
event = {
    "operation": "update",
    "element": {
        "type": "node",
        "id": "price_AAPL",
        "labels": ["stock_prices"],
        "properties": {
            "symbol": "AAPL",
            "price": 175.50,
            "previous_close": 174.00,
            "volume": 45000000
        }
    },
    "timestamp": 1234567890000000000  # nanoseconds
}

response = requests.post(
    f'http://localhost:9100/sources/{price_feed}/events', json=event, timeout=10,
)
response.raise_for_status()
```

The price generator reads the same UUID from `GET /runtime`. Server also
proxies the push: `POST /api/v1/instances/trading-server/sources/price-feed/push`
takes the source's name.

## UI Components

| Component | Query | What It Shows |
|-----------|-------|---------------|
| **Watchlist** | `watchlist-query` | 5 selected stocks (AAPL, MSFT, GOOGL, TSLA, NVDA) with live prices |
| **Portfolio** | `portfolio-query` | Your holdings with real-time P/L calculations |
| **Top Gainers** | `top-gainers-query` | Stocks where `price > previous_close` |
| **Top Losers** | `top-losers-query` | Stocks where `price < previous_close` |
| **High Volume** | `high-volume-query` | Stocks with `volume > 10,000,000` |
| **Stock Ticker** | `price-ticker-query` | All price updates in a scrolling ticker |

## Configuration Files

| File | Purpose |
|------|---------|
| `server/trading-sources-only.yaml` | Server configuration: the instance's definition with its sources and bootstrap providers |
| `database/docker-compose.yml` | PostgreSQL container with replication |
| `database/init.sql` | Schema, sample data, replication setup |
| `build-local-plugins.sh` | Builds and validates a matched local server/plugin set |
| `../../dev-tools/react/` | Reusable providers, headless hooks, `DataTable` and `QueryTable` — see [`dev-tools/react/README.md`](../../dev-tools/react/README.md) |
| `app/src/components/TradingQueryTable.tsx` | App-owned normal/fullscreen cards sharing query, sort and animation state |
| `app/src/components/QueryInspector.tsx` / `CodeViewerDialog.tsx` | On-demand definition reads and tutorial/code presentation |
| `app/src/services/queries.ts` | Continuous query definitions |
| `app/src/drasi/config.ts` | App-specific Drasi config: query entries, SSE reaction, snapshot route |
| `app/src/drasi/ensureTradingResources.ts` | Preflight and guarded definition merge of the Trading entries |
| `app/src/drasi/queryOptions.ts` | Per-query key/transform/sort options passed to the shared components |
| `mock-generator/simple_price_generator.py` | Simulated market data feed |

## Troubleshooting

### "Replication slot already exists"

Inspect slot database/plugin identity, retained WAL, publication coverage and
active readers. The shared factories use the configured live slot; they never
drop/recreate it. Do not run a replication-clean/reset script to suppress a
binding or initialization error.

### Queries not updating

1. Check every component is Running: `curl http://localhost:8280/api/v1/instances/trading-server/runtime`
2. Check the queries are in the definition: `curl http://localhost:8280/api/v1/instances/trading-server/definition`
3. Check SSE connection in browser DevTools (Network tab, filter by EventSource)

### Existing database and recovery

Keep the volume, slots and retained data intact. Diagnose a failed consumer or
binding before an explicit operator-controlled recovery. Use the isolated proof
instead of resetting a demo installation. Native schema discovery is still a
separate migration gap; these memory-consumer checks do not qualify cold restart
with undrained persistent input pipes.

### Port conflicts

```bash
# Check what's using ports
lsof -i :8280  # Drasi Server
lsof -i :9100  # HTTP Source
lsof -i :8281 # SSE Reaction
lsof -i :5273  # React app
lsof -i :5632  # PostgreSQL
```

### Local plugins are incompatible

Local plugin mode requires Drasi Server and all six plugins to resolve
`drasi-core`, `drasi-lib`, `drasi-plugin-sdk`, `drasi-host-sdk`, and
`drasi-ffi-primitives` from the same local checkout. Cargo patches still obey dependency version requirements;
an enabled patch is ignored when the local package version does not satisfy the
requirement in `Cargo.toml`.

After changing either repository or its patch configuration, rebuild:

```bash
./examples/trading/build-local-plugins.sh
```

The script reports whether a dependency still resolved from crates.io, whether
the local packages came from different checkouts, and whether the plugin ABI or
target differs from the rebuilt server.

## Key Concepts Demonstrated

| Concept | Traditional Approach | Drasi Approach |
|---------|---------------------|----------------|
| **Detecting changes** | Poll database every N seconds | Continuous query notifies on change |
| **Multi-source data** | ETL pipeline or manual coordination | Single query spans multiple sources |
| **Real-time UI** | WebSocket + custom message handling | SSE reaction + standard EventSource |
| **Join across systems** | Denormalize or build join service | Synthetic joins in query definition |
| **Filtering changes** | Parse all events, filter in code | Query defines what matters |

## Learn More

- [Drasi Documentation](https://drasi.io/)
- [Drasi Project on GitHub](https://github.com/drasi-project)
- [Cypher Query Language](https://neo4j.com/developer/cypher/)
- [PostgreSQL Logical Replication](https://www.postgresql.org/docs/current/logical-replication.html)

## License

Copyright 2025 The Drasi Authors. Licensed under the Apache License, Version 2.0.
