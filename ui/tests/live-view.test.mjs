import assert from "node:assert/strict";
import test from "node:test";
import { liveViewEndpoint, subscribeLiveView } from "../src/api/live-view.ts";

test("a live view is relayed through the Server's API", () => {
  assert.deepEqual(liveViewEndpoint("prod", "big orders"), {
    events: "/api/v1/instances/prod/live/big%20orders/events",
    snapshot: "/api/v1/instances/prod/live/big%20orders/snapshot",
    alias: "big orders",
  });
  assert.throws(() => liveViewEndpoint("prod", ".."), /Invalid/);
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
    liveViewEndpoint("prod", "orders"),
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
  assert.deepEqual(f.requests, ["/api/v1/instances/prod/live/orders/snapshot"]);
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
