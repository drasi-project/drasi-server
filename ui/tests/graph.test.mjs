import assert from "node:assert/strict";
import test from "node:test";
import { buildFlowGraph, canvasComponentType, graphComponents } from "../src/utils/graph.ts";

const definition = {
  version: 1,
  sources: {
    orders: { kind: "drasi.source/mock" },
  },
  bootstrapProviders: {
    seed: { kind: "drasi.bootstrap-provider/mock" },
  },
  continuousModels: {
    late: { kind: "drasi.continuous-model/query", inputs: ["orders"], bootstrap: { provider: "seed" }, config: { query: "MATCH (o) RETURN o" } },
    merged: { kind: "drasi.continuous-model/source-time-merge", inputs: ["late.out", { from: "orders", as: "raw" }] },
  },
  reactions: {
    notify: { kind: "drasi.reaction/log", inputs: ["late"], controlInputs: ["merged"] },
  },
};

const runtime = {
  instanceId: "shop", running: true, revision: 3, converged: true,
  components: [
    { name: "orders", id: "u1", role: "source", status: "Running" },
    { name: "late", id: "u2", role: "continuousModel", continuousQuery: true, status: "Error", errorMessage: "boom" },
    { name: "notify", id: "u3", role: "reaction", status: "Stopped" },
  ],
};

test("every component of every section is joined with its running state", () => {
  const components = graphComponents(definition, runtime);
  assert.deepEqual(components.map((c) => [c.section, c.name]), [
    ["sources", "orders"], ["bootstrapProviders", "seed"], ["continuousModels", "late"],
    ["continuousModels", "merged"], ["reactions", "notify"],
  ]);
  const late = components.find((c) => c.name === "late");
  assert.equal(late.query, true);
  assert.equal(late.status, "Error");
  assert.equal(late.errorMessage, "boom");
  assert.equal(components.find((c) => c.name === "merged").query, false);
  assert.equal(components.find((c) => c.name === "seed").status, undefined);
  // The running graph says which continuous models are Continuous Queries.
  assert.equal(graphComponents(definition, null).find((c) => c.name === "late").query, false);
});

test("the canvas has a node per component and an edge per input, bootstrap and control input", () => {
  const components = graphComponents(definition, runtime);
  const { nodes, edges } = buildFlowGraph({ components, instanceId: "shop" });
  assert.deepEqual(nodes.map((n) => [n.id, n.type]), [
    ["component-orders", "sourceNode"], ["component-seed", "componentNode"], ["component-late", "queryNode"],
    ["component-merged", "componentNode"], ["component-notify", "reactionNode"],
  ]);
  assert.equal(nodes.find((n) => n.id === "component-seed").data.status, "Pending");
  assert.equal(nodes.find((n) => n.id === "component-late").data.query, "MATCH (o) RETURN o");
  const links = edges.map((e) => [e.source, e.target, e.label, e.data.kind]);
  assert.deepEqual(links, [
    ["component-orders", "component-late", undefined, "data"],
    ["component-seed", "component-late", "bootstrap", "bootstrap"],
    ["component-late", "component-merged", "out", "data"],
    ["component-orders", "component-merged", undefined, "data"],
    ["component-late", "component-notify", undefined, "data"],
    ["component-merged", "component-notify", "control", "control"],
  ]);
  assert.ok(nodes.every((n) => Number.isFinite(n.position.x) && Number.isFinite(n.position.y)));
  assert.ok(nodes.find((n) => n.id === "component-orders").position.x < nodes.find((n) => n.id === "component-notify").position.x);
});

test("an input of a component the definition does not declare has no edge", () => {
  const components = graphComponents({ version: 1, reactions: { r: { kind: "k", inputs: ["missing"] } } }, null);
  assert.deepEqual(buildFlowGraph({ components }).edges, []);
});

test("only Continuous Queries are query nodes", () => {
  assert.equal(canvasComponentType({ section: "continuousModels", query: false }), "component");
  assert.equal(canvasComponentType({ section: "continuousModels", query: true }), "query");
  assert.equal(canvasComponentType({ section: "services", query: false }), "component");
});

test("a new node is moved off the nodes already placed", async () => {
  const { placeNewNodes } = await import("../src/utils/graph.ts");
  const size = () => ({ width: 100, height: 50 });
  const nodes = [
    { id: "a", position: { x: 0, y: 0 }, data: {} },
    { id: "b", position: { x: 0, y: 0 }, data: {} },
  ];
  const placed = placeNewNodes(nodes, new Set(["a"]), size);
  assert.deepEqual(placed.map((n) => [n.id, n.position]), [["a", { x: 0, y: 0 }], ["b", { x: 0, y: 90 }]]);
});
