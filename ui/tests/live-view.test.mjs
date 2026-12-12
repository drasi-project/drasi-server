import assert from "node:assert/strict";
import test from "node:test";
import { liveViewEntry, liveViewsOf, subscribeLiveView } from "../src/api/live-view.ts";

const page = { origin: "http://localhost:8080", hostname: "localhost" };
const defaults = { host: "127.0.0.1", port: 8080, ssePath: "/events", corsAllowedOrigins: [] };
const setting = (key) => defaults[key];
const names = new Set(["orders", "big-orders", "view", "other"]);
const sse = (config, inputs = ["orders"]) => ({ kind: "drasi.network/sse-reaction", inputs, config });

test("a query's live views are the SSE reactions that read it", () => {
  const views = liveViewsOf({
    view: sse({ port: 9001, corsAllowedOrigins: [page.origin] }),
    other: sse({ port: 9002 }, ["big-orders"]),
    logger: { kind: "drasi.standard/log", inputs: ["orders"] },
  }, "orders", names, page, setting);
  assert.deepEqual(views, [{
    reaction: "view",
    endpoint: {
      events: "http://127.0.0.1:9001/events",
      snapshot: "http://127.0.0.1:9001/snapshot/orders",
      alias: "orders",
    },
  }]);
});

test("an unspecified listener address is reached at the page's host, under the reaction's alias", () => {
  const [view] = liveViewsOf({
    view: sse({ host: "0.0.0.0", allowUnauthenticated: true, port: 9001, ssePath: "/live",
      corsAllowedOrigins: ["*"], outputs: { mine: { component: "orders" } } }),
  }, "orders", names, page, setting);
  assert.deepEqual(view.endpoint, {
    events: "http://localhost:9001/live",
    snapshot: "http://localhost:9001/snapshot/mine",
    alias: "mine",
  });
});

test("a reaction this page cannot read says why", () => {
  const problem = (config) => liveViewsOf({ view: sse(config) }, "orders", names, page, setting)[0].problem;
  assert.match(problem({ port: 9001 }), /corsAllowedOrigins does not include this page's origin/);
  assert.match(problem({ port: "${env:PORT}", corsAllowedOrigins: ["*"] }), /port is a configuration reference/);
  assert.match(problem({ authToken: "x".repeat(16), corsAllowedOrigins: ["*"] }), /requires a token/);
  assert.match(problem({ corsAllowedOrigins: ["*"], defaultTemplate: { added: { template: "{{after}}" } } }), /templates/);
});

test("the proposed live view reads the query and admits this page", () => {
  assert.deepEqual(liveViewEntry("orders", page), {
    kind: "drasi.network/sse-reaction",
    description: "Live view of orders for the Web UI",
    inputs: ["orders"],
    config: { corsAllowedOrigins: [page.origin] },
  });
});

function fixture(t, snapshots) {
  let source;
  const original = globalThis.EventSource;
  globalThis.EventSource = class {
    closed = false;
    constructor(url) { this.url = url; source = this; }
    close() { this.closed = true; }
  };
  t.after(() => { globalThis.EventSource = original; });
  const requests = [];
  const fetcher = (url) => {
    requests.push(url);
    const next = snapshots.shift();
    return next;
  };
  const rows = [];
  const statuses = [];
  const close = subscribeLiveView(
    { events: "http://127.0.0.1:9001/events", snapshot: "http://127.0.0.1:9001/snapshot/orders", alias: "orders" },
    { onRows: (value) => rows.push(value), onStatus: (value) => statuses.push(value) },
    fetcher,
  );
  const frame = (changes, alias = "orders") => source.onmessage({
    data: JSON.stringify({ output: { alias, component: "c", port: "out" }, sequence: 1, publishedAt: 1, changes }),
  });
  return { source: () => source, close, rows, statuses, requests, frame };
}

const add = (id, after) => ({ operation: "ADD", identity: { namespace: "q", id }, after });
const response = (status, body) => Promise.resolve({ ok: status === 200, status, json: async () => body });
const settle = () => new Promise((resolve) => setTimeout(resolve, 0));

test("the snapshot is loaded once the stream opens, then frames for the alias apply", async (t) => {
  let release;
  const f = fixture(t, [new Promise((resolve) => { release = resolve; })]);
  f.source().onopen();
  assert.deepEqual(f.requests, ["http://127.0.0.1:9001/snapshot/orders"]);
  f.frame([add("b", { n: 2 })]);
  f.frame([add("x", { n: 9 })], "other");
  release({ ok: true, status: 200, json: async () => [add("a", { n: 1 })] });
  await settle();
  assert.deepEqual(f.rows.at(-1), [{ n: 1 }, { n: 2 }]);
  assert.deepEqual(f.statuses.at(-1), { loading: false, streaming: true, error: null });
  f.frame([
    { operation: "PATCH", identity: { namespace: "q", id: "a" }, after: { m: 3 }, removedProperties: ["n"] },
    { operation: "DELETE", identity: { namespace: "q", id: "b" } },
  ]);
  assert.deepEqual(f.rows.at(-1), [{ m: 3 }]);
  f.close();
});

test("a disconnect waits for a fresh snapshot; a refused snapshot is an explicit failure", async (t) => {
  const f = fixture(t, [response(200, [add("a", { n: 1 })]), response(501, {})]);
  f.source().onopen();
  await settle();
  f.source().onerror();
  assert.equal(f.statuses.at(-1).streaming, false);
  assert.match(f.statuses.at(-1).error, /reconnecting/);
  f.source().onopen();
  await settle();
  assert.equal(f.source().closed, true);
  assert.match(f.statuses.at(-1).error, /answered 501/);
});
